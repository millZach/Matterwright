use crate::{
    Mesh, MeshBuilder, Point,
    builder::check_size,
    math::{cross, dot, length, rotate, sub, unit},
    polygon::{profile, projection, turn, validate, winding},
    primitives::positive,
};
use mw_core::Params;
use std::sync::Arc;

pub(crate) fn extrude(mut p: Params, _: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let mut points = p.take_points("profile")?;
    profile(&mut points, false, true)?;
    let h = positive(&mut p, "height")?;
    extrude_profile(points, h)
}

fn extrude_profile(points: Vec<Point>, h: f64) -> Result<Mesh, String> {
    let width = points.len();
    check_size(2 * width, 6 * width)?;
    let mut out = MeshBuilder {
        positions: points,
        ..MeshBuilder::default()
    };
    out.positions.reserve_exact(width);
    for i in 0..width {
        let [x, y, _] = out.positions[i];
        out.positions.push([x, y, h]);
    }
    connect(out, width, false)
}

#[test]
fn extrusion_reuses_the_owned_ring_with_room_for_both_layers() {
    let mut points = Vec::with_capacity(6);
    points.extend([[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
    let allocation = points.as_ptr();
    let mesh = extrude_profile(points, 1.).unwrap();
    assert_eq!(mesh.positions().as_ptr(), allocation);
}

// Each ring is counterclockwise when viewed from ahead on the path.
fn connect(mut out: MeshBuilder, width: usize, closed: bool) -> Result<Mesh, String> {
    let len = out.positions.len();
    let stop = if closed { len } else { len - width };
    for i in (0..stop).step_by(width) {
        let next = (i + width) % len;
        for j in 0..width {
            let k = (j + 1) % width;
            out.face(&[
                (i + j) as u32,
                (i + k) as u32,
                (next + k) as u32,
                (next + j) as u32,
            ]);
        }
    }
    out.region("side", 0);
    let start = out.face_count();
    if !closed {
        out.cap((0..width as u32).rev());
    }
    out.region("start", start);
    let end = out.face_count();
    if !closed {
        out.cap((len - width) as u32..len as u32);
    }
    out.region("end", end);
    out.finish()
}

struct Frame {
    tangent: Point,
    x: Point,
    distance: f64,
}

// Shortest rotation taking one unit tangent to the next. Splitting at the
// segment direction avoids ambiguous half-turns between distant bisectors.
fn transport(x: Point, from: Point, to: Point) -> Point {
    let v = cross(from, to);
    let w = cross(v, x);
    let h = cross(v, w);
    let k = 1. / (1. + dot(from, to));
    std::array::from_fn(|i| x[i] + w[i] + h[i] * k)
}

fn frames(path: &[Point], closed: bool) -> Result<(Vec<Frame>, f64), String> {
    let n = path.len();
    let mut directions = Vec::with_capacity(n);
    let mut total = 0.;
    for i in 0..n - usize::from(!closed) {
        let delta = sub(path[(i + 1) % n], path[i]);
        let direction = unit(delta)
            .ok_or_else(|| format!("path segment {i} must have finite nonzero length"))?;
        total += length(delta);
        directions.push((direction, total));
    }
    if !total.is_finite() {
        return Err("path length must be finite".into());
    }
    let mut frames = Vec::with_capacity(n);
    for i in 0..n {
        let tangent = if !closed && i == 0 {
            directions[0].0
        } else if !closed && i == n - 1 {
            directions[i - 1].0
        } else {
            let before = directions[(i + n - 1) % n].0;
            let after = directions[i].0;
            unit(std::array::from_fn(|k| before[k] + after[k]))
                .ok_or_else(|| format!("path reverses direction at point {i}"))?
        };
        let distance = if i == 0 { 0. } else { directions[i - 1].1 };
        frames.push(Frame {
            tangent,
            x: [0.; 3],
            distance,
        });
    }
    let t = frames[0].tangent;
    let mut seed = [0.; 3];
    let axis = (0..3)
        .min_by(|&i, &j| t[i].abs().total_cmp(&t[j].abs()))
        .unwrap();
    seed[axis] = 1.;
    frames[0].x = unit(cross(cross(t, seed), t)).unwrap();

    for (i, (direction, _)) in directions.into_iter().enumerate() {
        let t = frames[(i + 1) % n].tangent;
        let x = transport(frames[i].x, frames[i].tangent, direction);
        let x = transport(x, direction, t);
        let x = unit(cross(cross(t, x), t)).ok_or("undefined sweep frame")?;
        if i + 1 < n {
            frames[i + 1].x = x;
        } else {
            // Spread the residual roll of a closed 3D path by arc length.
            let first = frames[0].x;
            let correction = dot(t, cross(x, first)).atan2(dot(x, first));
            for f in &mut frames {
                f.x = rotate(
                    f.x,
                    f.tangent,
                    (correction * (f.distance / total)).sin_cos(),
                );
            }
        }
    }
    Ok((frames, total))
}

fn sweep_size(width: usize, sections: usize, closed: bool) -> Result<usize, String> {
    let size = sections.saturating_mul(width);
    // On an open path two caps replace one band of quads.
    let indices = size.saturating_mul(4) - if closed { 0 } else { 2 * width };
    check_size(size, indices)?;
    Ok(size)
}

#[test]
fn open_sweep_counts_only_emitted_corners() {
    assert_eq!(sweep_size(8192, 131072, false), Ok(1 << 30));
    assert!(sweep_size(8192, 131072, true).is_err());
    assert!(sweep_size(8192, 131073, false).is_err());
}

pub(crate) fn sweep(mut p: Params, _: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let mut points = p.take_points("profile")?;
    profile(&mut points, false, true)?;
    let mut path = p.take_points("path")?;
    let mut closed = p.take_boolean("closed")?;
    let end_scale = positive(&mut p, "end_scale")?;
    if path.len() > 1 && path.first() == path.last() {
        path.pop();
        closed = true;
    }
    if path.len() < 2 {
        return Err("path requires at least two points".into());
    }
    if closed && path.len() < 3 {
        return Err("closed path requires at least three points".into());
    }
    if closed && end_scale != 1. {
        return Err("closed path requires end_scale = 1".into());
    }
    let size = sweep_size(points.len(), path.len(), closed)?;
    let (frames, total) = frames(&path, closed)?;
    let mut out = MeshBuilder::default();
    out.positions.reserve(size);
    let mut section = Vec::with_capacity(points.len());
    for (origin, f) in path.into_iter().zip(frames) {
        let fraction = f.distance / total;
        let scale = 1. - fraction + end_scale * fraction;
        let y = cross(f.tangent, f.x);
        let start = out.positions.len();
        out.positions.extend(points.iter().map(|&[u, v, _]| {
            std::array::from_fn(|i| origin[i] + scale * (u * f.x[i] + v * y[i]))
        }));
        let ring = &out.positions[start..];
        if !ring.iter().flatten().all(|x| x.is_finite()) {
            return Err("sweep section coordinates must be finite".into());
        }
        // Rounding at a large origin can reverse or pinch a simple profile.
        let project = projection(f.tangent);
        let expected = turn([0.; 2], project(f.x), project(y));
        section.clear();
        section.extend(ring.iter().copied().map(project));
        if expected > 0. && section.iter().zip(&points).all(|(p, q)| *p == [q[0], q[1]]) {
            continue; // The original XY contour was already validated.
        }
        if validate(&section, true).and_then(|()| winding(&section)) != Ok(expected) {
            return Err(
                "sweep section collapses, crosses or reverses at this path position and scale"
                    .into(),
            );
        }
    }
    connect(out, points.len(), closed)
}
