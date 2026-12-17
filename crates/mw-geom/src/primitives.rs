use crate::{Mesh, MeshBuilder, Point, builder::check_size, math::sin_cos, polygon::profile};
use mw_core::Params;
use std::sync::Arc;

pub(crate) fn positive(params: &mut Params, name: &str) -> Result<f64, String> {
    let n = params.take_float(name)?;
    if n <= 0. {
        return Err(format!("{name} must be positive"));
    }
    Ok(n)
}

pub(crate) fn count(params: &mut Params, name: &str, min: i64) -> Result<usize, String> {
    let n = params.take_integer(name)?;
    if n < min || n > u32::MAX as i64 {
        return Err(format!("{name} must be at least {min} and fit in u32"));
    }
    Ok(n as usize)
}

pub(crate) fn grid(mut p: Params, _: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let width = positive(&mut p, "width")?;
    let depth = positive(&mut p, "depth")?;
    let nx = count(&mut p, "x_divisions", 1)?;
    let ny = count(&mut p, "y_divisions", 1)?;
    let mut out = MeshBuilder::default();
    let vertices = (nx + 1).saturating_mul(ny + 1);
    let indices = (nx * ny).saturating_mul(4);
    check_size(vertices, indices)?;
    for (name, length, divisions) in [("width", width, nx), ("depth", depth, ny)] {
        if length * 0.5 == 0. || length < divisions as f64 * f64::from_bits(1) {
            return Err(format!(
                "{name} is too small to represent centered grid divisions"
            ));
        }
    }
    out.positions.reserve_exact(vertices);
    out.indices.reserve_exact(indices);
    out.offsets.reserve_exact(nx * ny);
    let stride = (nx + 1) as u32;
    for j in 0..=ny {
        for i in 0..=nx {
            let vertex = [
                width * (i as f64 / nx as f64 - 0.5),
                depth * (j as f64 / ny as f64 - 0.5),
                0.,
            ];
            if j == 0 && i > 0 && vertex[0] == out.positions[i - 1][0] {
                return Err("width is too small to represent grid divisions".into());
            }
            if i == 0 && j > 0 && vertex[1] == out.positions[(j - 1) * (nx + 1)][1] {
                return Err("depth is too small to represent grid divisions".into());
            }
            out.positions.push(vertex);
            if i < nx && j < ny {
                let a = (out.positions.len() - 1) as u32;
                out.face(&[a, a + 1, a + 1 + stride, a + stride]);
            }
        }
    }
    out.region("surface", 0);
    out.finish()
}

// Count the stored corners, including only caps that will actually be emitted.
// Generated meridians can do this before allocating any samples.
struct SpinSize {
    rings: usize,
    poles: usize,
    corners_per_step: usize,
    cap_corners: usize,
}

impl SpinSize {
    fn profile(points: &[Point], closed: bool, cap_corners: usize) -> Self {
        let poles = points.iter().filter(|p| p[0] == 0.).count();
        let bands = points.len() - usize::from(!closed);
        let mut corners_per_step = 0;
        for j in 0..bands {
            let k = (j + 1) % points.len();
            corners_per_step += match (points[j][0] == 0., points[k][0] == 0.) {
                (true, true) => 0,
                (false, false) => 4,
                _ => 3,
            };
        }
        Self {
            rings: points.len() - poles,
            poles,
            corners_per_step,
            cap_corners,
        }
    }

    fn sphere(bands: usize) -> Self {
        Self {
            rings: bands - 1,
            poles: 2,
            corners_per_step: 4 * bands - 2,
            cap_corners: 0,
        }
    }

    fn torus(rings: usize) -> Self {
        Self {
            rings,
            poles: 0,
            corners_per_step: 4 * rings,
            cap_corners: 0,
        }
    }

    fn check(&self, n: usize, full: bool) -> Result<(), String> {
        let steps = n + usize::from(!full);
        check_size(
            steps.saturating_mul(self.rings).saturating_add(self.poles),
            n.saturating_mul(self.corners_per_step)
                .saturating_add(self.cap_corners),
        )
    }
}

#[test]
fn full_turn_capacity_excludes_end_caps() {
    // Boundary tests use counts only, without allocating the meridians.
    let m = 306_783_379;
    assert!(SpinSize::torus(m).check(3, true).is_ok());
    assert!(SpinSize::sphere(m).check(3, true).is_ok());
    let last = u32::MAX as usize / 12;
    assert!(SpinSize::torus(last + 1).check(3, true).is_err());
    assert!(
        SpinSize::sphere(2)
            .check(u32::MAX as usize / 6, true)
            .is_ok()
    );
    assert!(SpinSize::sphere(last + 2).check(3, true).is_err());
}

// Each meridian point owns a ring of vertices or a single pole. An edge between
// poles sweeps no area. Otherwise increasing azimuth followed by profile order
// gives the outward normal for a counterclockwise XZ contour.
fn spin(
    size: SpinSize,
    points: impl IntoIterator<Item = Point>,
    closed: bool,
    angle: f64,
    n: usize,
) -> Result<MeshBuilder, String> {
    let full = angle == 360.;
    size.check(n, full)?;
    let steps = n + usize::from(!full);
    let count = size.rings + size.poles;
    let bands = count - usize::from(!closed);
    let mut out = MeshBuilder::default();
    let mut starts = Vec::with_capacity(count + 1);
    let mut poles = 0;
    for [r, _, z] in points {
        let start = out.positions.len();
        starts.push(start as u32);
        if r == 0. {
            poles += 1;
            if poles > size.poles {
                return Err("radius is too small to represent distinct rings".into());
            }
            out.positions.push([0., 0., z]);
        } else {
            for i in 0..steps {
                let (s, c) = sin_cos(angle * i as f64 / n as f64);
                let vertex = [r * c, r * s, z];
                if i > 0
                    && (vertex == out.positions[start + i - 1] || vertex == out.positions[start])
                {
                    return Err(
                        "angle or radius too small to represent distinct angular samples".into(),
                    );
                }
                out.positions.push(vertex);
            }
        }
    }
    starts.push(out.positions.len() as u32);
    let pole = |j: usize| starts[j + 1] - starts[j] == 1;
    let at = |j: usize, i: usize| starts[j] + if pole(j) { 0 } else { (i % steps) as u32 };
    for j in 0..bands {
        let k = (j + 1) % count;
        if out.positions[at(j, 0) as usize] == out.positions[at(k, 0) as usize] {
            return Err("radius is too small to represent distinct profile samples".into());
        }
        if pole(j) && pole(k) {
            continue;
        }
        for i in 0..n {
            let (a, b, c, d) = (at(j, i), at(j, i + 1), at(k, i + 1), at(k, i));
            // The first meridian was checked above. Include the far end of a partial turn.
            if out.positions[b as usize] == out.positions[c as usize] {
                return Err("radius is too small to represent distinct profile samples".into());
            }
            if a == b {
                out.face(&[a, c, d]);
            } else if c == d {
                out.face(&[a, b, c]);
            } else {
                out.face(&[a, b, c, d]);
            }
        }
    }
    if out.face_count() == 0 {
        return Err("profile cannot lie entirely on the axis".into());
    }
    if closed && !full {
        out.cap((0..count).map(|j| at(j, 0)));
        out.cap((0..count).rev().map(|j| at(j, n)));
    }
    Ok(out)
}

pub(crate) fn cylinder(mut p: Params, _: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let bottom = p.take_float("bottom_radius")?;
    let top = p.take_float("top_radius")?;
    let half = positive(&mut p, "height")? * 0.5;
    if half == 0. {
        return Err("height is too small to represent a centered cylinder".into());
    }
    let n = count(&mut p, "segments", 3)?;
    let caps = p.take_boolean("caps")?;
    if bottom < 0. || top < 0. || (bottom == 0. && top == 0.) {
        return Err("radii must be nonnegative with at least one positive radius".into());
    }
    let points = [[bottom, 0., -half], [top, 0., half]];
    let rings = usize::from(bottom > 0.) + usize::from(top > 0.);
    let size = SpinSize::profile(&points, false, if caps { rings * n } else { 0 });
    let mut out = spin(size, points, false, 360., n)?;
    out.region("side", 0);
    let start = out.face_count();
    if caps && bottom > 0. {
        out.cap((0..n as u32).rev());
    }
    out.region("start", start);
    let end = out.face_count();
    if caps && top > 0. {
        let limit = out.positions.len() as u32;
        out.cap(limit - n as u32..limit);
    }
    out.region("end", end);
    out.finish()
}

pub(crate) fn sphere(mut p: Params, _: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let r = positive(&mut p, "radius")?;
    let n = count(&mut p, "segments", 3)?;
    let rings = count(&mut p, "rings", 2)?;
    let points = (0..=rings).map(|j| {
        let (s, c) = sin_cos(180. * j as f64 / rings as f64);
        [r * s, 0., -r * c]
    });
    let mut out = spin(SpinSize::sphere(rings), points, false, 360., n)?;
    let n = n as u32;
    let north = out.face_count() - n;
    out.groups.insert("south".into(), (0..n).collect());
    out.groups.insert("side".into(), (n..north).collect());
    out.region("north", north);
    out.finish()
}

pub(crate) fn torus(mut p: Params, _: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let major = positive(&mut p, "major_radius")?;
    let minor = positive(&mut p, "minor_radius")?;
    if major <= minor {
        return Err("major_radius must exceed minor_radius".into());
    }
    if !(major + minor).is_finite() {
        return Err("major_radius + minor_radius must be finite".into());
    }
    if major + minor == major || major - minor == major {
        return Err("minor_radius is too small to represent at this major_radius".into());
    }
    let n = count(&mut p, "major_segments", 3)?;
    let m = count(&mut p, "minor_segments", 3)?;
    let points = (0..m).map(|j| {
        let (s, c) = sin_cos(360. * j as f64 / m as f64);
        [major + minor * c, 0., minor * s]
    });
    let mut out = spin(SpinSize::torus(m), points, true, 360., n)?;
    out.region("surface", 0);
    out.finish()
}

pub(crate) fn revolve(mut p: Params, _: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let mut points = p.take_points("profile")?;
    let closed = profile(&mut points, true, p.take_boolean("closed")?)?;
    let angle = positive(&mut p, "angle")?;
    if angle > 360. {
        return Err("angle must not exceed 360 degrees".into());
    }
    let n = count(&mut p, "segments", 3)?;
    let caps = u32::from(closed && angle != 360.);
    let size = SpinSize::profile(&points, closed, 2 * caps as usize * points.len());
    let mut out = spin(size, points, closed, angle, n)?;
    let side = out.face_count() - 2 * caps;
    out.groups.insert("side".into(), (0..side).collect());
    out.groups
        .insert("start".into(), (side..side + caps).collect());
    out.region("end", side + caps);
    out.finish()
}
