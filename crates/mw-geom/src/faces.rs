//! Edits use set membership even if an imported group repeats a face ID.
mod offset;

use crate::{
    Crease, EdgeUse, Mesh, MeshBuilder, Point,
    math::{cross, dot, length, rotate, sin_cos, unit},
    modify::{has_nonzero_triangle, surviving_creases},
    topology::edge,
};
use mw_core::Params;
pub(crate) use offset::{extrude, inset};
use std::{collections::BTreeMap, sync::Arc};

impl Mesh {
    /// Look up the original face IDs, including an empty group if present.
    pub fn group_faces(&self, name: &str) -> Result<&[u32], String> {
        self.face_groups()
            .get(name)
            .map(Vec::as_slice)
            .ok_or_else(|| {
                let names = self.face_groups().keys().cloned().collect::<Vec<_>>();
                let available = if names.is_empty() {
                    "(none)".into()
                } else {
                    names.join(", ")
                };
                format!("unknown face group '{name}', available groups: {available}")
            })
    }

    fn selection(&self, name: &str) -> Result<Vec<bool>, String> {
        let ids = self.group_faces(name)?;
        if ids.is_empty() {
            return Err(format!("face group '{name}' is empty"));
        }
        let mut mask = vec![false; self.face_count()];
        for &i in ids {
            mask[i as usize] = true;
        }
        Ok(mask)
    }

    /// Single-use edges within this group, in endpoint order and face winding.
    /// Includes edges on the boundary of an open surface.
    pub fn group_boundary(&self, name: &str) -> Result<Vec<EdgeUse>, String> {
        let mask = self.selection(name)?;
        Ok(self
            .edge_topology()
            .edges()
            .filter_map(|(_, uses)| boundary_use(uses, &mask))
            .collect())
    }

    fn corner_range(&self, id: usize) -> std::ops::Range<usize> {
        let offsets = self.face_offsets();
        offsets[id] as usize..offsets[id + 1] as usize
    }

    fn polygon(&self, id: usize) -> &[u32] {
        &self.indices()[self.corner_range(id)]
    }

    fn normal(&self, id: usize) -> Result<Point, String> {
        unit(self.face_area_vector(self.polygon(id)).0)
            .ok_or_else(|| format!("face {id} has no defined normal"))
    }
}

fn boundary_use(uses: &[EdgeUse], mask: &[bool]) -> Option<EdgeUse> {
    let mut selected = uses.iter().filter(|u| mask[u.face as usize]);
    let first = *selected.next()?;
    selected.next().is_none().then_some(first)
}

fn group_name(params: &mut Params, key: &str) -> Result<String, String> {
    let name = params.take_text(key)?;
    if name.is_empty() || name.trim() != name || name.contains(',') {
        return Err(format!(
            "{key} needs a nonempty group name without commas or outer spaces"
        ));
    }
    Ok(name)
}

fn check_angle(params: &mut Params) -> Result<f64, String> {
    let angle = params.take_float("angle")?;
    if !(0. ..=180.).contains(&angle) {
        return Err("angle must be between 0 and 180 degrees".into());
    }
    Ok(angle)
}

fn exceeds_angle(a: Point, b: Point, threshold: f64) -> bool {
    let degrees = length(cross(a, b)).atan2(dot(a, b)).to_degrees();
    degrees - threshold > 1e-9
}

// Keep the mean offset separate so rounding at a distant origin is never
// amplified by a subsequent scale or rotation.
fn local_centroid(points: impl Iterator<Item = Point> + Clone) -> (Point, Point) {
    let mut rest = points.clone();
    let mut origin = rest.next().expect("faces and selections are nonempty");
    let mut sum = [0_f64; 3];
    let mut correction = [0.; 3];
    let mut count = 1_u32;
    for p in rest {
        for i in 0..3 {
            let delta = (p[i] - origin[i]) - correction[i];
            let next = sum[i] + delta;
            correction[i] = (next - sum[i]) - delta;
            sum[i] = next;
        }
        count += 1;
    }
    let count = f64::from(count);
    let offset = std::array::from_fn(|i| {
        let mean = sum[i] / count;
        if mean.is_finite() {
            return mean;
        }
        // Opposite extremes can overflow even when taking the first difference.
        origin[i] = 0.;
        let scale = points.clone().map(|p| p[i].abs()).fold(0., f64::max);
        let scaled = points.clone().map(|p| p[i] / scale).sum::<f64>();
        (scaled / count) * scale
    });
    (origin, offset)
}

fn within_bounds(points: impl Iterator<Item = Point> + Clone, min: Point, max: Point) -> bool {
    let (origin, offset) = local_centroid(points.clone());
    (0..3).all(|i| {
        let mean = origin[i] + offset[i];
        let bound = mean.clamp(min[i], max[i]);
        if mean == bound {
            return true;
        }
        let scale = points
            .clone()
            .map(|p| p[i].abs())
            .fold(bound.abs(), f64::max);
        (mean - bound).abs() <= 4. * f64::EPSILON * scale
    })
}

fn doubles_back(corner: [u32; 3], positions: &[Point]) -> bool {
    let [a, b, c] = corner.map(|v| positions[v as usize]);
    // A straight continuation has b between a and c on every axis.
    (0..3).any(|i| b[i] < a[i].min(c[i]) || b[i] > a[i].max(c[i]))
        && !has_nonzero_triangle(&corner, |v| positions[v as usize])
}

// Only moves can preserve an existing defect at the same edge or corner.
fn check_edges(face: &[u32], positions: &[Point], before: Option<&[Point]>) -> Result<(), String> {
    let mut previous = face[face.len() - 1];
    for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
        let (i, j) = (a as usize, b as usize);
        if positions[i] == positions[j] && before.is_none_or(|old| old[i] != old[j]) {
            return Err(format!("edit collapses edge [{a}, {b}]"));
        }
        let corner = [previous, a, b];
        if doubles_back(corner, positions) && before.is_none_or(|old| !doubles_back(corner, old)) {
            return Err(format!(
                "edit collapses corner at vertex {a}: edge doubles back"
            ));
        }
        previous = a;
    }
    Ok(())
}

pub(crate) fn select(mut p: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let mesh = &inputs[0];
    let group = group_name(&mut p, "group")?;
    let from = p.take_text("from")?;
    let subtract = p.take_text("subtract")?;
    let mut mask = vec![from.is_empty(); mesh.face_count()];
    for (names, include) in [(from, true), (subtract, false)] {
        if !names.is_empty() {
            for name in names.split(',') {
                for &i in mesh.group_faces(name.trim())? {
                    mask[i as usize] = include;
                }
            }
        }
    }
    let ids = p.take_faces("face_ids")?;
    match ids.as_slice() {
        [] => {}
        [row] => {
            let mut listed = vec![false; mesh.face_count()];
            for &i in row {
                *listed.get_mut(i as usize).ok_or_else(|| {
                    format!("face ID {i} out of bounds for {} faces", mesh.face_count())
                })? = true;
            }
            for (keep, present) in mask.iter_mut().zip(listed) {
                *keep &= present;
            }
        }
        _ => return Err("face_ids expects a single row of zero-based face numbers".into()),
    }
    let bounds = p.take_points("bounds")?;
    let bounds = match bounds.as_slice() {
        [] => None,
        &[min, max] if (0..3).all(|i| min[i] <= max[i]) => Some((min, max)),
        _ => {
            return Err(
                "bounds expects [minimum, maximum] with minimum <= maximum on each axis".into(),
            );
        }
    };
    let normal = unit(p.take_vec3("normal")?);
    let angle = check_angle(&mut p)?;
    if normal.is_none() && angle != 0. {
        return Err("angle requires a nonzero normal".into());
    }
    let mut faces = Vec::new();
    let mut corners = Vec::new();
    for (i, keep) in mask.into_iter().enumerate() {
        if !keep {
            continue;
        }
        if let Some((min, max)) = bounds {
            // Sum in vertex order even at the edge of the rounding band.
            corners.clear();
            corners.extend_from_slice(mesh.polygon(i));
            corners.sort_unstable();
            let points = corners.iter().map(|&v| mesh.positions()[v as usize]);
            if !within_bounds(points, min, max) {
                continue;
            }
        }
        if let Some(n) = normal
            && exceeds_angle(mesh.normal(i)?, n, angle)
        {
            continue;
        }
        faces.push(i as u32);
    }
    if faces.is_empty() {
        return Err(format!("selection for '{group}' matched no faces"));
    }
    Ok(mesh.with_group(group, faces))
}

pub(crate) fn move_faces(mut p: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let mesh = &inputs[0];
    let selected = mesh.selection(&p.take_text("group")?)?;
    let mut vertices = vec![false; mesh.vertex_count()];
    for (face, keep) in mesh.faces().zip(selected) {
        if keep {
            for &i in face {
                vertices[i as usize] = true;
            }
        }
    }
    let offset = p.take_vec3("offset")?;
    let factors = p.take_vec3("factors")?;
    let axis = unit(p.take_vec3("axis")?).ok_or("axis must have nonzero length")?;
    let angle = p.take_float("angle")? % 360.;
    let rotation = sin_cos(angle);
    let (origin, pivot) = match p.take_points("pivot")?.as_slice() {
        [] if factors == [1.; 3] && angle == 0. => ([0.; 3], [0.; 3]),
        [] => local_centroid(
            mesh.positions()
                .iter()
                .zip(&vertices)
                .filter_map(|(&v, &yes)| yes.then_some(v)),
        ),
        &[point] => (point, [0.; 3]),
        _ => return Err("pivot expects a single point or [] for the group centroid".into()),
    };
    let original = |v: u32| mesh.positions()[v as usize];
    if factors.contains(&0.) {
        // Only the zero factors can remove a dimension. Check that projection
        // before the invertible part of the transform can round a line into a sliver.
        let projected = |v| {
            let point = original(v);
            std::array::from_fn(|i| if factors[i] == 0. { 0. } else { point[i] })
        };
        for (i, face) in mesh.faces().enumerate() {
            if face.iter().all(|&v| vertices[v as usize])
                && !has_nonzero_triangle(face, projected)
                && has_nonzero_triangle(face, original)
            {
                return Err(format!("move collapses face {i}"));
            }
        }
    }
    // A coordinate parallel to the rotation axis contributes nothing to the
    // turn. Keep it out of the rotation even for a very distant supplied pivot.
    let turns: [bool; 3] = std::array::from_fn(|i| {
        angle != 0. && (axis[(i + 1) % 3] != 0. || axis[(i + 2) % 3] != 0.)
    });
    let mut positions = mesh.positions().to_vec();
    for (point, selected) in positions.iter_mut().zip(vertices) {
        if !selected {
            continue;
        }
        let local: Point = std::array::from_fn(|i| (point[i] - origin[i]) - pivot[i]);
        let turned = if angle == 0. {
            [0.; 3]
        } else {
            let scaled = std::array::from_fn(|i| {
                if turns[i] && factors[i] != 0. {
                    local[i] * factors[i]
                } else {
                    0.
                }
            });
            rotate(scaled, axis, rotation)
        };
        for i in 0..3 {
            if turns[i] {
                point[i] += turned[i] - local[i];
            } else if factors[i] == 0. {
                point[i] = origin[i] + pivot[i];
            } else if factors[i] != 1. {
                point[i] += (factors[i] - 1.) * local[i];
            }
            if offset[i] != 0. {
                point[i] += offset[i];
            }
        }
    }
    let moved = mesh.with_positions(positions)?;
    for (i, face) in mesh.faces().enumerate() {
        if !face
            .iter()
            .any(|&v| mesh.positions()[v as usize] != moved.positions()[v as usize])
        {
            continue;
        }
        check_edges(face, moved.positions(), Some(mesh.positions()))
            .map_err(|e| format!("face {i}: {e}"))?;
        if !has_nonzero_triangle(face, |v| moved.positions()[v as usize])
            && has_nonzero_triangle(face, original)
        {
            return Err(format!("move collapses face {i}"));
        }
    }
    Ok(moved)
}

pub(crate) fn delete(mut p: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let mesh = &inputs[0];
    let selected = mesh.selection(&p.take_text("group")?)?;
    if selected.iter().all(|&remove| remove) {
        return Err("cannot delete every face: at least one face must remain".into());
    }
    // Only previously used vertices can become orphaned. A surviving face
    // clears the removal mark even if other faces at the vertex are deleted.
    let mut remap = vec![0; mesh.vertex_count()];
    for &i in mesh.indices() {
        remap[i as usize] = u32::MAX;
    }
    for (face, &remove) in mesh.faces().zip(&selected) {
        if !remove {
            for &i in face {
                remap[i as usize] = 0;
            }
        }
    }
    let mut out = MeshBuilder::default();
    for (v, &point) in remap.iter_mut().zip(mesh.positions()) {
        if *v == 0 {
            *v = out.positions.len() as u32;
            out.positions.push(point);
        }
    }
    let mut starts = Vec::with_capacity(mesh.face_count() + 1);
    for (face, remove) in mesh.faces().zip(selected) {
        starts.push(out.face_count());
        if !remove {
            out.cap(face.iter().map(|&i| remap[i as usize]));
        }
    }
    starts.push(out.face_count());
    out.remap_groups(mesh, &starts);
    out.creases = surviving_creases(
        &out,
        mesh.creases().iter().filter_map(|c| {
            let edge = c.edge.map(|v| remap[v as usize]);
            (!edge.contains(&u32::MAX)).then_some(Crease { edge, ..*c })
        }),
    );
    out.finish()
}

pub(crate) fn crease(mut p: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let mesh = &inputs[0];
    let selected = mesh.selection(&p.take_text("group")?)?;
    let mode = p.take_text("mode")?;
    let angle = check_angle(&mut p)?;
    let sharpness = p.take_float("sharpness")?;
    if !(0. ..=1.).contains(&sharpness) {
        return Err("sharpness must be between 0 and 1".into());
    }
    let mut creases: BTreeMap<_, _> = mesh
        .creases()
        .iter()
        .map(|c| (edge(c.edge[0], c.edge[1]), c.sharpness))
        .collect();
    // A cap may have thousands of edges. Compute its normal just once.
    let normals = if mode == "angle" {
        mesh.face_normals()
    } else {
        Vec::new()
    };
    let normal = |face: u32| {
        let n = normals[face as usize];
        (n != [0.; 3])
            .then_some(n)
            .ok_or_else(|| format!("face {face} has no defined normal"))
    };
    let mut matched = false;
    for (key, uses) in mesh.edge_topology().edges() {
        if !uses.iter().any(|u| selected[u.face as usize]) {
            continue;
        }
        let apply = match mode.as_str() {
            "boundary" => boundary_use(uses, &selected).is_some(),
            "all" => true,
            "angle" => match uses {
                [_] => false,
                [a, b] => exceeds_angle(normal(a.face)?, normal(b.face)?, angle),
                _ => {
                    return Err(format!(
                        "edge {key:?} has no unique angle between two faces"
                    ));
                }
            },
            _ => return Err("mode must be boundary, all or angle".into()),
        };
        if apply {
            matched = true;
            if sharpness == 0. {
                creases.remove(&key);
            } else {
                creases.insert(key, sharpness);
            }
        }
    }
    if !matched {
        return Err(format!("no edges matched crease mode '{mode}'"));
    }
    mesh.with_creases(
        creases
            .into_iter()
            .map(|(edge, sharpness)| Crease { edge, sharpness })
            .collect(),
    )
}
