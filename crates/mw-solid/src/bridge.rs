//! The native boundary. Only mesh buffers and group names survive evaluation.
use crate::validate;
use manifold3d::{Manifold, MeshGL64, MeshGL64Options};
use mw_geom::{FaceGroups, Mesh};
use std::sync::Arc;

pub(super) fn solid(mesh: &Mesh, position: usize) -> Result<Manifold, String> {
    let id = i32::try_from(position).map_err(|_| format!("too many inputs at input {position}"))?;
    import(mesh, id as u32).map_err(|e| format!("input {position}: {e}"))
}

fn import(mesh: &Mesh, id: u32) -> Result<Manifold, String> {
    let count = mesh.indices().len() - 2 * mesh.face_count();
    if mesh.vertex_count() > i32::MAX as usize || count > i32::MAX as usize / 3 {
        return Err("triangulation exceeds Manifold's signed index capacity".into());
    }
    let shells = validate::closed(mesh)?;
    let triangles = mesh.triangulate()?;
    let probes = validate::surface(mesh, &triangles, shells)?;
    let mut indices = Vec::with_capacity(3 * count);
    let mut faces = Vec::with_capacity(count);
    for tri in triangles {
        indices.extend(tri.indices.map(u64::from));
        faces.push(u64::from(tri.face));
    }
    // Each tracked input gets its one-based position, local to this evaluation.
    let data = MeshGL64::new_with_options(
        mesh.positions().as_flattened(),
        3,
        &indices,
        MeshGL64Options::new().runs(&[0], &[id]).face_id(&faces),
    )
    .map_err(|e| e.to_string())?;
    drop((indices, faces));
    let solid = Manifold::from_meshgl64(&data).map_err(|e| e.to_string())?;
    drop(data);
    if solid.num_tri() != count || solid.num_vert() != mesh.vertex_count() {
        return Err("pinched vertex or degenerate faces would change topology on import".into());
    }
    for (i, probe) in probes.iter().enumerate() {
        probe
            .check(&solid)
            .map_err(|e| format!("shell {}: {e}", i + 1))?;
    }
    Ok(solid)
}

pub(super) fn output(
    solid: Manifold,
    sources: &[Arc<Mesh>],
    cut: Option<String>,
) -> Result<Mesh, String> {
    solid.status().map_err(|e| e.to_string())?;
    let volume = solid.volume();
    if solid.is_empty() || volume <= 0. || !volume.is_finite() {
        return Err(if sources.is_empty() {
            "empty or invalid hull: expected at least four noncoplanar points"
        } else {
            "empty or invalid result: no finite positive volume remains"
        }
        .into());
    }
    let data = solid.to_meshgl64();
    drop(solid);
    let groups = if sources.is_empty() {
        FaceGroups::new()
    } else {
        remap_groups(&data, sources, cut)?
    };
    let positions = data.vert_properties().as_chunks::<3>().0.to_vec();
    let indices = data
        .tri_verts()
        .into_iter()
        .map(|i| u32::try_from(i).map_err(|_| "result vertex index exceeds u32"))
        .collect::<Result<Vec<_>, _>>()?;
    drop(data);
    let end = u32::try_from(indices.len()).map_err(|_| "too many triangle indices")?;
    let offsets = (0..=end).step_by(3).collect();
    let mesh = Mesh::new(positions, indices, offsets, groups, vec![])?;
    if !mesh.edge_topology().is_closed() {
        return Err("result is not a closed oriented surface".into());
    }
    Ok(mesh)
}

fn remap_groups(
    data: &MeshGL64,
    sources: &[Arc<Mesh>],
    cut: Option<String>,
) -> Result<FaceGroups, String> {
    let mut groups = FaceGroups::new();
    for source in sources {
        for name in source.face_groups().keys() {
            groups.entry(name.clone()).or_default();
        }
    }
    if let Some(name) = &cut {
        groups.entry(name.clone()).or_default();
    }
    let ids = data.run_original_id();
    let runs = data.run_index();
    let faces = data.face_id();
    if runs.len() != ids.len() + 1 || faces.len() != data.num_tri() {
        return Err("missing source face information on result".into());
    }
    for (id, span) in ids.into_iter().zip(runs.windows(2)) {
        let start = (span[0] / 3) as usize;
        let end = (span[1] / 3) as usize;
        if start == end {
            continue;
        }
        // Trim's half-space is untracked (0). Manifold 4 can omit its
        // relation on intersection, exporting the missing ID (-1) as u32.
        if matches!(id, 0 | u32::MAX) {
            let name = cut.as_ref().ok_or("unexpected generated faces")?;
            groups
                .get_mut(name)
                .unwrap()
                .extend(start as u32..end as u32);
            continue;
        }
        let src = sources
            .get(id as usize - 1)
            .ok_or("unknown result face source")?;
        // One flat chain per source face, including faces in multiple groups.
        let mut first = vec![u32::MAX; src.face_count()];
        let mut next = vec![u32::MAX; end - start];
        for i in (start..end).rev() {
            let head = first
                .get_mut(faces[i] as usize)
                .ok_or("invalid source polygon ID")?;
            next[i - start] = std::mem::replace(head, i as u32);
        }
        for (name, members) in src.face_groups() {
            let dest = groups.get_mut(name).unwrap();
            for &face in members {
                let mut id = first[face as usize];
                while id != u32::MAX {
                    dest.push(id);
                    id = next[id as usize - start];
                }
            }
        }
    }
    for members in groups.values_mut() {
        members.sort_unstable();
        members.dedup();
    }
    Ok(groups)
}
