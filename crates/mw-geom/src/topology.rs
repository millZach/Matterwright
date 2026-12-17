use crate::{
    Mesh, Point,
    math::{area_vector, scale_by, unit},
};
use std::collections::BTreeMap;

pub(crate) fn edge(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

/// A face traverses an edge from `from` to `to` in winding order.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct EdgeUse {
    pub from: u32,
    pub to: u32,
    pub face: u32,
}

impl EdgeUse {
    fn key(&self) -> [u32; 2] {
        edge(self.from, self.to)
    }

    pub(crate) fn paired(uses: &[Self]) -> bool {
        matches!(uses, [a, b] if a.from != a.to && a.from == b.to && a.to == b.from && a.face != b.face)
    }
}

/// A single shell containing every vertex needs no per-face grouping.
pub(crate) enum ClosedShells {
    WholeMesh,
    ByFace(Vec<usize>),
}

enum Pairing {
    Closed(ClosedShells),
    NotClosed,
    /// The search budget ran out. Use the sorted edge index instead.
    TooManyProbes,
}

/// Average list entries one reverse edge use may visit before `pair_edges`
/// gives up. It bounds the search at vertices with many higher neighbors.
const PROBES_PER_PAIR: usize = 8;

fn directed_edges(polygon: &[u32]) -> impl Iterator<Item = (u32, u32)> {
    let mut previous = polygon[polygon.len() - 1];
    polygon
        .iter()
        .map(move |&to| (std::mem::replace(&mut previous, to), to))
}

/// Sorted edge uses. One flat allocation covers all face corners.
pub struct EdgeTopology {
    uses: Vec<EdgeUse>,
    face_count: usize,
}

impl Mesh {
    fn edge_uses(&self) -> impl Iterator<Item = EdgeUse> {
        self.faces().enumerate().flat_map(|(face, vertices)| {
            directed_edges(vertices).map(move |(from, to)| EdgeUse {
                from,
                to,
                face: face as u32,
            })
        })
    }

    /// Index all edge uses, including repeated and non-manifold edges.
    pub fn edge_topology(&self) -> EdgeTopology {
        // Count by the lower endpoint, then sort just the uses in each bucket.
        // Cap the bucket count for sparse meshes with many unused vertices.
        let corners = self.indices().len();
        let buckets = self.vertex_count().min(corners.max(1));
        let bucket = |u: EdgeUse| (u.from.min(u.to) as usize).min(buckets - 1);
        let mut counts = vec![0u32; buckets];
        for u in self.edge_uses() {
            counts[bucket(u)] += 1;
        }
        // Reuse the counts as each bucket's next free slot, beginning at its start.
        let mut cursors = counts;
        let mut start = 0;
        for cursor in &mut cursors {
            let count = *cursor;
            *cursor = start;
            start += count;
        }
        let mut uses = vec![
            EdgeUse {
                from: 0,
                to: 0,
                face: 0
            };
            corners
        ];
        for u in self.edge_uses() {
            let cursor = &mut cursors[bucket(u)];
            uses[*cursor as usize] = u;
            *cursor += 1;
        }
        // Each cursor now points just past its bucket.
        let mut first = 0;
        for end in cursors {
            uses[first..end as usize].sort_unstable_by_key(|u| (u.key(), u.face, u.from));
            first = end as usize;
        }
        EdgeTopology {
            uses,
            face_count: self.face_count(),
        }
    }

    /// Measurement needs no sorted edge index or boundary walks. Keep only uses
    /// from lower to higher vertex ID, then match each reverse use once.
    pub(crate) fn closed_shells(&self) -> Option<ClosedShells> {
        let corners = self.indices().len();
        if corners == 0 || !corners.is_multiple_of(2) {
            return None;
        }
        // Avoid vertex-sized tables on sparse inputs, and bound the work of
        // searching lists at high-valence vertices.
        if self.vertex_count() <= corners {
            match self.pair_edges() {
                Pairing::Closed(shells) => return Some(shells),
                Pairing::NotClosed => return None,
                Pairing::TooManyProbes => {}
            }
        }
        let edges = self.edge_topology();
        edges
            .is_closed()
            .then(|| ClosedShells::ByFace(edges.connected_shells()))
    }

    fn pair_edges(&self) -> Pairing {
        struct Link {
            to: u32,
            face: u32,
            next: u32,
        }
        // Both face and link counts are strictly below the number of corners,
        // so neither marker is a valid link or face.
        const END: u32 = u32::MAX; // No further link in a vertex's list.
        const MATCHED: u32 = u32::MAX; // Replaces the face of a paired link.
        let pairs = self.indices().len() / 2;
        let mut first = vec![END; self.vertex_count()];
        let mut used = vec![false; self.vertex_count()];
        let mut links = Vec::with_capacity(pairs);
        for (face, polygon) in self.faces().enumerate() {
            let face = face as u32;
            for (from, to) in directed_edges(polygon) {
                used[from as usize] = true;
                if from < to {
                    if links.len() == pairs {
                        return Pairing::NotClosed;
                    }
                    let next = std::mem::replace(&mut first[from as usize], links.len() as u32);
                    links.push(Link { to, face, next });
                } else if from == to {
                    return Pairing::NotClosed;
                }
            }
        }
        if links.len() != pairs {
            return Pairing::NotClosed;
        }
        let mut parent: Vec<_> = (0..self.face_count()).collect();
        let mut budget = pairs.saturating_mul(PROBES_PER_PAIR);
        for (face, polygon) in self.faces().enumerate() {
            let face = face as u32;
            for (from, to) in directed_edges(polygon) {
                if from < to {
                    continue;
                }
                let mut cursor = first[to as usize];
                loop {
                    if cursor == END {
                        return Pairing::NotClosed;
                    }
                    let Some(rest) = budget.checked_sub(1) else {
                        return Pairing::TooManyProbes;
                    };
                    budget = rest;
                    let link = &mut links[cursor as usize];
                    if link.to == from {
                        // Keep matched links in place. A second use of the same
                        // edge always finds the same link and fails. Equal counts
                        // then imply all forward uses were matched exactly once.
                        if link.face == MATCHED || link.face == face {
                            return Pairing::NotClosed;
                        }
                        unite(&mut parent, face as usize, link.face as usize);
                        link.face = MATCHED;
                        break;
                    }
                    cursor = link.next;
                }
            }
        }
        let ids = dense_ids(parent);
        Pairing::Closed(
            if ids.iter().all(|&id| id == 0) && used.into_iter().all(|v| v) {
                ClosedShells::WholeMesh
            } else {
                ClosedShells::ByFace(ids)
            },
        )
    }

    pub(crate) fn face_area_vector(&self, face: &[u32]) -> (Point, i32) {
        area_vector(face, |i| self.positions()[i as usize])
    }

    /// Unit polygon normals in face order. Zero indicates an undefined normal.
    pub fn face_normals(&self) -> Vec<Point> {
        self.faces()
            .map(|f| unit(self.face_area_vector(f).0).unwrap_or_default())
            .collect()
    }

    /// Unit normals in vertex order, weighted by incident polygon area.
    /// Ignores crease tags. Unused vertices and cancelling normals return zero.
    pub fn vertex_normals(&self) -> Vec<Point> {
        let mut normals = vec![[0.; 3]; self.vertex_count()];
        let mut exponents = vec![0; self.vertex_count()];
        for face in self.faces() {
            let (v, exponent) = self.face_area_vector(face);
            if v == [0.; 3] {
                continue;
            }
            for &i in face {
                let normal = &mut normals[i as usize];
                let power = &mut exponents[i as usize];
                if *normal == [0.; 3] {
                    *normal = v;
                    *power = exponent;
                    continue;
                }
                let common = exponent.max(*power);
                for (sum, x) in normal.iter_mut().zip(v) {
                    *sum = scale_by(*sum, *power - common) + scale_by(x, exponent - common);
                }
                *power = common;
            }
        }
        for n in &mut normals {
            *n = unit(*n).unwrap_or_default();
        }
        normals
    }
}

impl EdgeTopology {
    /// Undirected [low, high] vertex IDs and all directed uses in face order.
    pub fn edges(&self) -> impl Iterator<Item = ([u32; 2], &[EdgeUse])> {
        self.uses
            .chunk_by(|a, b| a.key() == b.key())
            .map(|uses| (uses[0].key(), uses))
    }

    /// True for nonempty meshes with two opposite uses of every edge.
    /// This does not test for self-intersection or vertex manifoldness.
    pub fn is_closed(&self) -> bool {
        !self.uses.is_empty() && self.edges().all(|(_, uses)| EdgeUse::paired(uses))
    }

    /// Dense shell ID per face, numbered by first face. Shared edges connect
    /// faces even on open or non-manifold meshes. Shared vertices alone do not.
    pub fn connected_shells(&self) -> Vec<usize> {
        let mut parent: Vec<_> = (0..self.face_count).collect();
        for (_, uses) in self.edges() {
            for u in &uses[1..] {
                unite(&mut parent, uses[0].face as usize, u.face as usize);
            }
        }
        dense_ids(parent)
    }

    /// Walk one-use edges in face direction. Each loop starts at its least
    /// vertex ID, without repeating it at the end. Reject ambiguous boundaries.
    pub fn boundary_loops(&self) -> Result<Vec<Vec<u32>>, String> {
        let mut next = BTreeMap::new();
        for (_, uses) in self.edges() {
            if let [u] = uses
                && next.insert(u.from, u.to).is_some()
            {
                return Err(format!(
                    "branched or inconsistently wound boundary at vertex {}",
                    u.from
                ));
            }
        }
        let mut loops = Vec::new();
        while let Some((start, mut vertex)) = next.pop_first() {
            let mut path = vec![start];
            while vertex != start {
                path.push(vertex);
                vertex = next
                    .remove(&vertex)
                    .ok_or_else(|| format!("broken boundary at vertex {vertex}"))?;
            }
            loops.push(path);
        }
        Ok(loops)
    }
}

// Parents precede children, so a single pass assigns dense IDs.
fn dense_ids(mut parent: Vec<usize>) -> Vec<usize> {
    let mut count = 0;
    for i in 0..parent.len() {
        if parent[i] == i {
            parent[i] = count;
            count += 1;
        } else {
            parent[i] = parent[parent[i]];
        }
    }
    parent
}

pub(crate) fn unite(parent: &mut [usize], a: usize, b: usize) {
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let a = root(parent, a);
    let b = root(parent, b);
    parent[a.max(b)] = a.min(b);
}
