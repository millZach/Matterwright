use crate::{Mesh, Point, exact};

/// Vertex indices in input winding order and the zero-based source polygon ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Triangle {
    pub indices: [u32; 3],
    pub face: u32,
}

type Flat = [f64; 2];

pub(crate) fn projection(normal: Point) -> impl Fn(Point) -> Flat {
    let normal = normal.map(f64::abs);
    let axis = (0..3)
        .max_by(|&i, &j| normal[i].total_cmp(&normal[j]))
        .unwrap();
    move |p| [p[(axis + 1) % 3], p[(axis + 2) % 3]]
}

pub(crate) fn turn(a: Flat, b: Flat, c: Flat) -> f64 {
    let x = (b[0] - a[0]) * (c[1] - a[1]);
    let y = (b[1] - a[1]) * (c[0] - a[0]);
    let det = x - y;
    if det.abs() > 8. * f64::EPSILON * (x.abs() + y.abs()).max(f64::MIN_POSITIVE) {
        det.signum()
    } else {
        exact::turn(a, b, c)
    }
}

fn intersects(a: Flat, b: Flat, c: Flat, d: Flat) -> bool {
    if (0..2).any(|i| a[i].max(b[i]) < c[i].min(d[i]) || c[i].max(d[i]) < a[i].min(b[i])) {
        return false;
    }
    let same_side = |x: f64, y: f64| (x > 0. && y > 0.) || (x < 0. && y < 0.);
    !same_side(turn(a, b, c), turn(a, b, d)) && !same_side(turn(c, d, a), turn(c, d, b))
}

// Check all non-neighbor pairs, including touching and collinear overlap.
// Adjacent edges may continue straight through a vertex but cannot double back.
pub(crate) fn validate(points: &[Flat], closed: bool) -> Result<(), String> {
    let n = points.len();
    let edges = if closed { n } else { n - 1 };
    for i in 0..edges {
        let a = points[i];
        let b = points[(i + 1) % n];
        if a == b {
            return Err(format!("zero-length edge at point {i}"));
        }
        if closed || i + 1 < edges {
            let c = points[(i + 2) % n];
            if turn(a, b, c) == 0. && (0..2).any(|k| b[k] < a[k].min(c[k]) || b[k] > a[k].max(c[k]))
            {
                return Err(format!("overlapping edges at point {}", (i + 1) % n));
            }
        }
        for j in i + 2..edges {
            if i == 0 && j + 1 == n {
                continue;
            }
            if intersects(a, b, points[j], points[(j + 1) % n]) {
                return Err(format!("self-intersection between edges {i} and {j}"));
            }
        }
    }
    Ok(())
}

pub(crate) fn winding(points: &[Flat]) -> Result<f64, String> {
    // A validated simple ring is convex at its lexicographic maximum.
    // One robust turn avoids summing potentially unrepresentable areas.
    let n = points.len();
    let i = (0..n)
        .max_by(|&i, &j| points[i].partial_cmp(&points[j]).unwrap())
        .unwrap();
    let sign = turn(points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
    if sign == 0. {
        return Err("expected nonzero polygon area".into());
    }
    Ok(sign)
}

// Normalize closed contours to counterclockwise, retaining the starting point.
// An open meridian running from axis to axis also encloses a full-turn solid.
pub(crate) fn profile(
    points: &mut Vec<Point>,
    meridian: bool,
    mut closed: bool,
) -> Result<bool, String> {
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
        closed = true;
    }
    if points.len() < 3 {
        return Err("profile requires at least three points".into());
    }
    let mut flat = Vec::with_capacity(points.len());
    for &[x, y, z] in points.iter() {
        if meridian {
            if y != 0. || x < 0. {
                return Err("profile must lie in the XZ half-plane with x >= 0 and y = 0".into());
            }
            flat.push([x, z]);
        } else {
            if z != 0. {
                return Err("profile must lie in the XY plane with z = 0".into());
            }
            flat.push([x, y]);
        }
    }
    validate(&flat, closed).map_err(|e| format!("profile: {e}"))?;
    let axis_to_axis = flat[0][0] == 0. && flat[flat.len() - 1][0] == 0.;
    if (closed || axis_to_axis) && winding(&flat).map_err(|e| format!("profile: {e}"))? < 0. {
        if closed {
            points[1..].reverse();
        } else {
            points.reverse();
        }
    }
    Ok(closed)
}

impl Mesh {
    /// Triangulate simple planar polygons in face order by deterministic ear clipping.
    /// If the dominant-axis projection fails on a quad, try both diagonals in 3D.
    /// The mesh and its original polygon boundaries are unchanged.
    pub fn triangulate(&self) -> Result<Vec<Triangle>, String> {
        let mut out = Vec::with_capacity(self.indices().len() - 2 * self.face_count());
        for (i, face) in self.faces().enumerate() {
            self.triangulate_face(face, |indices| {
                out.push(Triangle {
                    indices,
                    face: i as u32,
                })
            })
            .map_err(|e| format!("face {i}: {e}"))?;
        }
        Ok(out)
    }

    pub(crate) fn triangulate_face(
        &self,
        face: &[u32],
        mut emit: impl FnMut([u32; 3]),
    ) -> Result<(), String> {
        if let &[a, b, c] = face {
            emit([a, b, c]);
            return Ok(());
        }
        let flatten = projection(self.face_area_vector(face).0);
        let project = |i: u32| flatten(self.positions()[i as usize]);
        // Quads dominate control meshes. Keep their common path allocation-free.
        if let &[a, b, c, d] = face {
            let points = [a, b, c, d].map(project);
            let projected = validate(&points, true).and_then(|()| winding(&points));
            for i in 0..2 {
                if let Ok(sign) = projected
                    && [i, i + 2].into_iter().all(|k| {
                        sign * turn(points[k], points[(k + 1) % 4], points[(k + 2) % 4]) > 0.
                    })
                {
                    emit([face[i], face[i + 1], face[i + 2]]);
                    emit([face[i + 2], face[(i + 3) % 4], face[i]]);
                    return Ok(());
                }
            }
            // A warped quad can project to overlapping edges or coincident corners.
            for [first, second] in [[[a, b, c], [c, d, a]], [[b, c, d], [d, a, b]]] {
                if self.face_area_vector(&first).0 != [0.; 3]
                    && self.face_area_vector(&second).0 != [0.; 3]
                {
                    emit(first);
                    emit(second);
                    return Ok(());
                }
            }
            projected?;
            return Err("degenerate quadrilateral".into());
        }
        let points: Vec<_> = face.iter().copied().map(project).collect();
        validate(&points, true)?;
        let sign = winding(&points)?;
        let mut ring: Vec<_> = (0..face.len()).collect();
        while ring.len() > 3 {
            let n = ring.len();
            let mut ear = None;
            for (i, &b) in ring.iter().enumerate() {
                let a = ring[(i + n - 1) % n];
                let c = ring[(i + 1) % n];
                if sign * turn(points[a], points[b], points[c]) <= 0. {
                    continue;
                }
                // Include points on the diagonal so authored boundary edges survive.
                if ring.iter().any(|&p| {
                    p != a
                        && p != b
                        && p != c
                        && sign * turn(points[a], points[b], points[p]) >= 0.
                        && sign * turn(points[b], points[c], points[p]) >= 0.
                        && sign * turn(points[c], points[a], points[p]) >= 0.
                }) {
                    continue;
                }
                emit([face[a], face[b], face[c]]);
                ear = Some(i);
                break;
            }
            ring.remove(ear.ok_or("no valid ear in projected polygon")?);
        }
        if sign * turn(points[ring[0]], points[ring[1]], points[ring[2]]) <= 0. {
            return Err("degenerate final triangle in projected polygon".into());
        }
        emit([face[ring[0]], face[ring[1]], face[ring[2]]]);
        Ok(())
    }
}
