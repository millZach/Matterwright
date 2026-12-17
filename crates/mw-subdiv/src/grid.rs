//! Split each polygon into one square per corner, then sample a regular grid
//! on each square. Only the cage needs an edge lookup, even for millions of quads.
use crate::native::Tags;
use mw_geom::{Crease, FaceGroups, Mesh, Point};
use std::collections::BTreeMap;

pub struct Grid {
    pub samples: Vec<Point>,
    pub indices: Vec<u32>,
    pub creases: Vec<Crease>,
    pub tags: Tags,
    pub groups: FaceGroups,
}

const MAX_BYTES: u64 = 128 * 1024 * 1024;

// Before building even the cage adjacency, bound the output using at most
// one distinct edge per face corner. A corner contributes m*m quads.
fn preflight(mesh: &Mesh, m: u64) -> Result<u64, String> {
    let corners = mesh.indices().len() as u64;
    let faces = corners * m * m;
    let vertices =
        mesh.vertex_count() as u64 + mesh.face_count() as u64 + corners * (2 * m - 1 + m * (m - 1));
    if faces * 4 > u32::MAX as u64 || vertices > u32::MAX as u64 {
        return Err("subdivision would exceed 32-bit mesh indices".into());
    }
    let mut bytes = size_of::<Mesh>() as u64 + 24 * vertices + 20 * faces + 4;
    for (name, group) in mesh.face_groups() {
        bytes += name.len() as u64 + size_of::<(String, Vec<u32>)>() as u64;
        for &f in group {
            bytes += 4 * children(mesh, f, m as u32).len() as u64;
            if bytes > MAX_BYTES {
                return Err("subdivision with face groups exceeds 128 MiB output budget".into());
            }
        }
    }
    if bytes > MAX_BYTES {
        return Err("subdivision exceeds 128 MiB output budget".into());
    }
    // Bound the native tables separately. At quality 3 each corner can
    // contribute up to 16 patches, even when sampling at a lower resolution.
    if corners > 131_072 {
        return Err("subdivision exceeds 131072 cage corners".into());
    }
    if corners == 0 {
        return Err("subdivision needs at least one face".into());
    }
    if mesh.vertex_count() as u64 > corners {
        return Err("isolated vertices have no surface to subdivide".into());
    }
    Ok(bytes)
}

fn children(mesh: &Mesh, f: u32, m: u32) -> std::ops::Range<u32> {
    let offsets = &mesh.face_offsets()[f as usize..];
    offsets[0] * m * m..offsets[1] * m * m
}

fn key(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

struct Edge {
    start: u32,
    from: u32,
    paired: bool,
    sharpness: f64,
}

type Edges = BTreeMap<[u32; 2], Edge>;

fn cage_edges(mesh: &Mesh, m: u32) -> Result<Edges, String> {
    let mut edges = Edges::new();
    let mut next = mesh.vertex_count() as u32;
    let mut visits = vec![(0, 0); mesh.vertex_count()];
    for (f, face) in mesh.faces().enumerate() {
        if face.len() > 256 {
            return Err(format!("face {f} exceeds 256 corners"));
        }
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            let (last, count) = &mut visits[a as usize];
            if *last == f + 1 {
                return Err(format!("face {f} repeats vertex {a}"));
            }
            *last = f + 1;
            *count += 1;
            if *count > 256 {
                return Err(format!("vertex {a} exceeds 256 incident faces"));
            }
            let edge = key(a, b);
            if let Some(e) = edges.get_mut(&edge) {
                if e.paired || e.from == a {
                    return Err(format!(
                        "non-manifold or inconsistently wound edge {edge:?}"
                    ));
                }
                e.paired = true;
            } else {
                edges.insert(
                    edge,
                    Edge {
                        start: next,
                        from: a,
                        paired: false,
                        sharpness: 0.,
                    },
                );
                next += 2 * m - 1;
            }
        }
    }
    if let Some(i) = visits.iter().position(|&(_, n)| n == 0) {
        return Err(format!("isolated vertex {i} has no surface to subdivide"));
    }
    for &Crease {
        edge: [a, b],
        sharpness,
    } in mesh.creases()
    {
        if sharpness > 1. {
            return Err(format!("crease [{a}, {b}] sharpness must be in 0..=1"));
        }
        edges.get_mut(&key(a, b)).unwrap().sharpness = sharpness;
    }
    Ok(edges)
}

fn split_creases(
    edges: &Edges,
    vertices: usize,
    m: u32,
    bytes: u64,
) -> Result<(Vec<Crease>, Tags), String> {
    let count = edges.values().filter(|e| e.sharpness > 0.).count();
    let children = count * 2 * m as usize;
    if bytes + (children * size_of::<Crease>()) as u64 > MAX_BYTES {
        return Err("subdivision with creases exceeds 128 MiB output budget".into());
    }
    if count == 0 {
        return Ok((Vec::new(), Tags::default()));
    }
    let mut tags = Tags::default();
    tags.pairs.reserve_exact(count);
    tags.weights.reserve_exact(count);
    let mut creases = Vec::with_capacity(children);
    let mut junctions = vec![(0, f32::INFINITY); vertices];
    for (&[a, b], e) in edges {
        // Match Blender's float rounding at integer sharpness transitions.
        let w = e.sharpness as f32;
        let weight = (w * w) * 10.;
        for v in [a, b] {
            let (degree, weakest) = &mut junctions[v as usize];
            *degree += 1;
            *weakest = weakest.min(weight);
        }
        if e.sharpness > 0. {
            tags.pairs.push([a as i32, b as i32]);
            tags.weights.push(weight);
            let mut prev = a;
            for id in (e.start..e.start + 2 * m - 1).chain([b]) {
                creases.push(Crease {
                    edge: [prev, id],
                    sharpness: e.sharpness,
                });
                prev = id;
            }
        }
    }
    // Blender treats the weaker of two incident creases as a corner tag.
    // Count all distinct edges, including smooth ones, regardless of boundary mode.
    for (v, (degree, weakest)) in junctions.into_iter().enumerate() {
        if degree == 2 && weakest > 0. {
            tags.corner_ids.push(v as i32);
            tags.corner_weights.push(weakest);
        }
    }
    Ok((creases, tags))
}

// OpenSubdiv gives each quad one parameter domain. Rotate its four
// corner squares into that domain. Other polygons get one per corner.
fn sample(patch: u32, quad: bool, corner: usize, x: u32, y: u32, m: u32) -> Point {
    let mut u = x as f64 / m as f64;
    let mut v = y as f64 / m as f64;
    if quad {
        u *= 0.5;
        v *= 0.5;
        for _ in 0..corner {
            (u, v) = (1. - v, u);
        }
    }
    [patch as f64, u, v]
}

pub fn build(mesh: &Mesh, levels: u32) -> Result<Grid, String> {
    let m = 1 << (levels - 1);
    let bytes = preflight(mesh, m as u64)?;
    let edges = cage_edges(mesh, m)?;
    let (creases, tags) = split_creases(&edges, mesh.vertex_count(), m, bytes)?;
    // Number the vertices in four blocks: original vertices, edge samples,
    // polygon centers, then the interiors of the corner squares.
    let centers = mesh.vertex_count() as u32 + edges.len() as u32 * (2 * m - 1);
    let interiors = centers + mesh.face_count() as u32;
    let corners = mesh.indices().len() as u32;
    let mut samples = vec![[0.; 3]; (interiors + corners * m * (m - 1)) as usize];
    let mut indices = Vec::with_capacity((4 * corners * m * m) as usize);
    let mut row = vec![0; m as usize + 1];
    let mut patch = 0;
    for (f, face) in mesh.faces().enumerate() {
        let first = mesh.face_offsets()[f];
        let n = face.len();
        for (k, &a) in face.iter().enumerate() {
            let prev = (k + n - 1) % n;
            let along = |b| {
                let start = edges[&key(a, b)].start;
                move |s| start + if a < b { s - 1 } else { 2 * m - 1 - s }
            };
            let bottom = along(face[(k + 1) % n]);
            let left = along(face[prev]);
            // Each square owns its right side. Its top belongs to the
            // previous square. All squares in the polygon share one center.
            let interior =
                |c: u32, x: u32, y: u32| interiors + ((first + c) * (m - 1) + y - 1) * m + x - 1;
            for y in 0..=m {
                let mut diagonal = 0;
                for x in 0..=m {
                    let id = match (x, y) {
                        (0, 0) => a,
                        (_, 0) => bottom(x),
                        (0, _) => left(y),
                        _ if x == m && y == m => centers + f as u32,
                        _ if y == m => interior(prev as u32, m, x),
                        _ => interior(k as u32, x, y),
                    };
                    // Reuse the position buffer for Ptex (face, u, v) triples.
                    samples[id as usize] = sample(patch, n == 4, k, x, y, m);
                    let above = std::mem::replace(&mut row[x as usize], id);
                    if x > 0 && y > 0 {
                        indices.extend([diagonal, above, id, row[x as usize - 1]]);
                    }
                    diagonal = above;
                }
            }
            if n != 4 {
                patch += 1;
            }
        }
        if n == 4 {
            patch += 1;
        }
    }
    let groups = mesh
        .face_groups()
        .iter()
        .map(|(name, group)| {
            let count = group.iter().map(|&f| children(mesh, f, m).len()).sum();
            let mut ids = Vec::with_capacity(count);
            for &f in group {
                ids.extend(children(mesh, f, m));
            }
            (name.clone(), ids)
        })
        .collect();
    Ok(Grid {
        samples,
        indices,
        creases,
        tags,
        groups,
    })
}
