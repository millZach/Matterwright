//! Extrusion and inset both replace a patch in place and bridge its old
//! boundary to its new boundary. Only the displacement rule differs.
use super::{check_edges, group_name};
use crate::{
    Crease, Mesh, MeshBuilder, Point,
    builder::check_size,
    math::{area_vector, cross, dot, sub, unit},
    modify::surviving_creases,
    primitives::positive,
    topology::{edge, unite},
};
use mw_core::Params;
use std::{collections::BTreeMap, sync::Arc};

pub(crate) fn extrude(mut p: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let distance = p.take_float("distance")?;
    if distance == 0. {
        return Err("extrusion distance must be nonzero".into());
    }
    offset(
        &inputs[0],
        &p.take_text("group")?,
        group_name(&mut p, "walls")?,
        distance,
        Offset::Extrude {
            individual: p.take_boolean("individual")?,
        },
    )
}

pub(crate) fn inset(mut p: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    offset(
        &inputs[0],
        &p.take_text("group")?,
        group_name(&mut p, "rim")?,
        positive(&mut p, "distance")?,
        Offset::Inset,
    )
}

enum Offset {
    Extrude { individual: bool },
    Inset,
}

// Store corner offsets, so the same side identifies both the old and new edge.
#[derive(Clone, Copy)]
struct Side {
    face: u32,
    start: u32,
    end: u32,
}

impl Side {
    fn vertices(self, indices: &[u32]) -> [u32; 2] {
        [indices[self.start as usize], indices[self.end as usize]]
    }

    fn key(self, indices: &[u32]) -> [u32; 2] {
        let [a, b] = self.vertices(indices);
        edge(a, b)
    }
}

fn sides(mesh: &Mesh, selected: &[bool]) -> impl Iterator<Item = Side> {
    selected
        .iter()
        .enumerate()
        .filter(|&(_, &yes)| yes)
        .flat_map(|(face, _)| {
            let range = mesh.corner_range(face);
            range
                .clone()
                .zip(range.cycle().skip(1))
                .map(move |(a, b)| Side {
                    face: face as u32,
                    start: a as u32,
                    end: b as u32,
                })
        })
}

// Connect corners across paired edges only. Two patches can touch at a
// vertex without sharing a single edge or a displacement direction.
fn split(
    mesh: &Mesh,
    selected: &[bool],
    individual: bool,
) -> Result<(MeshBuilder, Vec<Side>), String> {
    let count = selected
        .iter()
        .enumerate()
        .filter(|&(_, &yes)| yes)
        .map(|(i, _)| mesh.corner_range(i).len())
        .sum();
    let mut sides_by_edge = Vec::with_capacity(count);
    sides_by_edge.extend(sides(mesh, selected));
    let mut parents = Vec::new();
    let boundary = if individual {
        sides_by_edge
    } else {
        parents = (0..mesh.indices().len()).collect();
        let key = |side: &Side| side.key(mesh.indices());
        sides_by_edge.sort_unstable_by_key(key);
        let mut boundary = Vec::new();
        for uses in sides_by_edge.chunk_by(|a, b| key(a) == key(b)) {
            match uses {
                [a] => boundary.push(*a),
                [a, b]
                    if a.face != b.face
                        && a.vertices(mesh.indices()) != b.vertices(mesh.indices()) =>
                {
                    unite(&mut parents, a.start as usize, b.end as usize);
                    unite(&mut parents, a.end as usize, b.start as usize);
                }
                _ => {
                    return Err(format!(
                        "selected edge {:?} needs one use or two oppositely wound faces",
                        key(&uses[0])
                    ));
                }
            }
        }
        drop(sides_by_edge);
        boundary.sort_unstable_by_key(|side| side.start);
        boundary
    };
    check_size(
        mesh.vertex_count() + boundary.len(),
        mesh.indices().len() + 4 * boundary.len(),
    )?;
    let mut reserved = vec![false; mesh.vertex_count()];
    for (face, &yes) in mesh.faces().zip(selected) {
        if !yes {
            for &v in face {
                reserved[v as usize] = true;
            }
        }
    }
    for side in &boundary {
        let [a, _] = side.vertices(mesh.indices());
        reserved[a as usize] = true;
    }
    let mut out = MeshBuilder {
        positions: Vec::with_capacity(mesh.vertex_count() + boundary.len()),
        indices: Vec::with_capacity(mesh.indices().len() + 4 * boundary.len()),
        offsets: Vec::with_capacity(mesh.face_offsets().len() + boundary.len()),
        groups: mesh.face_groups().clone(),
        ..MeshBuilder::default()
    };
    out.positions.extend_from_slice(mesh.positions());
    out.indices.extend_from_slice(mesh.indices());
    out.offsets.extend_from_slice(mesh.face_offsets());
    for (i, &yes) in selected.iter().enumerate() {
        if !yes {
            continue;
        }
        for j in mesh.corner_range(i) {
            // Union always points to an earlier corner, already remapped.
            if !individual && parents[j] != j {
                out.indices[j] = out.indices[parents[j]];
                continue;
            }
            // Reuse an interior vertex unless another fan still needs it.
            let v = mesh.indices()[j] as usize;
            if reserved[v] {
                check_size(out.positions.len() + 1, 0)?;
                out.indices[j] = out.positions.len() as u32;
                out.positions.push(mesh.positions()[v]);
            }
            reserved[v] = true;
        }
    }
    Ok((out, boundary))
}

fn displaced(point: Point, delta: Point, distance: f64) -> Result<Point, String> {
    let moved: Point = std::array::from_fn(|i| point[i] + distance * delta[i]);
    if !moved.iter().all(|x| x.is_finite()) {
        return Err("distance produces a non-finite vertex".into());
    }
    if moved == point {
        return Err("distance is too small to move a vertex at this scale".into());
    }
    Ok(moved)
}

fn displace_along_normals(
    mesh: &Mesh,
    selected: &[bool],
    distance: f64,
    out: &mut MeshBuilder,
) -> Result<(), String> {
    // Accumulate incident unit normals in the destination positions. Read
    // original coordinates from the immutable input until the last pass.
    let mut pending = vec![false; out.positions.len()];
    for (i, &yes) in selected.iter().enumerate() {
        if yes {
            let n = mesh.normal(i)?;
            for &v in &out.indices[mesh.corner_range(i)] {
                let sum = &mut out.positions[v as usize];
                if !pending[v as usize] {
                    *sum = [0.; 3];
                    pending[v as usize] = true;
                }
                for j in 0..3 {
                    sum[j] += n[j];
                }
            }
        }
    }
    for (i, &yes) in selected.iter().enumerate() {
        if yes {
            for j in mesh.corner_range(i) {
                let v = out.indices[j] as usize;
                if pending[v] {
                    let original = mesh.indices()[j];
                    let n = unit(out.positions[v])
                        .ok_or_else(|| format!("selected normals cancel at vertex {original}"))?;
                    out.positions[v] = displaced(mesh.positions()[original as usize], n, distance)
                        .map_err(|e| format!("face {i}: {e}"))?;
                    pending[v] = false;
                }
            }
        }
    }
    Ok(())
}

// Work per unit of inset width so a planar miter keeps its original rounding.
fn inset_miter(u1: Point, n1: Point, u2: Point, n2: Point) -> Result<Point, String> {
    let bisector: Point = std::array::from_fn(|i| u1[i] + u2[i]);
    let denominator = 0.5 * dot(bisector, bisector);
    if denominator == 0. {
        return Err("inset boundary doubles back at a corner".into());
    }
    let shortest = bisector.map(|x| x / denominator);
    let (h1, h2) = (dot(shortest, n1), dot(shortest, n2));
    if h1.abs() <= 1e-6 && h2.abs() <= 1e-6 {
        return Ok(shortest);
    }

    // Sliding along k preserves both widths. Minimize the sum of squared
    // distances to the two face planes, reaching zero for equal fold angles.
    let Some(k) = unit(cross(u1, u2)) else {
        return Ok(shortest);
    };
    let (a, b) = (dot(k, n1), dot(k, n2));
    let weight = a * a + b * b;
    if weight == 0. {
        return Ok(shortest);
    }
    let slide = -(h1 * a + h2 * b) / weight;
    Ok(std::array::from_fn(|i| shortest[i] + slide * k[i]))
}

fn displace_boundary_inward(
    mesh: &Mesh,
    boundary: &[Side],
    distance: f64,
    out: &mut MeshBuilder,
) -> Result<(), String> {
    if boundary.is_empty() {
        return Err("inset requires a region with a boundary".into());
    }
    let mut first = BTreeMap::new();
    for run in boundary.chunk_by(|a, b| a.face == b.face) {
        let n = mesh.normal(run[0].face as usize)?;
        for side in run {
            let [a, b] = side
                .vertices(mesh.indices())
                .map(|i| mesh.positions()[i as usize]);
            let tangent = unit(sub(b, a)).ok_or_else(|| {
                format!(
                    "inset needs a finite nonzero boundary edge {:?}",
                    side.key(mesh.indices())
                )
            })?;
            let inward = unit(cross(n, tangent)).ok_or("undefined inward direction at boundary")?;
            for (original, v) in side
                .vertices(mesh.indices())
                .into_iter()
                .zip(side.vertices(&out.indices))
            {
                if let Some((previous, normal)) = first.remove(&v) {
                    let miter = inset_miter(previous, normal, inward, n)?;
                    let point = mesh.positions()[original as usize];
                    let moved = displaced(point, miter, distance)
                        .map_err(|e| format!("face {}: {e}", side.face))?;
                    // Near a reversal the rounded bisector can lose a component.
                    // Check both widths on the actual stored displacement.
                    let delta = sub(moved, point);
                    for direction in [previous, inward] {
                        if (dot(delta, direction) - distance).abs() > distance * 1e-6 {
                            return Err(format!(
                                "cannot preserve inset width at vertex {original}"
                            ));
                        }
                    }
                    out.positions[v as usize] = moved;
                } else {
                    first.insert(v, (inward, n));
                }
            }
        }
    }
    if !first.is_empty() {
        return Err("inset needs complete boundary loops".into());
    }
    for side in boundary {
        let [a, b] = side
            .vertices(mesh.indices())
            .map(|i| mesh.positions()[i as usize]);
        let [c, d] = side
            .vertices(&out.indices)
            .map(|i| out.positions[i as usize]);
        if unit(sub(d, c)).is_none_or(|dir| dot(dir, sub(b, a)) <= 0.) {
            return Err(format!(
                "inset distance collapses or reverses boundary edge {:?}",
                side.key(mesh.indices())
            ));
        }
    }
    Ok(())
}

fn transfer_creases(mesh: &Mesh, selected: &[bool], out: &mut MeshBuilder) {
    if mesh.creases().is_empty() {
        return;
    }
    let weights: BTreeMap<_, _> = mesh
        .creases()
        .iter()
        .map(|c| (edge(c.edge[0], c.edge[1]), c.sharpness))
        .collect();
    let moved = moved_creases(sides(mesh, selected), mesh.indices(), &out.indices, weights);
    out.creases = surviving_creases(out, mesh.creases().iter().copied().chain(moved));
}

fn moved_creases(
    sides: impl Iterator<Item = Side>,
    old: &[u32],
    new: &[u32],
    weights: BTreeMap<[u32; 2], f64>,
) -> impl Iterator<Item = Crease> {
    sides.filter_map(move |side| {
        let original = side.key(old);
        let &sharpness = weights.get(&original)?;
        let edge = side.key(new);
        (edge != original).then_some(Crease { edge, sharpness })
    })
}

#[test]
fn moved_creases_read_sides_on_demand() {
    let read = std::cell::Cell::new(0);
    let side = Side {
        face: 0,
        start: 0,
        end: 1,
    };
    let sides = std::iter::repeat_n(side, 2).inspect(|_| read.set(read.get() + 1));
    let weights = BTreeMap::from([([0, 1], 0.5)]);
    let mut moved = moved_creases(sides, &[0, 1], &[2, 3], weights);
    assert_eq!(moved.next().unwrap().edge, [2, 3]);
    assert_eq!(read.get(), 1);
}

fn offset(
    mesh: &Mesh,
    group: &str,
    band: String,
    distance: f64,
    mode: Offset,
) -> Result<Mesh, String> {
    let selected = mesh.selection(group)?;
    if mesh.face_groups().contains_key(&band) {
        return Err(format!(
            "face group '{band}' already exists, choose a fresh group for the new faces"
        ));
    }
    let individual = matches!(mode, Offset::Extrude { individual: true });
    let (mut out, boundary) = split(mesh, &selected, individual)?;
    match mode {
        Offset::Extrude { .. } => displace_along_normals(mesh, &selected, distance, &mut out)?,
        Offset::Inset => displace_boundary_inward(mesh, &boundary, distance, &mut out)?,
    }
    for (i, &yes) in selected.iter().enumerate() {
        if yes {
            let face = &out.indices[mesh.corner_range(i)];
            check_edges(face, &out.positions, None)?;
            let n = area_vector(face, |v| out.positions[v as usize]).0;
            if dot(n, mesh.normal(i)?) <= 0. {
                return Err(format!("distance collapses or reverses face {i}"));
            }
        }
    }
    let start = out.face_count();
    for side in boundary {
        let [a, b] = side.vertices(mesh.indices());
        let [c, d] = side.vertices(&out.indices);
        let wall = [a, b, d, c];
        check_edges(&wall, &out.positions, None)?;
        if area_vector(&wall, |v| out.positions[v as usize]).0 == [0.; 3] {
            return Err(format!(
                "distance collapses the new face along edge [{a}, {b}]"
            ));
        }
        out.face(&wall);
    }
    out.region(&band, start);
    transfer_creases(mesh, &selected, &mut out);
    out.finish()
}
