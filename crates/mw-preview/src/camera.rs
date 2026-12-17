use crate::{Focus, Parts};
use mw_geom::{Bounds, Point};
use serde::{Deserialize, Serialize};
use std::array::from_fn;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub name: String,
    pub eye: Point,
    pub target: Point,
    pub up: Point,
    /// Width / height. None adopts the viewport on first use. Replayed
    /// cameras pad a different panel shape instead of cropping the view.
    #[serde(default)]
    pub aspect: Option<f64>,
    pub projection: Projection,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Projection {
    Orthographic { height: f64 },
    Perspective { vertical_fov_degrees: f64 },
}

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
pub(crate) fn unit(v: Point) -> Option<Point> {
    let length = dot(v, v).sqrt();
    length.is_normal().then(|| mul(v, 1. / length))
}

pub(crate) fn bounds(points: impl IntoIterator<Item = Point>) -> Result<Bounds, String> {
    let mut iter = points.into_iter();
    let min = iter.next().ok_or("nothing to frame")?;
    let mut b = Bounds { min, max: min };
    for p in iter {
        for (i, x) in p.into_iter().enumerate() {
            b.min[i] = b.min[i].min(x);
            b.max[i] = b.max[i].max(x);
        }
    }
    Ok(b)
}

/// Fit the four standard orthographic cameras. Aspect is viewport width / height.
pub fn fit(parts: Parts<'_>, aspect: f64) -> Result<Vec<Camera>, String> {
    fit_bounds(
        &bounds(
            parts
                .iter()
                .flat_map(|(_, m)| m.positions().iter().copied()),
        )?,
        aspect,
    )
}

pub(crate) fn fit_bounds(b: &Bounds, aspect: f64) -> Result<Vec<Camera>, String> {
    if !aspect.is_normal() || aspect <= 0. {
        return Err("expected positive finite viewport aspect".into());
    }
    let size = sub(b.max, b.min);
    let target = add(b.min, mul(size, 0.5));
    let distance = dot(size, size).sqrt();
    if !distance.is_normal() {
        return Err("cannot fit zero or unrepresentable bounds".into());
    }
    let z = [0., 0., 1.];
    [
        ("Three-quarter", [1., -1.5, 0.9], z),
        ("Front", [0., -1., 0.], z),
        ("Side", [1., 0., 0.], z),
        ("Top", z, [0., 1., 0.]),
    ]
    .into_iter()
    .map(|(name, back, up)| {
        let mut camera = Camera {
            name: name.into(),
            eye: add(target, mul(unit(back).unwrap(), distance)),
            target,
            up,
            aspect: Some(aspect),
            projection: Projection::Orthographic { height: 1. },
        };
        let frame = camera.frame([1, 1])?;
        // Support widths of the box include even the corners absent from the mesh.
        let extent = |axis: Point| dot(size, axis.map(f64::abs));
        let height = (extent(frame.right) / aspect)
            .max(extent(frame.up))
            .max(distance * 1e-8)
            * 1.12;
        camera.projection = Projection::Orthographic { height };
        camera.frame([1, 1])?;
        Ok(camera)
    })
    .collect()
}

pub(crate) struct Frame {
    pub eye: Point,
    pub forward: Point,
    pub up: Point,
    pub right: Point,
    pub perspective: bool,
    /// Scene units per pixel at unit depth for perspective.
    pub pitch: f64,
    pub size: [usize; 2],
    half: [f64; 2],
}

impl Camera {
    pub(crate) fn frame(&self, size: [usize; 2]) -> Result<Frame, String> {
        if self.name.trim().is_empty() {
            return Err("camera needs a view name".into());
        }
        if self
            .eye
            .into_iter()
            .chain(self.target)
            .chain(self.up)
            .any(|x| !x.is_finite() || x.abs() > 1e70)
        {
            return Err("camera coordinates must be finite and within the ray query range".into());
        }
        let forward =
            unit(sub(self.target, self.eye)).ok_or("camera eye and target must be distinct")?;
        let side = cross(forward, self.up);
        let length = dot(side, side).sqrt();
        let invalid_up = "camera up must be nonzero and independent of view direction";
        // With unit forward, |side| / |up| is the sine of the angle.
        if !length.is_normal() || length <= 32. * f64::EPSILON * dot(self.up, self.up).sqrt() {
            return Err(invalid_up.into());
        }
        // Cancellation for a nearly parallel up can leave a forward component
        // in side. Rebuild both image axes before using them in either direction.
        let up = unit(cross(mul(side, 1. / length), forward)).ok_or(invalid_up)?;
        let right = unit(cross(forward, up)).ok_or(invalid_up)?;
        let (span, perspective) = match self.projection {
            Projection::Orthographic { height } => (height, false),
            Projection::Perspective {
                vertical_fov_degrees: fov,
            } => {
                if !(0. < fov && fov < 180.) {
                    return Err("vertical field of view must be between 0 and 180 degrees".into());
                }
                (2. * (0.5 * fov.to_radians()).tan(), true)
            }
        };
        let [w, h] = size.map(|n| n as f64);
        let aspect = self.aspect.unwrap_or(w / h);
        if !aspect.is_normal() || aspect <= 0. {
            return Err("camera aspect must be positive and finite".into());
        }
        let (width, height) = if aspect > w / h {
            (w, w / aspect)
        } else {
            (h * aspect, h)
        };
        let pitch = span / height;
        if !pitch.is_normal() || pitch <= 0. || pitch > 1e70 {
            return Err(
                "camera height or field of view must give a positive, representable pixel size"
                    .into(),
            );
        }
        Ok(Frame {
            eye: self.eye,
            forward,
            up,
            right,
            perspective,
            pitch,
            size,
            half: [width * 0.5, height * 0.5],
        })
    }
}

impl Frame {
    pub fn ray(&self, x: usize, y: usize) -> Option<(Point, Point)> {
        let [cx, cy] = self.center();
        if (x as f64 - cx).abs() >= self.half[0] || (y as f64 - cy).abs() >= self.half[1] {
            return None;
        }
        Some(self.ray_at(x as f64, y as f64))
    }

    fn center(&self) -> [f64; 2] {
        self.size.map(|n| (n - 1) as f64 * 0.5)
    }

    // Clipped segments can end exactly on a frame border, between pixel centers.
    pub fn ray_at(&self, x: f64, y: f64) -> (Point, Point) {
        let [cx, cy] = self.center();
        let offset = add(
            mul(self.right, (x - cx) * self.pitch),
            mul(self.up, (cy - y) * self.pitch),
        );
        if self.perspective {
            let v = add(self.forward, offset);
            (self.eye, mul(v, 1. / dot(v, v).sqrt()))
        } else {
            (add(self.eye, offset), self.forward)
        }
    }

    // Eye-relative vector to offsets from the viewport center and axial depth.
    fn project(&self, v: Point) -> Option<Point> {
        let z = dot(v, self.forward);
        let d = if self.perspective { z } else { 1. };
        (d > 0.).then(|| {
            [
                dot(v, self.right) / d / self.pitch,
                dot(v, self.up) / d / self.pitch,
                z,
            ]
        })
    }

    // Clip only authored segments. Intersect the parameter interval with
    // each half-space before the perspective divide, including the eye plane.
    pub fn segment(&self, a: Point, b: Point, focus: Option<&Focus>) -> Option<[Point; 2]> {
        let (mut lo, mut hi) = (0_f64, 1_f64);
        let mut clip = |p: f64, q: f64| {
            if p < 0. && q < 0. {
                return None;
            }
            if p < 0. {
                lo = lo.max(p / (p - q));
            } else if q < 0. {
                hi = hi.min(p / (p - q));
            }
            (lo <= hi).then_some(())
        };
        if let Some(Focus::Box { min, max }) = focus {
            for i in 0..3 {
                clip(a[i] - min[i], b[i] - min[i])?;
                clip(max[i] - a[i], max[i] - b[i])?;
            }
        }
        let [u, v] = [a, b].map(|p| sub(p, self.eye));
        let [z0, z1] = [u, v].map(|p| dot(p, self.forward));
        clip(z0, z1)?;
        let (w0, w1) = if self.perspective { (z0, z1) } else { (1., 1.) };
        for (axis, half) in [self.right, self.up].into_iter().zip(self.half) {
            let span = half * self.pitch;
            let (x, y) = (dot(u, axis), dot(v, axis));
            clip(w0 * span - x, w1 * span - y)?;
            clip(w0 * span + x, w1 * span + y)?;
        }
        // Screen coordinates at pixel centers, plus axial depth.
        let [cx, cy] = self.center();
        let endpoint = |t: f64| {
            let p = add(mul(u, 1. - t), mul(v, t));
            let [x, y, z] = self.project(p)?;
            Some([cx + x, cy - y, z])
        };
        Some([endpoint(lo)?, endpoint(hi)?])
    }
}

#[test]
fn camera_up_independence_does_not_depend_on_vector_length() {
    let mut camera = Camera {
        name: "Oblique".into(),
        eye: [5., 6., 7.],
        target: [0.; 3],
        up: [0.; 3],
        aspect: None,
        projection: Projection::Orthographic { height: 4. },
    };
    for scale in [1., -1e40, 1e-40] {
        camera.up = mul(camera.eye, scale);
        assert!(
            camera
                .frame([200; 2])
                .is_err_and(|e| e.contains("camera up"))
        );
        camera.up = [0., scale, 0.];
        assert!(camera.frame([200; 2]).is_ok());
    }
}

#[test]
fn fitted_cameras_enclose_each_part_box() {
    use mw_geom::Mesh;
    let part = |min, max| Mesh::from_faces(vec![min, max], &[]).unwrap();
    let a = part([-7., -3., 2.], [0., 4., 9.]);
    let b = part([1., -0.5, -4.], [2.5, 8., 1.]);
    let parts = [("tall", &a), ("wide", &b)];
    for size in [[300, 500], [480, 200]] {
        let aspect = size[0] as f64 / size[1] as f64;
        for camera in fit(&parts, aspect).unwrap() {
            let frame = camera.frame(size).unwrap();
            for (_, mesh) in parts {
                let b = mesh.bounds();
                for mask in 0..8 {
                    let p = from_fn(|i| {
                        if mask & (1 << i) == 0 {
                            b.min[i]
                        } else {
                            b.max[i]
                        }
                    });
                    let [x, y, _] = frame.project(sub(p, frame.eye)).unwrap();
                    assert!(dot(sub(p, frame.eye), frame.forward) > 0.);
                    assert!(x.abs() < size[0] as f64 / 2. && y.abs() < size[1] as f64 / 2.);
                }
            }
        }
    }
}
