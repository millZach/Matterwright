use crate::Result;
use mw_geom::{Mesh, Point};
use std::collections::BTreeSet;

pub(crate) fn unit([x, y, z]: Point) -> Result<Point> {
    let length = x.hypot(y).hypot(z);
    if !length.is_finite() || length == 0. {
        return Err("undefined normal".into());
    }
    Ok([x / length, y / length, z / length])
}

// Union polygon corners across smooth, consistently oriented manifold edges.
// A shared vertex alone must never connect two distinct surface fans.
pub(crate) fn smooth(mesh: &Mesh, degrees: f64) -> Result<Vec<Point>> {
    if !(0.0..=180.).contains(&degrees) {
        return Err("smoothing angle must be in [0, 180] degrees".into());
    }
    let threshold = degrees.to_radians().cos();
    let sharp: BTreeSet<_> = mesh
        .creases()
        .iter()
        .filter(|c| c.sharpness > 0.)
        .map(|c| {
            let [a, b] = c.edge;
            [a.min(b), a.max(b)]
        })
        .collect();
    let normals = mesh.face_normals();
    let mut parent: Vec<_> = (0..mesh.indices().len() as u32).collect();
    let corner = |face: u32, vertex: u32| {
        let offsets = &mesh.face_offsets()[face as usize..];
        let face_indices = &mesh.indices()[offsets[0] as usize..offsets[1] as usize];
        offsets[0] + face_indices.iter().position(|&v| v == vertex).unwrap() as u32
    };
    let topology = mesh.edge_topology();
    for (edge, uses) in topology.edges() {
        let [a, b] = uses else { continue };
        if a.from != b.to || a.to != b.from || a.face == b.face || sharp.contains(&edge) {
            continue;
        }
        let dot = normals[a.face as usize]
            .iter()
            .zip(normals[b.face as usize])
            .map(|(x, y)| x * y)
            .sum::<f64>();
        if dot + 4. * f64::EPSILON < threshold {
            continue;
        }
        for v in edge {
            let i = root(&mut parent, corner(a.face, v));
            let j = root(&mut parent, corner(b.face, v));
            parent[i.max(j) as usize] = i.min(j);
        }
    }
    drop(topology);
    let mut sums = vec![[0.; 3]; parent.len()];
    for (face, offsets) in mesh.face_offsets().windows(2).enumerate() {
        for i in offsets[0]..offsets[1] {
            let r = root(&mut parent, i);
            parent[i as usize] = r;
            for (x, y) in sums[r as usize].iter_mut().zip(normals[face]) {
                *x += y;
            }
        }
    }
    for (i, r) in parent.into_iter().enumerate() {
        // A fan's representative is always its lowest corner.
        sums[i] = if r as usize == i {
            unit(sums[i])?
        } else {
            sums[r as usize]
        };
    }
    Ok(sums)
}

fn root(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}
