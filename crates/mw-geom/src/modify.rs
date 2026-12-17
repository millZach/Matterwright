use crate::{
    Crease, EdgeUse, Mesh, MeshBuilder, Point,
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

pub(crate) fn join(_: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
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
                std::array::from_fn(|j| p[j] + step * offset[j])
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
    check_size(2 * mesh.vertex_count(), 2 * mesh.indices().len())?;
    out.positions.extend_from_slice(mesh.positions());
    let mut mirrored = Vec::with_capacity(mesh.vertex_count());
    // A previous rotation can leave a residual even at the origin. Use
    // incident edge spans so translations and distant parts cannot set it.
    const EPS: f64 = 4. * f64::EPSILON;
    let mut allowance = vec![0_f64; mesh.vertex_count()];
    for face in mesh.faces() {
        let mut a = face[face.len() - 1] as usize;
        for &index in face {
            let b = index as usize;
            let span = mesh.positions()[a]
                .into_iter()
                .zip(mesh.positions()[b])
                .map(|(x, y)| (EPS * x - EPS * y).abs())
                .fold(0., f64::max);
            allowance[a] = allowance[a].max(span);
            allowance[b] = allowance[b].max(span);
            a = b;
        }
    }
    for (i, (&p, local)) in mesh.positions().iter().zip(allowance).enumerate() {
        // Share each vertex with its own reflection only. Do not connect
        // disconnected inputs just because their positions coincide.
        // Allow for cancellation in the dot product on oblique planes.
        let projection = dot(normal.map(f64::abs), p.map(|x| EPS * x.abs()));
        if dot(normal, p).abs() <= local.max(projection) {
            mirrored.push(i as u32);
        } else {
            mirrored.push(out.positions.len() as u32);
            out.positions.push(reflect(p));
        }
    }
    let on_plane = |face: &[u32]| face.iter().all(|&i| mirrored[i as usize] == i);
    // Only remove the plane caps of closed solids. An authored planar face
    // of an open shell survives once, even when its neighbors leave the plane.
    let mut cap = vec![false; mesh.face_count()];
    if mesh.faces().any(on_plane) {
        let topology = mesh.edge_topology();
        let shells = topology.connected_shells();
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
            && area_vector(&corners, |i| out.positions[i as usize]).0 != [0.; 3]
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
