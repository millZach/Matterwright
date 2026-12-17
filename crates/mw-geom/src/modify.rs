use crate::{
    Crease, EdgeTopology, EdgeUse, Mesh, MeshBuilder, Point,
    builder::check_size,
    math::{area_vector, closer, dot, rotate, sin_cos, sub, unit},
    primitives::{count, positive},
    topology::{edge, unite},
};
use mw_core::Params;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

fn check_join_size(inputs: &[Arc<Mesh>]) -> Result<(), String> {
    let (mut vertices, mut indices) = (0usize, 0usize);
    for mesh in inputs {
        vertices = vertices.saturating_add(mesh.vertex_count());
        indices = indices.saturating_add(mesh.indices().len());
    }
    check_size(vertices, indices)
}

#[test]
fn join_counts_repeated_references_before_copying() {
    let mesh = Mesh::from_faces(vec![[0.; 3]; 3], &[vec![0; 1 << 16]]).unwrap();
    let shared = Arc::new(mesh);
    let inputs = vec![shared; 1 << 16];
    assert!(check_join_size(&inputs[..inputs.len() - 1]).is_ok());
    assert!(check_join_size(&inputs).unwrap_err().contains("capacity"));
}

pub(crate) fn join(_: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    check_join_size(inputs)?;
    let mut out = MeshBuilder::default();
    for mesh in inputs {
        out.append(mesh)?;
    }
    out.finish()
}

pub(crate) fn flip(_: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let mut out = MeshBuilder::default();
    out.append_with(&inputs[0], |p| p, true)?;
    out.finish()
}

// Reflection and rotation are linear. Leave headroom for the intermediate
// dot products and doubled projections, then restore the original scale.
fn transform(p: Point, apply: impl Fn(Point) -> Point) -> Point {
    if p.iter().any(|x| x.abs() > f64::MAX / 16.) {
        let scaled = p.map(|x| x / 16.);
        let result = apply(scaled).map(|x| x * 16.);
        // Another component may be subnormal. Retain any bits lost on division.
        let remainder = sub(p, scaled.map(|x| x * 16.));
        if remainder == [0.; 3] {
            return result;
        }
        let correction = apply(remainder);
        std::array::from_fn(|i| result[i] + correction[i])
    } else {
        apply(p)
    }
}

pub(crate) fn repeat(mut params: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let n = count(&mut params, "count", 1)?;
    let offset = params.take_vec3("offset")?;
    let angle = params.take_float("angle")? % 360.;
    let axis = unit(params.take_vec3("axis")?).ok_or("axis must have nonzero length")?;
    let mesh = &inputs[0];
    check_size(n * mesh.vertex_count(), n * mesh.indices().len())?;
    let mut out = MeshBuilder::default();
    out.positions.reserve(n * mesh.vertex_count());
    out.indices.reserve(n * mesh.indices().len());
    out.append(mesh)?;
    for i in 1..n {
        let step = i as f64;
        let rotation = sin_cos(angle * step);
        out.append_with(
            mesh,
            |p| {
                let p = transform(p, |v| rotate(v, axis, rotation));
                std::array::from_fn(|j| {
                    // Preserve ordinary two-step rounding unless the product risks overflow.
                    if offset[j].abs() >= f64::MAX / step {
                        step.mul_add(offset[j], p[j])
                    } else {
                        p[j] + step * offset[j]
                    }
                })
            },
            false,
        )?;
    }
    out.finish()
}

pub(crate) fn triangulate(_: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let mesh = &inputs[0];
    let count = mesh.indices().len() - 2 * mesh.face_count();
    check_size(mesh.vertex_count(), count * 3)?;
    let mut out = MeshBuilder::default();
    out.positions.extend_from_slice(mesh.positions());
    out.creases.extend_from_slice(mesh.creases());
    out.indices.reserve(count * 3);
    let mut starts = Vec::with_capacity(mesh.face_count() + 1);
    for (i, face) in mesh.faces().enumerate() {
        starts.push(out.face_count());
        mesh.triangulate_face(face, |tri| out.face(&tri))
            .map_err(|e| format!("face {i}: {e}"))?;
    }
    starts.push(out.face_count());
    out.remap_groups(mesh, &starts);
    out.finish()
}

fn mirror_seam(mesh: &Mesh, normal: Point, topology: &EdgeTopology, shells: &[usize]) -> Vec<bool> {
    const EPS: f64 = 4. * f64::EPSILON;
    // Use the shell span instead of individual edge lengths so finer meshes
    // keep their seams. An edge parallel to the plane supplies no evidence.
    let count = shells.iter().max().map_or(0, |id| id + 1);
    let mut ranges = vec![([f64::INFINITY; 3], [f64::NEG_INFINITY; 3], f64::INFINITY); count];
    for ([a, b], uses) in topology.edges() {
        let (lo, hi, step) = &mut ranges[shells[uses[0].face as usize]];
        let [p, q] = [a, b].map(|i| mesh.positions()[i as usize]);
        let gap = (dot(normal, p) - dot(normal, q)).abs();
        if gap == 0. {
            continue;
        }
        let mut error = 0_f64;
        for k in 0..3 {
            if p[k] != q[k] {
                let (x, y) = (EPS * p[k], EPS * q[k]);
                lo[k] = lo[k].min(x).min(y);
                hi[k] = hi[k].max(x).max(y);
                error = error.max((x - y).abs());
            }
        }
        if gap > error {
            *step = step.min(gap);
        }
    }
    // Oblique dot products can cancel, including at unused vertices.
    let mut seam: Vec<_> = mesh
        .positions()
        .iter()
        .map(|&p| dot(normal, p).abs() <= dot(normal.map(f64::abs), p.map(|x| EPS * x.abs())))
        .collect();
    for (&id, face) in shells.iter().zip(mesh.faces()) {
        let (lo, hi, step) = ranges[id];
        // Keep the allowance smaller than any resolved step along the normal.
        let span = sub(hi, lo).into_iter().fold(0., f64::max);
        let tolerance = span.min(step * 0.25);
        for &i in face {
            let i = i as usize;
            seam[i] |= dot(normal, mesh.positions()[i]).abs() <= tolerance;
        }
    }
    seam
}

fn mirror_corners(len: usize, on_plane: bool, cap: bool) -> usize {
    len * (usize::from(!cap) + usize::from(!on_plane))
}

#[test]
fn mirror_counts_a_plane_sheet_once() {
    let corners = 1 << 31;
    assert!(check_size(536_920_065, mirror_corners(corners, true, false)).is_ok());
    assert!(check_size(536_920_065, mirror_corners(corners, false, false)).is_err());
    assert_eq!(mirror_corners(4, true, true), 0);
}

pub(crate) fn mirror(mut params: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let normal = unit(params.take_vec3("normal")?).ok_or("normal must have nonzero length")?;
    let mesh = &inputs[0];
    let reflect = |p| {
        transform(p, |p| {
            let d = dot(normal, p);
            std::array::from_fn(|i| p[i] - 2. * (normal[i] * d))
        })
    };
    let mut out = MeshBuilder::default();
    if !params.take_boolean("keep_original")? {
        out.append_with(mesh, reflect, true)?;
        return out.finish();
    }
    if mesh.creases().is_empty() && mesh.positions().iter().all(|&p| dot(normal, p) == 0.) {
        return mesh.transform(|p| p);
    }
    let topology = mesh.edge_topology();
    let shells = topology.connected_shells();
    let seam = mirror_seam(mesh, normal, &topology, &shells);
    let on_plane = |face: &[u32]| face.iter().all(|&i| seam[i as usize]);
    // Only remove the plane caps of closed solids. An authored planar face
    // of an open shell survives once, even when its neighbors leave the plane.
    let mut cap = vec![false; mesh.face_count()];
    if mesh.faces().any(on_plane) {
        let mut solid = vec![false; mesh.face_count()];
        for (&id, face) in shells.iter().zip(mesh.faces()) {
            solid[id] |= !on_plane(face);
        }
        for (_, uses) in topology.edges() {
            if !EdgeUse::paired(uses) {
                solid[shells[uses[0].face as usize]] = false;
            }
        }
        for (i, face) in mesh.faces().enumerate() {
            cap[i] = solid[shells[i]] && on_plane(face);
        }
    }
    drop((topology, shells));
    if check_size(2 * mesh.vertex_count(), 2 * mesh.indices().len()).is_err() {
        let extra = seam.iter().filter(|&&s| !s).count();
        let corners = mesh
            .faces()
            .zip(&cap)
            .map(|(f, &c)| mirror_corners(f.len(), on_plane(f), c))
            .sum();
        check_size(mesh.vertex_count() + extra, corners)?;
    }
    out.positions.extend_from_slice(mesh.positions());
    let mut mirrored = Vec::with_capacity(mesh.vertex_count());
    for (i, &p) in mesh.positions().iter().enumerate() {
        if seam[i] {
            mirrored.push(i as u32);
        } else {
            mirrored.push(out.positions.len() as u32);
            out.positions.push(reflect(p));
        }
    }
    let mut starts = Vec::with_capacity(mesh.face_count() + 1);
    for reverse in [false, true] {
        starts.clear();
        for (i, face) in mesh.faces().enumerate() {
            starts.push(out.face_count());
            if cap[i] {
                continue;
            }
            if !reverse {
                out.face(face);
            } else if !on_plane(face) {
                out.indices
                    .extend(face.iter().rev().map(|&v| mirrored[v as usize]));
                out.offsets.push(out.indices.len() as u32);
            }
        }
        starts.push(out.face_count());
        out.remap_groups(mesh, &starts);
    }
    keep_creases(
        &mut out,
        mesh.creases().iter().flat_map(|&c| {
            [
                c,
                Crease {
                    edge: c.edge.map(|v| mirrored[v as usize]),
                    ..c
                },
            ]
        }),
    );
    out.finish()
}

// Keep only surviving edges. When several creases collapse onto the same edge,
// use the strongest sharpness, in first surviving face-edge order.
fn keep_creases(out: &mut MeshBuilder, creases: impl Iterator<Item = Crease>) {
    let mut pending = BTreeMap::new();
    for Crease {
        edge: [a, b],
        sharpness,
    } in creases
    {
        if a != b {
            let value = pending.entry(edge(a, b)).or_insert(sharpness);
            *value = value.max(sharpness);
        }
    }
    if pending.is_empty() {
        return;
    }
    for w in out.offsets.windows(2) {
        let face = &out.indices[w[0] as usize..w[1] as usize];
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            let edge = edge(a, b);
            if let Some(sharpness) = pending.remove(&edge) {
                out.creases.push(Crease { edge, sharpness });
                if pending.is_empty() {
                    return;
                }
            }
        }
    }
}

pub(crate) fn weld(mut params: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let distance = positive(&mut params, "distance")?;
    let mesh = &inputs[0];
    let mut parent: Vec<_> = (0..mesh.vertex_count()).collect();
    // A cell stores just its head index. One contiguous link array avoids
    // a separate allocation for every isolated point on a fine grid.
    let mut cells: HashMap<[i64; 3], u32> = HashMap::new();
    let mut next = vec![u32::MAX; mesh.vertex_count()];
    for (i, &p) in mesh.positions().iter().enumerate() {
        let cell = p.map(|x| (x / distance).floor() as i64);
        // Search neighboring cells too. Only the distance decides a match.
        let mut duplicate = false;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let delta = [dx, dy, dz];
                    let key = std::array::from_fn(|k| cell[k].saturating_add(delta[k]));
                    let mut cursor = cells.get(&key).copied().unwrap_or(u32::MAX);
                    while cursor != u32::MAX {
                        let j = cursor as usize;
                        let q = mesh.positions()[j];
                        if closer(p, q, distance) {
                            unite(&mut parent, i, j);
                            duplicate |= p == q;
                        }
                        cursor = next[j];
                    }
                }
            }
        }
        if !duplicate {
            next[i] = cells.insert(cell, i as u32).unwrap_or(u32::MAX);
        }
    }
    drop((cells, next));
    let mut out = MeshBuilder::default();
    for i in 0..parent.len() {
        if parent[i] == i {
            parent[i] = out.positions.len();
            out.positions.push(mesh.positions()[i]);
        } else {
            parent[i] = parent[parent[i]];
        }
    }
    let remap = |v: u32| parent[v as usize] as u32;
    let mut starts = Vec::with_capacity(mesh.face_count() + 1);
    let mut corners = Vec::new();
    for face in mesh.faces() {
        starts.push(out.face_count());
        corners.clear();
        corners.extend(face.iter().copied().map(remap));
        corners.dedup();
        if corners.first() == corners.last() {
            corners.pop();
        }
        if corners.len() >= 3
            && !corners
                .iter()
                .enumerate()
                .any(|(i, v)| corners[..i].contains(v))
            // A spatial polygon can have cancelling triangle normals without collapsing.
            && corners[1..].windows(2).any(|pair| {
                area_vector(&[corners[0], pair[0], pair[1]], |i| out.positions[i as usize]).0 != [0.; 3]
            })
        {
            out.face(&corners);
        }
    }
    starts.push(out.face_count());
    out.remap_groups(mesh, &starts);
    keep_creases(
        &mut out,
        mesh.creases().iter().map(|c| Crease {
            edge: c.edge.map(remap),
            ..*c
        }),
    );
    out.finish()
}
