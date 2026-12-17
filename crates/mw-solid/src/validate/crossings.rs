//! Manifold verifies edge pairing, but its public import doesn't test for
//! crossings. Sweep triangle bounds and use adaptive predicates on candidates.
use super::{cross, sub};
use mw_geom::{Mesh, Point, Triangle};
use robust::{Coord, Coord3D, orient2d, orient3d};

struct Span {
    min: Point,
    max: Point,
    triangle: Triangle,
}

pub(super) fn check(
    mesh: &Mesh,
    triangles: impl ExactSizeIterator<Item = Triangle>,
) -> Result<(), String> {
    let points = |t: Triangle| t.indices.map(|i| mesh.positions()[i as usize]);
    let mut spans = Vec::with_capacity(triangles.len());
    let mut widths = [0.; 3];
    for triangle in triangles {
        let [a, b, c] = points(triangle);
        let min: Point = std::array::from_fn(|i| a[i].min(b[i]).min(c[i]));
        let max: Point = std::array::from_fn(|i| a[i].max(b[i]).max(c[i]));
        for i in 0..3 {
            widths[i] += max[i] - min[i];
        }
        spans.push(Span { min, max, triangle });
    }
    // Prefer the axis where the average triangle spans least of the model.
    let bounds = mesh.bounds();
    let fraction = |i: usize| widths[i] / (bounds.max[i] - bounds.min[i]);
    let axis = (0..3)
        .min_by(|&i, &j| fraction(i).total_cmp(&fraction(j)))
        .unwrap();
    let y = (axis + 1) % 3;
    let z = (axis + 2) % 3;
    spans.sort_unstable_by(|a, b| a.min[axis].total_cmp(&b.min[axis]));
    for (i, a) in spans.iter().enumerate() {
        for b in &spans[i + 1..] {
            if a.max[axis] < b.min[axis] {
                break;
            }
            if a.max[y] < b.min[y]
                || b.max[y] < a.min[y]
                || a.max[z] < b.min[z]
                || b.max[z] < a.min[z]
            {
                continue;
            }
            if intersects(
                a.triangle.indices,
                b.triangle.indices,
                points(a.triangle),
                points(b.triangle),
            ) {
                return Err(format!(
                    "self-intersection between faces {} and {}",
                    a.triangle.face, b.triangle.face
                ));
            }
        }
    }
    Ok(())
}

fn orient(a: Point, b: Point, c: Point, d: Point) -> f64 {
    let [a, b, c, d] = [a, b, c, d].map(|[x, y, z]| Coord3D { x, y, z });
    orient3d(a, b, c, d)
}

fn one_side(values: [f64; 3]) -> bool {
    values.iter().all(|&x| x > 0.) || values.iter().all(|&x| x < 0.)
}

fn intersects(ia: [u32; 3], ib: [u32; 3], a: [Point; 3], b: [Point; 3]) -> bool {
    let shared = ia.map(|i| ib.contains(&i));
    if shared.iter().filter(|&&s| s).count() >= 2 {
        // Adjacent triangles can overlap only by folding back in one plane.
        let Some(i) = shared.iter().position(|&s| !s) else {
            return true;
        };
        let d = b[ib.iter().position(|j| !ia.contains(j)).unwrap()];
        if orient(a[0], a[1], a[2], d) != 0. {
            return false;
        }
        let project = projection(a);
        let p = project(a[(i + 1) % 3]);
        let q = project(a[(i + 2) % 3]);
        return orient2d(p, q, project(a[i])).signum() == orient2d(p, q, project(d)).signum();
    }
    // A crossing away from a shared corner must meet an edge opposite
    // that corner in at least one of the two triangles.
    edges_hit(a, shared, b) || edges_hit(b, ib.map(|i| ia.contains(&i)), a)
}

fn edges_hit(vertices: [Point; 3], shared: [bool; 3], tri: [Point; 3]) -> bool {
    let [a, b, c] = tri;
    let side = vertices.map(|v| orient(a, b, c, v));
    if one_side(side) {
        return false;
    }
    for i in 0..3 {
        let j = (i + 1) % 3;
        if shared[i]
            || shared[j]
            || (side[i] != 0. && side[j] != 0. && side[i].signum() == side[j].signum())
        {
            continue;
        }
        let (p, q) = (vertices[i], vertices[j]);
        if side[i] == 0. && side[j] == 0. {
            if coplanar_hit(p, q, tri) {
                return true;
            }
        } else {
            // The segment straddles the plane. Its line must pass all three
            // directed edges on the same side, including boundary contact.
            let turns = [orient(p, q, a, b), orient(p, q, b, c), orient(p, q, c, a)];
            if turns.iter().all(|&v| v >= 0.) || turns.iter().all(|&v| v <= 0.) {
                return true;
            }
        }
    }
    false
}

fn projection([a, b, c]: [Point; 3]) -> impl Fn(Point) -> Coord<f64> {
    let n = cross(sub(b, a), sub(c, a)).map(f64::abs);
    let k = (0..3).max_by(|&i, &j| n[i].total_cmp(&n[j])).unwrap();
    move |v| Coord {
        x: v[(k + 1) % 3],
        y: v[(k + 2) % 3],
    }
}

fn coplanar_hit(p: Point, q: Point, tri: [Point; 3]) -> bool {
    // Separating axes in the plane are perpendicular to a segment or triangle edge.
    let project = projection(tri);
    let (p, q) = (project(p), project(q));
    let flat = tri.map(project);
    if one_side(flat.map(|v| orient2d(p, q, v))) {
        return false;
    }
    for i in 0..3 {
        let (a, b, c) = (flat[i], flat[(i + 1) % 3], flat[(i + 2) % 3]);
        if one_side([orient2d(a, b, p), orient2d(a, b, q), -orient2d(a, b, c)]) {
            return false;
        }
    }
    true
}
