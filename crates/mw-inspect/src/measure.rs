use crate::{math::*, spatial::Surface};
use mw_geom::{Mesh, Point, Triangle};
use serde::{Deserialize, Serialize};

#[derive(Debug, Copy, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plane {
    pub origin: Point,
    pub normal: Point,
}
impl Plane {
    pub(crate) fn normalized(self) -> Result<Self, String> {
        Ok(Self {
            origin: validate(self.origin)?,
            normal: unit(self.normal)?,
        })
    }
    pub(crate) fn signed(self, p: Point) -> f64 {
        dot(sub(p, self.origin), self.normal)
    }
}
pub(crate) fn group_faces<'a>(mesh: &'a Mesh, name: &str) -> Result<&'a [u32], String> {
    mesh.face_groups()
        .get(name)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("unknown face group '{name}'"))
}

/// A group may list one face more than once. Count each face once.
pub(crate) fn distinct_faces(faces: &[u32]) -> usize {
    if faces.windows(2).all(|pair| pair[0] < pair[1]) {
        return faces.len();
    }
    let mut sorted = faces.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sorted.len()
}

#[derive(Debug, Serialize)]
pub struct Extent {
    pub min: f64,
    pub max: f64,
    pub length: f64,
    pub points: [Point; 2],
}

pub fn extent(mesh: &Mesh, group: Option<&str>, direction: Point) -> Result<Extent, String> {
    let axis = unit(direction)?;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut points = [[0.; 3]; 2];
    let mut origin = None;
    let mut visit = |p| {
        let x = finite(dot(sub(p, *origin.get_or_insert(p)), axis))?;
        if x < min {
            min = x;
            points[0] = p;
        }
        if x > max {
            max = x;
            points[1] = p;
        }
        Ok::<_, String>(())
    };
    if let Some(name) = group {
        for &face in group_faces(mesh, name)? {
            for &i in polygon(mesh, face) {
                visit(mesh.positions()[i as usize])?;
            }
        }
    } else {
        for &p in mesh.positions() {
            visit(p)?;
        }
    }
    if min > max {
        return Err("empty face group has no extent".into());
    }
    Ok(Extent {
        min: finite(dot(points[0], axis))?,
        max: finite(dot(points[1], axis))?,
        length: finite(max - min)?,
        points,
    })
}

/// Gap between the two projected intervals. Overlapping projections have zero gap.
pub fn directional_distance(
    a: &Mesh,
    group_a: Option<&str>,
    b: &Mesh,
    group_b: Option<&str>,
    direction: Point,
) -> Result<f64, String> {
    let a = extent(a, group_a, direction)?;
    let b = extent(b, group_b, direction)?;
    let axis = unit(direction)?;
    let ab = finite(dot(sub(b.points[0], a.points[1]), axis))?;
    let ba = finite(dot(sub(a.points[0], b.points[1]), axis))?;
    Ok(ab.max(ba).max(0.))
}

fn average_normal(mesh: &Mesh, group: &str) -> Result<Point, String> {
    let mut sum = [0.; 3];
    let mut magnitude = 0.;
    for &face in group_faces(mesh, group)? {
        let ids = polygon(mesh, face);
        let p = |id: u32| mesh.positions()[id as usize];
        let origin = p(ids[0]);
        for pair in ids[1..].windows(2) {
            let u = sub(p(pair[0]), origin);
            let v = sub(p(pair[1]), origin);
            sum = add(sum, cross(u, v));
            // Include the products that cancel inside each determinant.
            let [x, y, z] = v.map(f64::abs);
            magnitude += dot(u.map(f64::abs), [y + z, z + x, x + y]);
        }
    }
    if length(sum) <= 32. * f64::EPSILON * magnitude {
        return Err(format!("group '{group}' has no defined average normal"));
    }
    unit(sum)
}

pub fn normal_angle(a: &Mesh, group_a: &str, b: &Mesh, group_b: &str) -> Result<f64, String> {
    let u = average_normal(a, group_a)?;
    let v = average_normal(b, group_b)?;
    Ok(length(cross(u, v)).atan2(dot(u, v)).to_degrees())
}

// Stratify by triangle index. For repeated visits use deterministic interior
// barycentric points, never on an edge where the inward normal is ambiguous.
pub(crate) fn samples(
    surface: &Surface<'_>,
    count: usize,
    vertices: bool,
    mut visit: impl FnMut(Point, &Triangle) -> Result<(), String>,
) -> Result<(), String> {
    if count == 0 {
        return Err("sample count must be positive".into());
    }
    let triangles = surface.triangles();
    for i in 0..count {
        let index = if count < triangles.len() {
            (i as u128 * triangles.len() as u128 / count as u128) as usize
        } else {
            i % triangles.len()
        };
        let t = &triangles[index];
        let points = surface.points(t);
        let pass = i / triangles.len();
        let p = if vertices && pass < 3 {
            points[pass]
        } else if pass == usize::from(vertices) * 3 {
            center(points)
        } else {
            let u = ((i + 1) as f64 * 0.6180339887498949).fract().sqrt();
            let v = ((i + 1) as f64 * 0.4142135623730951).fract();
            let [a, b, c] = points;
            add(a, add(mul(sub(b, a), u * (1. - v)), mul(sub(c, a), u * v)))
        };
        visit(p, t)?;
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Thickness {
    pub minimum: Option<f64>,
    pub points: Option<[Point; 2]>,
    pub samples: usize,
    pub hits: usize,
}
pub fn wall_thickness(mesh: &Mesh, count: usize) -> Result<Thickness, String> {
    let s = Surface::new(mesh)?;
    let mut out = Thickness {
        minimum: None,
        points: None,
        samples: count,
        hits: 0,
    };
    samples(&s, count, false, |p, t| {
        let ray = Ray::new(p, mul(unit(normal(s.points(t)))?, -1.));
        let mut distance = f64::MAX;
        // A wall ends where the ray leaves through the back of a face. A
        // front-facing hit is another surface, not the far side of this wall.
        if let Some(hit) = s.cast(&ray, Some(t.face), &mut distance)
            && dot(ray.direction, normal(s.points(&hit))) > 0.
        {
            out.hits += 1;
            if out.minimum.is_none_or(|d| distance < d) {
                out.minimum = Some(distance);
                out.points = Some([p, validate(ray.point(distance))?]);
            }
        }
        Ok(())
    })?;
    Ok(out)
}

#[derive(Debug, Serialize)]
pub struct Symmetry {
    pub maximum: f64,
    pub rms: f64,
    pub samples: usize,
    pub points: [Point; 2],
}
pub fn symmetry(mesh: &Mesh, plane: Plane, count: usize) -> Result<Symmetry, String> {
    let plane = plane.normalized()?;
    let s = Surface::new(mesh)?;
    let mut max = -1.;
    let mut sum = 0.;
    let mut points = [[0.; 3]; 2];
    samples(&s, count, true, |p, _| {
        let mirror = validate(sub(p, mul(plane.normal, 2. * plane.signed(p))))?;
        if mirror.into_iter().any(|x| x.abs() > COORDINATE_LIMIT) {
            return Err("reflection exceeds spatial query range".into());
        }
        let q = s.closest(mirror).0;
        let d = squared(sub(q, mirror));
        if d > max {
            max = d;
            points = [mirror, q];
        }
        sum += d;
        Ok(())
    })?;
    Ok(Symmetry {
        maximum: max.sqrt(),
        rms: (sum / count as f64).sqrt(),
        samples: count,
        points,
    })
}
