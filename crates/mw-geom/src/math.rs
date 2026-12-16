use crate::Point;

pub(crate) fn length([x, y, z]: Point) -> f64 {
    x.hypot(y).hypot(z)
}

pub(crate) fn unit(v: Point) -> Option<Point> {
    let largest = v.into_iter().map(f64::abs).fold(0., f64::max);
    if largest == 0. || !largest.is_finite() {
        return None;
    }
    let v = v.map(|x| x / largest);
    let norm = length(v);
    Some(v.map(|x| x / norm))
}

pub(crate) fn rotate(p: Point, axis: Point, (sin, cos): (f64, f64)) -> Point {
    let tangent = cross(axis, p);
    let parallel = dot(axis, p) * (1. - cos);
    std::array::from_fn(|i| cos * p[i] + sin * tangent[i] + parallel * axis[i])
}

// Use exact cardinal directions for seams on coordinate planes.
pub(crate) fn sin_cos(degrees: f64) -> (f64, f64) {
    match degrees.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        _ => (degrees % 360.).to_radians().sin_cos(),
    }
}

pub(crate) fn cross([a, b, c]: Point, [x, y, z]: Point) -> Point {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}

pub(crate) fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

// Sum oriented area vectors before taking the norm, including for concave faces.
pub(crate) fn area_vector(face: &[u32], p: impl Fn(u32) -> Point) -> Point {
    let a = p(face[0]);
    let mut normal = [0.; 3];
    for pair in face[1..].windows(2) {
        let v = cross(sub(p(pair[0]), a), sub(p(pair[1]), a));
        for i in 0..3 {
            normal[i] += 0.5 * v[i];
        }
    }
    normal
}
