use crate::{Point, exact};

pub(crate) fn length([x, y, z]: Point) -> f64 {
    x.hypot(y).hypot(z)
}

pub(crate) fn unit(v: Point) -> Option<Point> {
    let largest = v.into_iter().map(f64::abs).fold(0., f64::max);
    if largest == 0. || !v.into_iter().all(f64::is_finite) {
        return None;
    }
    let v = v.map(|x| x / largest);
    let norm = length(v);
    Some(v.map(|x| x / norm))
}

// A combined power of two need not itself fit in a float.
pub(crate) fn scale_by(mut value: f64, mut exponent: i32) -> f64 {
    const LIMIT: i32 = 1 - f64::MIN_EXP;
    while exponent != 0 {
        let step = exponent.clamp(-LIMIT, LIMIT);
        value *= 2_f64.powi(step);
        exponent -= step;
    }
    value
}

pub(crate) fn closer(a: Point, b: Point, distance: f64) -> bool {
    let delta = sub(a, b);
    let squared = dot(delta, delta);
    let limit = distance * distance;
    let gap = squared - limit;
    if gap.abs() > 8. * f64::EPSILON * squared.max(limit).max(f64::MIN_POSITIVE) {
        gap < 0.
    } else {
        exact::closer(a, b, distance)
    }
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

// Sum the oriented fan and the magnitudes of its individual products. The
// latter reveal cancellation both within a determinant and across triangles.
pub(crate) fn area_sum(face: &[u32], p: impl Fn(u32) -> Point) -> (Point, Point) {
    let a = p(face[0]);
    let mut normal = [0.; 3];
    let mut magnitude = [0.; 3];
    for pair in face[1..].windows(2) {
        let u = sub(p(pair[0]), a);
        let v = sub(p(pair[1]), a);
        for i in 0..3 {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            let x = u[j] * v[k];
            let y = u[k] * v[j];
            normal[i] += 0.5 * (x - y);
            magnitude[i] += x.abs() + y.abs();
        }
    }
    (normal, magnitude)
}

// Physical area vector = returned vector times 2^exponent. Keep enough
// headroom to add up to u32::MAX incident faces before normalization.
pub(crate) fn area_vector(face: &[u32], p: impl Fn(u32) -> Point) -> (Point, i32) {
    let (normal, magnitude) = area_sum(face, &p);
    let largest = normal.into_iter().map(f64::abs).fold(0., f64::max);
    let products = magnitude.into_iter().sum::<f64>();
    if (1e-280..1e280).contains(&largest) && largest > f64::EPSILON.sqrt() * products {
        (normal, 0)
    } else {
        exact::area(face, p)
    }
}
