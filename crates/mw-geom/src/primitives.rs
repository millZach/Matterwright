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
    out.positions.reserve_exact(vertices);
    out.indices.reserve_exact(indices);
    out.offsets.reserve_exact(nx * ny);
    let stride = (nx + 1) as u32;
    for j in 0..=ny {
        for i in 0..=nx {
            out.positions.push([
                width * (i as f64 / nx as f64 - 0.5),
                depth * (j as f64 / ny as f64 - 0.5),
                0.,
            ]);
            if i < nx && j < ny {
                let a = (out.positions.len() - 1) as u32;
                out.face(&[a, a + 1, a + 1 + stride, a + stride]);
            }
        }
    }
    out.region("surface", 0);
    out.finish()
}

// Each meridian point owns a ring of vertices or a single pole. An edge between
// poles sweeps no area. Otherwise increasing azimuth followed by profile order
// gives the outward normal for a counterclockwise XZ contour.
fn spin(points: &[Point], closed: bool, angle: f64, n: usize) -> Result<MeshBuilder, String> {
    let full = angle == 360.;
    let steps = n + usize::from(!full);
    let bands = points.len() - usize::from(!closed);
    check_size(
        steps * points.len(),
        (bands * n)
            .saturating_mul(4)
            .saturating_add(2 * points.len()),
    )?;
    let mut out = MeshBuilder::default();
    let mut starts = Vec::with_capacity(points.len());
    for &[r, _, z] in points {
        starts.push(out.positions.len() as u32);
        if r == 0. {
            out.positions.push([0., 0., z]);
        } else {
            for i in 0..steps {
                let (s, c) = sin_cos(angle * i as f64 / n as f64);
                out.positions.push([r * c, r * s, z]);
            }
        }
    }
    let at = |j: usize, i: usize| {
        starts[j]
            + if points[j][0] == 0. {
                0
            } else {
                (i % steps) as u32
            }
    };
    for j in 0..bands {
        let k = (j + 1) % points.len();
        if points[j][0] == 0. && points[k][0] == 0. {
            continue;
        }
        for i in 0..n {
            let (a, b, c, d) = (at(j, i), at(j, i + 1), at(k, i + 1), at(k, i));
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
        out.cap((0..points.len()).map(|j| at(j, 0)));
        out.cap((0..points.len()).rev().map(|j| at(j, n)));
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
    check_size(2 * n, 6 * n)?;
    let mut out = spin(&[[bottom, 0., -half], [top, 0., half]], false, 360., n)?;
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
    check_size(n * (rings - 1) + 2, (n * rings).saturating_mul(4))?;
    let points: Vec<_> = (0..=rings)
        .map(|j| {
            let (s, c) = sin_cos(180. * j as f64 / rings as f64);
            [r * s, 0., -r * c]
        })
        .collect();
    let mut out = spin(&points, false, 360., n)?;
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
    let n = count(&mut p, "major_segments", 3)?;
    let m = count(&mut p, "minor_segments", 3)?;
    check_size(n * m, (n * m).saturating_mul(4))?;
    let points: Vec<_> = (0..m)
        .map(|j| {
            let (s, c) = sin_cos(360. * j as f64 / m as f64);
            [major + minor * c, 0., minor * s]
        })
        .collect();
    let mut out = spin(&points, true, 360., n)?;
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
    let mut out = spin(&points, closed, angle, n)?;
    let caps = u32::from(closed && angle != 360.);
    let side = out.face_count() - 2 * caps;
    out.groups.insert("side".into(), (0..side).collect());
    out.groups
        .insert("start".into(), (side..side + caps).collect());
    out.region("end", side + caps);
    out.finish()
}
