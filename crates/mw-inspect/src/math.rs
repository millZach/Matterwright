use mw_geom::{Bounds, Mesh, Point};
use std::array::from_fn;

pub(crate) type Tri = [Point; 3];

/// Largest coordinate magnitude a spatial query accepts, by design. It leaves
/// headroom for products of coordinates.
pub(crate) const COORDINATE_LIMIT: f64 = 1e70;

pub(crate) fn add(a: Point, b: Point) -> Point {
    from_fn(|i| a[i] + b[i])
}
pub(crate) fn sub(a: Point, b: Point) -> Point {
    from_fn(|i| a[i] - b[i])
}
pub(crate) fn mul(a: Point, k: f64) -> Point {
    a.map(|x| x * k)
}
pub(crate) fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross([a, b, c]: Point, [x, y, z]: Point) -> Point {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}
pub(crate) fn length(p: Point) -> f64 {
    p[0].hypot(p[1]).hypot(p[2])
}
pub(crate) fn squared(p: Point) -> f64 {
    dot(p, p)
}
pub(crate) fn finite(x: f64) -> Result<f64, String> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err("measurement exceeds finite f64 range".into())
    }
}
pub(crate) fn validate(p: Point) -> Result<Point, String> {
    if p.into_iter().all(f64::is_finite) {
        Ok(p)
    } else {
        Err("expected finite coordinates".into())
    }
}
pub(crate) fn unit(v: Point) -> Result<Point, String> {
    let scale = validate(v)?.into_iter().map(f64::abs).fold(0., f64::max);
    if scale == 0. {
        return Err("expected a nonzero direction or normal".into());
    }
    let w = v.map(|x| x / scale);
    Ok(mul(w, 1. / squared(w).sqrt()))
}
pub(crate) fn normal([a, b, c]: Tri) -> Point {
    cross(sub(b, a), sub(c, a))
}
pub(crate) fn coplanar([a, b, c]: Tri, p: Point) -> bool {
    let coord = |[x, y, z]: Point| robust::Coord3D { x, y, z };
    robust::orient3d(coord(a), coord(b), coord(c), coord(p)) == 0.
}
pub(crate) fn center([a, b, c]: Tri) -> Point {
    add(a, mul(add(sub(b, a), sub(c, a)), 1. / 3.))
}
pub(crate) fn edges([a, b, c]: Tri) -> [(Point, Point); 3] {
    [(a, b), (b, c), (c, a)]
}
pub(crate) fn polygon(mesh: &Mesh, id: u32) -> &[u32] {
    let i = id as usize;
    let offsets = mesh.face_offsets();
    &mesh.indices()[offsets[i] as usize..offsets[i + 1] as usize]
}
pub(crate) fn bounds(points: impl IntoIterator<Item = Point>) -> Option<Bounds> {
    let mut it = points.into_iter();
    let p = it.next()?;
    let mut b = Bounds { min: p, max: p };
    for p in it {
        for (i, x) in p.into_iter().enumerate() {
            b.min[i] = b.min[i].min(x);
            b.max[i] = b.max[i].max(x);
        }
    }
    Some(b)
}
pub(crate) fn box_distance_squared(a: &Bounds, b: &Bounds) -> f64 {
    squared(from_fn(|i| {
        (a.min[i] - b.max[i]).max(b.min[i] - a.max[i]).max(0.)
    }))
}

fn closest_segment(p: Point, a: Point, b: Point) -> Point {
    let d = sub(b, a);
    let t = dot(sub(p, a), d) / squared(d);
    if t >= 1. {
        b
    } else if t > 0. {
        add(a, mul(d, t))
    } else {
        a
    }
}

// The perpendicular foot is closest if inside all three edge half-spaces.
// Otherwise the nearest feature is on the boundary.
pub(crate) fn project(p: Point, t: Tri) -> Point {
    let n = normal(t);
    if squared(n) > 0.
        && edges(t)
            .into_iter()
            .all(|(a, b)| dot(cross(sub(b, a), sub(p, a)), n) >= 0.)
    {
        return sub(p, mul(n, dot(sub(p, t[0]), n) / squared(n)));
    }
    edges(t)
        .map(|(a, b)| closest_segment(p, a, b))
        .into_iter()
        .min_by(|a, b| squared(sub(p, *a)).total_cmp(&squared(sub(p, *b))))
        .unwrap()
}

/// Two-sided intersection. Shear along the ray before testing the projected
/// edge signs so adjacent triangles agree even for hits on a shared edge.
pub(crate) struct Ray {
    pub origin: Point,
    pub direction: Point,
    axes: [usize; 3],
    shear: Point,
}
impl Ray {
    pub fn new(origin: Point, direction: Point) -> Self {
        let z = (0..3)
            .max_by(|&i, &j| direction[i].abs().total_cmp(&direction[j].abs()))
            .unwrap();
        let (x, y) = ((z + 1) % 3, (z + 2) % 3);
        // Scale by a power of two (the dominant component's exponent).
        // Dividing by the component itself rounds the slopes independently
        // and can move a hit off an inclusive edge.
        let exponent = direction[z].to_bits() & f64::INFINITY.to_bits();
        let scale = f64::from_bits(exponent).max(f64::MIN_POSITIVE);
        Self {
            origin,
            direction,
            axes: [x, y, z],
            shear: direction.map(|v| v / scale),
        }
    }
    pub fn intersection(&self, t: Tri) -> Option<f64> {
        let [x, y, z] = self.axes;
        let [a, b, c] = t.map(|p| {
            let q = sub(p, self.origin);
            [
                q[x] * self.shear[z] - self.shear[x] * q[z],
                q[y] * self.shear[z] - self.shear[y] * q[z],
                q[z],
            ]
        });
        let det = |p: Point, q: Point| p[0] * q[1] - p[1] * q[0];
        let (u, v, w) = (det(b, c), det(c, a), det(a, b));
        if u.min(v).min(w) < 0. && u.max(v).max(w) > 0. {
            return None;
        }
        let sum = u + v + w;
        if sum == 0. {
            return None;
        }
        let (da, db, dc) = (u * a[2], v * b[2], w * c[2]);
        let depth = da + db + dc;
        // The projected edge tests already put the hit inside the triangle.
        // Resolve cancellation at the ray origin on the original plane.
        if depth.abs() <= 16. * f64::EPSILON * (da.abs() + db.abs() + dc.abs())
            && coplanar(t, self.origin)
        {
            return Some(0.);
        }
        let d = (depth / sum) / self.direction[z];
        (d >= 0. && d.is_finite()).then_some(d)
    }
    pub fn point(&self, d: f64) -> Point {
        add(self.origin, mul(self.direction, d))
    }
    pub fn entry(&self, b: &Bounds) -> f64 {
        let (mut near, mut far) = (0_f64, f64::INFINITY);
        for k in 0..3 {
            let (o, d) = (self.origin[k], self.direction[k]);
            if d == 0. {
                if o < b.min[k] || o > b.max[k] {
                    return f64::INFINITY;
                }
            } else {
                let lo = (b.min[k] - o) / d;
                let hi = (b.max[k] - o) / d;
                near = near.max(lo.min(hi));
                far = far.min(lo.max(hi));
            }
        }
        if near > far.next_up() {
            f64::INFINITY
        } else {
            near
        }
    }
}

/// Vertex-face, interior edge-edge and piercing edge-face cases exhaust
/// the features that can attain a minimum between two triangles.
pub(crate) fn closest_pair(a: Tri, b: Tri) -> [Point; 2] {
    let mut pair = [a[0], b[0]];
    let mut best = squared(sub(a[0], b[0]));
    let mut consider = |p, q| {
        let d = squared(sub(p, q));
        if d < best {
            pair = [p, q];
            best = d;
        }
    };
    for (t, other) in [(a, b), (b, a)] {
        for (p, q) in edges(t) {
            if p == q {
                continue;
            }
            let ray = Ray::new(p, sub(q, p));
            if let Some(d) = ray.intersection(other)
                && d <= 1.
            {
                return [ray.point(d); 2];
            }
        }
    }
    for p in a {
        consider(p, project(p, b));
    }
    for q in b {
        consider(project(q, a), q);
    }
    for (p, p_end) in edges(a) {
        let u = sub(p_end, p);
        for (q, q_end) in edges(b) {
            let v = sub(q_end, q);
            let n = cross(u, v);
            let denom = squared(n);
            if denom == 0. {
                continue;
            }
            let delta = sub(q, p);
            let s = dot(cross(delta, v), n) / denom;
            let t = dot(cross(delta, u), n) / denom;
            if (0. ..=1.).contains(&s) && (0. ..=1.).contains(&t) {
                if !coplanar([p, p_end, q], q_end) {
                    consider(add(p, mul(u, s)), add(q, mul(v, t)));
                } else if coplanar_segments_intersect((p, p_end), (q, q_end)) {
                    // Interpolating both edges can leave a gap of a few ulps.
                    return [add(p, mul(u, s)); 2];
                }
            }
        }
    }
    pair
}

// Nearly parallel edges can give spurious in-range parameters, so test the
// original endpoints with exact signs. Dropping an axis that lies in the
// segments' plane flattens them onto one line and confirms nothing. Every
// other axis gives the true answer, so no rounded normal has to choose one.
fn coplanar_segments_intersect(first: (Point, Point), second: (Point, Point)) -> bool {
    let straddles = |a, b, c, d| {
        let u = robust::orient2d(a, b, c);
        let v = robust::orient2d(a, b, d);
        // Include endpoint contact. Collinear edges use the vertex projections.
        u != v && u.min(v) <= 0. && u.max(v) >= 0.
    };
    (0..3).any(|axis| {
        let flat = |p: Point| robust::Coord {
            x: p[(axis + 1) % 3],
            y: p[(axis + 2) % 3],
        };
        let (a, b) = (flat(first.0), flat(first.1));
        let (c, d) = (flat(second.0), flat(second.1));
        straddles(a, b, c, d) && straddles(c, d, a, b)
    })
}
