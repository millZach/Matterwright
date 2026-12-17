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

pub(crate) struct Smooth {
    pub corners: Vec<Point>,
    pub split: Vec<bool>,
}

// Union polygon corners across smooth, consistently oriented manifold edges.
// A shared vertex alone must never connect two distinct surface fans.
pub(crate) fn smooth(mesh: &Mesh, degrees: f64) -> Result<Smooth> {
    if !(0.0..=180.).contains(&degrees) {
        return Err("smoothing angle must be in [0, 180] degrees".into());
    }
    let half_angle = degrees.to_radians() / 2.;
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
    if let Some(face) = normals.iter().position(|n| *n == [0.; 3]) {
        return Err(format!("face {face}: undefined normal"));
    }
    let mut parent: Vec<_> = (0..mesh.indices().len() as u32).collect();
    let corner = |face: u32, vertex: u32| {
        let offsets = &mesh.face_offsets()[face as usize..];
        let face_indices = &mesh.indices()[offsets[0] as usize..offsets[1] as usize];
        offsets[0] + face_indices.iter().position(|&v| v == vertex).unwrap() as u32
    };
    let topology = mesh.edge_topology();
    let mut hard = Vec::new();
    let mut split = vec![false; mesh.vertex_count()];
    for (edge, uses) in topology.edges() {
        let [a, b] = uses else {
            if uses.len() > 2 && sharp.contains(&edge) {
                for v in edge {
                    split[v as usize] = true;
                }
            }
            continue;
        };
        if a.face == b.face {
            continue;
        }
        // For unit normals the difference and sum have lengths 2 sin(angle/2)
        // and 2 cos(angle/2). This also resolves bends very close to zero.
        let [x, y, z] = normals[a.face as usize];
        let [u, v, w] = normals[b.face as usize];
        let difference = (x - u).hypot(y - v).hypot(z - w);
        let sum = (x + u).hypot(y + v).hypot(z + w);
        if sharp.contains(&edge) || difference.atan2(sum) > half_angle {
            for v in edge {
                hard.push([corner(a.face, v), corner(b.face, v)]);
            }
            continue;
        }
        if a.from != b.to || a.to != b.from {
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
    // A smooth path around a closed fan can reach the other side of a hard
    // edge. If either endpoint loses its split at file precision, keep each
    // polygon's own normal there. Decide all splits before changing any corner.
    for [a, b] in hard {
        if sums[a as usize].map(|x| x as f32) == sums[b as usize].map(|x| x as f32) {
            split[mesh.indices()[a as usize] as usize] = true;
        }
    }
    for (face, offsets) in mesh.face_offsets().windows(2).enumerate() {
        for i in offsets[0] as usize..offsets[1] as usize {
            if split[mesh.indices()[i] as usize] {
                sums[i] = normals[face];
            }
        }
    }
    Ok(Smooth {
        corners: sums,
        split,
    })
}

fn root(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}
