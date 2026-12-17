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

/// Sorted edge uses. One flat allocation covers all face corners.
pub struct EdgeTopology {
    uses: Vec<EdgeUse>,
    face_count: usize,
}

impl Mesh {
    fn edge_uses(&self) -> impl Iterator<Item = EdgeUse> {
        self.faces().enumerate().flat_map(|(face, vertices)| {
            vertices
                .iter()
                .zip(vertices.iter().cycle().skip(1))
                .map(move |(&from, &to)| EdgeUse {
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
        // Parents precede children, so a single pass assigns dense IDs.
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
