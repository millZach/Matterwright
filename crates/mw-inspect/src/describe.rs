use crate::math::*;
use mw_geom::{Bounds, Measurements, Mesh, Triangle};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct Group {
    pub face_count: usize,
    pub bounds: Option<Bounds>,
}
#[derive(Debug, Serialize)]
pub struct Boundary {
    pub vertices: Vec<u32>,
    pub length: f64,
}
#[derive(Debug, Serialize)]
pub struct EdgeFinding {
    pub edge: [u32; 2],
    pub faces: Vec<u32>,
}
#[derive(Debug, Serialize)]
#[serde(tag = "status")]
pub enum IntersectionTest {
    #[serde(rename = "not checked")]
    NotChecked { reason: String },
    #[serde(rename = "checked")]
    Checked { first_pair: Option<[u32; 2]> },
}
#[derive(Debug, Serialize)]
pub struct Description {
    #[serde(flatten)]
    pub measurements: Measurements,
    pub edge_count: usize,
    pub closed: bool,
    pub shell_count: usize,
    pub boundary_loops: Option<Vec<Boundary>>,
    pub boundary_error: Option<String>,
    pub non_manifold_edges: Vec<EdgeFinding>,
    pub winding_conflicts: Vec<EdgeFinding>,
    pub zero_area_faces: Vec<u32>,
    pub unused_vertices: Vec<u32>,
    pub coincident_vertices: Vec<Vec<u32>>,
    pub groups: BTreeMap<String, Group>,
    pub self_intersection: IntersectionTest,
}

/// A skipped, ambiguous or over-budget test must never look like a clean test.
pub fn describe(mesh: &Mesh, pair_budget: Option<usize>) -> Result<Description, String> {
    let measurements = mesh.measure();
    finite(measurements.surface_area)?;
    if let Some(v) = measurements.volume {
        finite(v)?;
    }
    let topology = mesh.edge_topology();
    let closed = topology.is_closed();
    let shell_count = topology
        .connected_shells()
        .into_iter()
        .max()
        .map_or(0, |i| i + 1);
    let mut edge_count = 0;
    let mut non_manifold_edges = Vec::new();
    let mut winding_conflicts = Vec::new();
    let mut used = vec![false; mesh.vertex_count()];
    for (edge, uses) in topology.edges() {
        edge_count += 1;
        for i in edge {
            used[i as usize] = true;
        }
        let finding = || EdgeFinding {
            edge,
            faces: uses.iter().map(|u| u.face).collect(),
        };
        if uses.len() > 2 {
            let mut uses_by_face = finding();
            uses_by_face.faces.dedup();
            if uses_by_face.faces.len() > 2 {
                non_manifold_edges.push(uses_by_face);
            }
        }
        // Edge uses are sorted by face. Check both directions independently,
        // including on non-manifold edges, without counting a face twice.
        let mut repeated = [false; 2];
        let mut first = [None; 2];
        for u in uses {
            let k = usize::from(u.from == edge[0]);
            repeated[k] |= *first[k].get_or_insert(u.face) != u.face;
        }
        if repeated.contains(&true) {
            let mut faces: Vec<_> = uses
                .iter()
                .filter(|u| repeated[usize::from(u.from == edge[0])])
                .map(|u| u.face)
                .collect();
            faces.dedup();
            winding_conflicts.push(EdgeFinding { edge, faces });
        }
    }
    let p = |i: u32| mesh.positions()[i as usize];
    let (boundary_loops, boundary_error) = match topology.boundary_loops() {
        Ok(loops) => {
            let mut paths = Vec::new();
            for vertices in loops {
                let length = finite(
                    vertices
                        .iter()
                        .zip(vertices.iter().cycle().skip(1))
                        .map(|(&a, &b)| length(sub(p(a), p(b))))
                        .sum(),
                )?;
                paths.push(Boundary { vertices, length });
            }
            (Some(paths), None)
        }
        Err(e) => (None, Some(e)),
    };
    drop(topology);
    let unused_vertices = used
        .iter()
        .enumerate()
        .filter_map(|(i, &used)| (!used).then_some(i as u32))
        .collect();
    let zero_area_faces = mesh
        .face_normals()
        .into_iter()
        .enumerate()
        .filter_map(|(i, n)| (n == [0.; 3]).then_some(i as u32))
        .collect();
    let coincident_vertices = {
        let mut ids: Vec<_> = (0..mesh.vertex_count() as u32).collect();
        ids.sort_unstable_by(|&a, &b| p(a).partial_cmp(&p(b)).unwrap().then(a.cmp(&b)));
        ids.chunk_by(|&a, &b| p(a) == p(b))
            .filter(|g| g.len() > 1)
            .map(<[u32]>::to_vec)
            .collect()
    };
    let groups = mesh
        .face_groups()
        .iter()
        .map(|(name, faces)| {
            let bounds = bounds(
                faces
                    .iter()
                    .flat_map(|&id| polygon(mesh, id))
                    .map(|&i| p(i)),
            );
            (
                name.clone(),
                Group {
                    face_count: crate::measure::distinct_faces(faces),
                    bounds,
                },
            )
        })
        .collect();
    Ok(Description {
        measurements,
        edge_count,
        closed,
        shell_count,
        boundary_loops,
        boundary_error,
        non_manifold_edges,
        winding_conflicts,
        zero_area_faces,
        unused_vertices,
        coincident_vertices,
        groups,
        self_intersection: intersection_test(mesh, pair_budget),
    })
}

pub(crate) fn intersection_test(mesh: &Mesh, budget: Option<usize>) -> IntersectionTest {
    use IntersectionTest::*;
    let Some(budget) = budget else {
        return NotChecked {
            reason: "not requested".into(),
        };
    };
    let n = mesh.indices().len() - 2 * mesh.face_count();
    // Preflight before allocating triangles. Also bound worst-case ear searches
    // on large polygons, which can exceed the pair work on their own.
    let ear_work = mesh
        .faces()
        .filter(|f| f.len() > 4)
        .map(|f| (f.len() as u128 - 2).pow(3))
        .sum::<u128>();
    if n as u128 * n.saturating_sub(1) as u128 / 2 > budget as u128 || ear_work > budget as u128 {
        return NotChecked {
            reason: "triangle test budget exceeded".into(),
        };
    }
    let triangles = match mesh.triangulate() {
        Ok(t) => t,
        Err(reason) => return NotChecked { reason },
    };
    let points = |t: &Triangle| t.indices.map(|i| mesh.positions()[i as usize]);
    for a in &triangles {
        let tri = points(a);
        if tri
            .into_iter()
            .flatten()
            .any(|x| x.abs() > COORDINATE_LIMIT)
            || !squared(normal(tri)).is_normal()
        {
            return NotChecked {
                reason: format!("degenerate or out-of-range face {}", a.face),
            };
        }
    }
    for (i, a) in triangles.iter().enumerate() {
        let t = points(a);
        for b in &triangles[..i] {
            if improper_intersection(t, points(b), a.indices, b.indices) {
                return Checked {
                    first_pair: Some([b.face, a.face]),
                };
            }
        }
    }
    Checked { first_pair: None }
}

// Exclude only authored joints. With one common vertex an intersection
// extending away from it must reach an opposite edge on one triangle.
fn improper_intersection(a: Tri, b: Tri, ia: [u32; 3], ib: [u32; 3]) -> bool {
    let shared = ia.map(|i| ib.contains(&i));
    let count = shared.into_iter().filter(|&x| x).count();
    match count {
        0 => {
            let [p, q] = closest_pair(a, b);
            p == q
        }
        1 => {
            let pierces = |t: Tri, ids: [u32; 3], other: Tri, other_ids: [u32; 3]| {
                let i = ids.iter().position(|id| other_ids.contains(id)).unwrap();
                let (u, v) = (t[(i + 1) % 3], t[(i + 2) % 3]);
                let [p, q] = closest_pair([u, v, u], other);
                p == q
            };
            pierces(a, ia, b, ib) || pierces(b, ib, a, ia)
        }
        2 => {
            let i = shared.iter().position(|x| !*x).unwrap();
            let j = ib.iter().position(|id| !ia.contains(id)).unwrap();
            let (u, v) = (a[(i + 1) % 3], a[(i + 2) % 3]);
            let n = cross(sub(v, u), sub(a[i], u));
            coplanar(a, b[j]) && dot(n, cross(sub(v, u), sub(b[j], u))) > 0.
        }
        _ => true,
    }
}
