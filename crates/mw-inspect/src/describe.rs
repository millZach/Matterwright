use crate::math::*;
use mw_geom::{Bounds, Measurements, Mesh, Point, Triangle};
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

const BROAD_LEAF: usize = 16;
const BROAD_WORK_PER_PAIR: u128 = 64;

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct IntersectionStats {
    pub exact_tests: usize,
    pub broad_work: u128,
    pub broad_phase_bytes: usize,
}

struct BroadNode {
    bounds: Bounds,
    first: u32,
    count: u32,
    min_index: u32,
}

impl BroadNode {
    fn placeholder() -> Self {
        Self {
            bounds: Bounds {
                min: [0.; 3],
                max: [0.; 3],
            },
            first: 0,
            count: 0,
            min_index: u32::MAX,
        }
    }
}

struct BroadPhase {
    items: Vec<u32>,
    nodes: Vec<BroadNode>,
}

#[inline]
fn tri_bounds([a, b, c]: Tri) -> Bounds {
    Bounds {
        min: [
            a[0].min(b[0]).min(c[0]),
            a[1].min(b[1]).min(c[1]),
            a[2].min(b[2]).min(c[2]),
        ],
        max: [
            a[0].max(b[0]).max(c[0]),
            a[1].max(b[1]).max(c[1]),
            a[2].max(b[2]).max(c[2]),
        ],
    }
}

#[inline]
fn boxes_overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min[0] <= b.max[0]
        && b.min[0] <= a.max[0]
        && a.min[1] <= b.max[1]
        && b.min[1] <= a.max[1]
        && a.min[2] <= b.max[2]
        && b.min[2] <= a.max[2]
}

/// Exact node count and maximum recursion depth for median splitting with leaf cap `BROAD_LEAF`.
fn tree_shape(n: usize) -> (usize, usize) {
    if n == 0 {
        return (0, 0);
    }
    // Splitting slices of sizes `lo` and `lo + 1` at `len / 2` preserves a two-size level invariant.
    let (mut lo, mut c_lo, mut c_hi) = (n, 1usize, 0usize);
    let mut total = 0usize;
    let mut depth = 0usize;
    while lo > BROAD_LEAF {
        total += c_lo + c_hi;
        depth += 1;
        if lo.is_multiple_of(2) {
            c_lo = 2 * c_lo + c_hi;
            lo /= 2;
        } else {
            c_hi = c_lo + 2 * c_hi;
            lo /= 2;
        }
    }
    total += c_lo + c_hi;
    if lo == BROAD_LEAF && c_hi > 0 {
        total += 2 * c_hi;
        depth += 1;
    }
    (total, depth)
}

impl BroadPhase {
    fn build(triangles: &[Triangle], positions: &[Point]) -> Self {
        fn build_node(
            items: &mut [u32],
            start: usize,
            nodes: &mut Vec<BroadNode>,
            id: usize,
            triangles: &[Triangle],
            positions: &[Point],
        ) {
            let tri_box = |idx: u32| {
                let [a, b, c] = triangles[idx as usize].indices;
                tri_bounds([
                    positions[a as usize],
                    positions[b as usize],
                    positions[c as usize],
                ])
            };
            if items.len() <= BROAD_LEAF {
                items.sort_unstable();
                let mut b = tri_box(items[0]);
                for &idx in &items[1..] {
                    let tb = tri_box(idx);
                    for k in 0..3 {
                        b.min[k] = b.min[k].min(tb.min[k]);
                        b.max[k] = b.max[k].max(tb.max[k]);
                    }
                }
                nodes[id] = BroadNode {
                    bounds: b,
                    first: start as u32,
                    count: items.len() as u32,
                    min_index: items[0],
                };
                return;
            }
            // Choose the axis with the widest spread of triangle box centers (`min + max`).
            // `min` and `max` may return either zero for mixed signs and `total_cmp` orders
            // -0 before +0, so add 0.0 to turn every zero sum into +0.
            let first_box = tri_box(items[0]);
            let mut cmin = [
                first_box.min[0] + first_box.max[0] + 0.,
                first_box.min[1] + first_box.max[1] + 0.,
                first_box.min[2] + first_box.max[2] + 0.,
            ];
            let mut cmax = cmin;
            for &idx in &items[1..] {
                let tb = tri_box(idx);
                for k in 0..3 {
                    let c = tb.min[k] + tb.max[k] + 0.;
                    cmin[k] = cmin[k].min(c);
                    cmax[k] = cmax[k].max(c);
                }
            }
            let axis = (0..3)
                .max_by(|&a, &b| (cmax[a] - cmin[a]).total_cmp(&(cmax[b] - cmin[b])))
                .unwrap();
            let middle = items.len() / 2;
            let key = |&idx: &u32| {
                let [a, b, c] = triangles[idx as usize].indices;
                let (x, y, z) = (
                    positions[a as usize][axis],
                    positions[b as usize][axis],
                    positions[c as usize][axis],
                );
                x.min(y).min(z) + x.max(y).max(z) + 0.
            };
            // Keys carry no negative zero (see above) and ties break by unique triangle index,
            // so the split set does not depend on the platform.
            items.select_nth_unstable_by(middle, |a, b| key(a).total_cmp(&key(b)).then(a.cmp(b)));
            let first = nodes.len();
            nodes.resize_with(first + 2, BroadNode::placeholder);
            let (left, right) = items.split_at_mut(middle);
            build_node(left, start, nodes, first, triangles, positions);
            build_node(
                right,
                start + middle,
                nodes,
                first + 1,
                triangles,
                positions,
            );
            let (lb, lmin) = (&nodes[first].bounds, nodes[first].min_index);
            let (rb, rmin) = (&nodes[first + 1].bounds, nodes[first + 1].min_index);
            nodes[id] = BroadNode {
                bounds: Bounds {
                    min: [
                        lb.min[0].min(rb.min[0]),
                        lb.min[1].min(rb.min[1]),
                        lb.min[2].min(rb.min[2]),
                    ],
                    max: [
                        lb.max[0].max(rb.max[0]),
                        lb.max[1].max(rb.max[1]),
                        lb.max[2].max(rb.max[2]),
                    ],
                },
                first: first as u32,
                count: 0,
                min_index: lmin.min(rmin),
            };
        }

        let n = triangles.len();
        let mut items: Vec<u32> = (0..n as u32).collect();
        let (expected_nodes, _) = tree_shape(n);
        let mut nodes = Vec::with_capacity(expected_nodes);
        if !items.is_empty() {
            nodes.push(BroadNode::placeholder());
            build_node(&mut items, 0, &mut nodes, 0, triangles, positions);
            debug_assert_eq!(nodes.len(), expected_nodes);
        }
        Self { items, nodes }
    }

    fn bytes(&self) -> usize {
        self.items.capacity() * size_of::<u32>() + self.nodes.capacity() * size_of::<BroadNode>()
    }
}

pub(crate) fn intersection_test(mesh: &Mesh, budget: Option<usize>) -> IntersectionTest {
    intersection_test_with_stats(mesh, budget).0
}

// Broad-phase correctness, ordering and work bound:
//
// 1. No missed touching or crossing pair: every triangle vertex coordinate is finite
//    (|x| <= COORDINATE_LIMIT), and triangle and node boxes are built solely with `f64::min`
//    and `f64::max`, performing no arithmetic and introducing no rounding. Each box is the
//    exact real AABB of its triangles, and `box(T) <= box(N)` holds identically for every
//    descendant T of node N. We compare boxes with closed intervals (`a.min[k] <= b.max[k] &&
//    b.min[k] <= a.max[k]` for all k). Any two triangles that share a vertex or touch/cross at
//    a real point x satisfy `min_r a[r][k] <= x[k] <= max_s b[s][k]` and symmetrically on each
//    axis, so both their leaf boxes and every ancestor node box overlap and cannot be skipped.
//    The exact test itself is floating point and can report a contact that is not there. For
//    separate triangles in one tilted plane it does so at any distance: the all-pairs loop
//    reported a flat 4 by 4 quad sheet on z = 0.3x + 0.7y as crossing. Pairs with separate
//    boxes are not tested here, so those reports are gone. A false contact between triangles
//    whose boxes overlap is still reported (issue 64).
//
// 2. Identical `first_pair` order: the outer loop runs `i = 1..n` in ascending triangle order.
//    For fixed `i`, traversal tracks `best_j: Option<u32>` and `limit_j = best_j.unwrap_or(i)`,
//    pruning only subtrees with `min_index >= limit_j` and breaking sorted leaves at
//    `j >= limit_j`. No crossing partner `j* < limit_j` of `i` can be pruned before it is
//    tested, and `Checked { first_pair: Some(..) }` is returned only after the entire walk for
//    `i` completes without hitting any budget. Thus any returned `Checked` pair is the unique
//    lexicographical minimum `(i*, j*)` with `j* < i*`, matching the all-pairs loop.
//
// 3. Work bound: `ear_work` is capped at `budget`; exact `improper_intersection` calls are
//    capped at `budget`; and broad-phase work (`build_work = n * max(1, depth)` plus 1 per
//    popped node and 1 per tested leaf triangle) is capped at `BROAD_WORK_PER_PAIR * budget`
//    (`64 * budget`). Preflight rejects `n >= 2 && budget == 0` and `build_work > 64 * budget`
//    before allocating triangles or building the tree. Once `broad_work` reaches its cap, the
//    very next node pop or leaf test returns `NotChecked` with 0 further tests; once
//    `exact_tests` reaches `budget`, 0 further exact tests run and at most `64 * budget`
//    total broad-phase units can execute. For any mesh with total pairs `P = n(n - 1)/2 <= budget`,
//    every leaf for `n > BROAD_LEAF` has >= 8 items so node count `M < n / 4`; hence
//    `build_work <= 2P`, node pops <= P and leaf tests <= P, giving `broad_work <= 4P <= 64 * budget`
//    and `exact_tests <= P <= budget`. Such a mesh is `Checked` unless the ear-work limit,
//    triangulation or a degenerate face refuses it first, as before.
pub(crate) fn intersection_test_with_stats(
    mesh: &Mesh,
    budget: Option<usize>,
) -> (IntersectionTest, IntersectionStats) {
    use IntersectionTest::*;
    let mut stats = IntersectionStats::default();
    let Some(budget) = budget else {
        return (
            NotChecked {
                reason: "not requested".into(),
            },
            stats,
        );
    };
    let n = mesh.indices().len() - 2 * mesh.face_count();
    // Preflight before allocating triangles. Also bound worst-case ear searches
    // on large polygons, which can exceed the pair work on their own.
    let ear_work = mesh
        .faces()
        .filter(|f| f.len() > 4)
        .map(|f| (f.len() as u128 - 2).pow(3))
        .sum::<u128>();
    if ear_work > budget as u128 || (n >= 2 && budget == 0) {
        return (
            NotChecked {
                reason: "triangle test budget exceeded".into(),
            },
            stats,
        );
    }
    let broad_budget = (budget as u128).saturating_mul(BROAD_WORK_PER_PAIR);
    let (_, depth) = tree_shape(n);
    let build_work = (n as u128) * (depth.max(1) as u128);
    if n >= 2 && build_work > broad_budget {
        return (
            NotChecked {
                reason: "triangle test budget exceeded (broad phase)".into(),
            },
            stats,
        );
    }
    let triangles = match mesh.triangulate() {
        Ok(t) => t,
        Err(reason) => return (NotChecked { reason }, stats),
    };
    let positions = mesh.positions();
    let points = |t: &Triangle| t.indices.map(|i| positions[i as usize]);
    for a in &triangles {
        let tri = points(a);
        if tri
            .into_iter()
            .flatten()
            .any(|x| x.abs() > COORDINATE_LIMIT)
            || !squared(normal(tri)).is_normal()
        {
            return (
                NotChecked {
                    reason: format!("degenerate or out-of-range face {}", a.face),
                },
                stats,
            );
        }
    }
    if triangles.len() < 2 {
        return (Checked { first_pair: None }, stats);
    }
    let tree = BroadPhase::build(&triangles, positions);
    stats.broad_phase_bytes = tree.bytes();
    stats.broad_work = build_work;
    let mut stack = Vec::with_capacity(64);
    for (i, a) in triangles.iter().enumerate().skip(1) {
        let tri_i = points(a);
        let box_i = tri_bounds(tri_i);
        let mut best_j: Option<u32> = None;
        let mut limit_j = i as u32;
        stack.clear();
        stack.push(0usize);
        while let Some(node_id) = stack.pop() {
            if stats.broad_work >= broad_budget {
                return (
                    NotChecked {
                        reason: "triangle test budget exceeded (broad phase)".into(),
                    },
                    stats,
                );
            }
            stats.broad_work += 1;
            let node = &tree.nodes[node_id];
            if node.min_index >= limit_j {
                continue;
            }
            let first = node.first as usize;
            if node.count == 0 {
                let (left, right) = (first, first + 1);
                let l = &tree.nodes[left];
                let r = &tree.nodes[right];
                let take_l = l.min_index < limit_j && boxes_overlap(&box_i, &l.bounds);
                let take_r = r.min_index < limit_j && boxes_overlap(&box_i, &r.bounds);
                match (take_l, take_r) {
                    (true, true) => {
                        // Visit the smaller min_index child first to tighten `limit_j` sooner.
                        if l.min_index < r.min_index {
                            stack.push(right);
                            stack.push(left);
                        } else {
                            stack.push(left);
                            stack.push(right);
                        }
                    }
                    (true, false) => stack.push(left),
                    (false, true) => stack.push(right),
                    (false, false) => {}
                }
            } else {
                for &j in &tree.items[first..first + node.count as usize] {
                    if j >= limit_j {
                        break;
                    }
                    if stats.broad_work >= broad_budget {
                        return (
                            NotChecked {
                                reason: "triangle test budget exceeded (broad phase)".into(),
                            },
                            stats,
                        );
                    }
                    stats.broad_work += 1;
                    let b = &triangles[j as usize];
                    let tri_j = points(b);
                    if !boxes_overlap(&box_i, &tri_bounds(tri_j)) {
                        continue;
                    }
                    if stats.exact_tests == budget {
                        return (
                            NotChecked {
                                reason: "triangle test budget exceeded".into(),
                            },
                            stats,
                        );
                    }
                    stats.exact_tests += 1;
                    if improper_intersection(tri_i, tri_j, a.indices, b.indices) {
                        best_j = Some(j);
                        limit_j = j;
                        break;
                    }
                }
                if limit_j == 0 {
                    break;
                }
            }
        }
        if let Some(j) = best_j {
            return (
                Checked {
                    first_pair: Some([triangles[j as usize].face, a.face]),
                },
                stats,
            );
        }
    }
    (Checked { first_pair: None }, stats)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Original all-pairs implementation kept for differential testing.
    fn all_pairs_intersection_test(mesh: &Mesh, budget: Option<usize>) -> IntersectionTest {
        use IntersectionTest::*;
        let Some(budget) = budget else {
            return NotChecked {
                reason: "not requested".into(),
            };
        };
        let n = mesh.indices().len() - 2 * mesh.face_count();
        let ear_work = mesh
            .faces()
            .filter(|f| f.len() > 4)
            .map(|f| (f.len() as u128 - 2).pow(3))
            .sum::<u128>();
        if n as u128 * n.saturating_sub(1) as u128 / 2 > budget as u128 || ear_work > budget as u128
        {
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

    struct Rng(u64);
    impl Rng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }
        fn usize(&mut self, bound: usize) -> usize {
            (self.next_u64() % bound as u64) as usize
        }
        fn grid_coord(&mut self, span: i32) -> f64 {
            let v = (self.next_u64() % (2 * span as u64 + 1)) as i32 - span;
            v as f64 * 0.25
        }
        fn point(&mut self, span: i32) -> Point {
            [
                self.grid_coord(span),
                self.grid_coord(span),
                self.grid_coord(span),
            ]
        }
    }

    fn same_result(a: &IntersectionTest, b: &IntersectionTest) -> bool {
        match (a, b) {
            (
                IntersectionTest::Checked { first_pair: x },
                IntersectionTest::Checked { first_pair: y },
            ) => x == y,
            (
                IntersectionTest::NotChecked { reason: x },
                IntersectionTest::NotChecked { reason: y },
            ) => x == y,
            _ => false,
        }
    }

    fn generate_mesh(rng: &mut Rng, kind: usize) -> Mesh {
        match kind % 6 {
            // Random triangle soup in a compact grid: crosses, touches and coplanar contacts.
            0 => {
                let faces = 2 + rng.usize(24);
                let mut positions = Vec::new();
                let mut face_list = Vec::with_capacity(faces);
                for _ in 0..faces {
                    let base = positions.len() as u32;
                    let origin = rng.point(4);
                    positions.push(origin);
                    positions.push(add(origin, rng.point(4)));
                    positions.push(add(origin, rng.point(4)));
                    face_list.push(vec![base, base + 1, base + 2]);
                }
                Mesh::from_faces(positions, &face_list).unwrap()
            }
            // Shared vertex pool: produces 1-shared, 2-shared and 3-shared vertex pairs.
            1 => {
                let verts = 5 + rng.usize(14);
                let positions: Vec<Point> = (0..verts).map(|_| rng.point(5)).collect();
                let faces = 2 + rng.usize(26);
                let mut face_list = Vec::with_capacity(faces);
                for _ in 0..faces {
                    let a = rng.usize(verts) as u32;
                    let mut b = rng.usize(verts) as u32;
                    let mut c = rng.usize(verts) as u32;
                    if b == a {
                        b = (a + 1) % verts as u32;
                    }
                    while c == a || c == b {
                        c = (c + 1) % verts as u32;
                    }
                    face_list.push(vec![a, b, c]);
                }
                Mesh::from_faces(positions, &face_list).unwrap()
            }
            // Coplanar XY patches sharing vertices/edges (clean, folded-back, touching).
            2 => {
                let verts = 5 + rng.usize(10);
                let positions: Vec<Point> = (0..verts)
                    .map(|_| {
                        let z = if rng.usize(4) == 0 { -0.0 } else { 0.0 };
                        [rng.grid_coord(4), rng.grid_coord(4), z]
                    })
                    .collect();
                let faces = 2 + rng.usize(20);
                let mut face_list = Vec::with_capacity(faces);
                for _ in 0..faces {
                    let a = rng.usize(verts) as u32;
                    let mut b = rng.usize(verts) as u32;
                    let mut c = rng.usize(verts) as u32;
                    if b == a {
                        b = (a + 1) % verts as u32;
                    }
                    while c == a || c == b {
                        c = (c + 1) % verts as u32;
                    }
                    face_list.push(vec![a, b, c]);
                }
                Mesh::from_faces(positions, &face_list).unwrap()
            }
            // Clean small 2D perturbed quad sheet (sometimes with a crossing triangle appended).
            3 => {
                let nx = 2 + rng.usize(5) as u32;
                let ny = 2 + rng.usize(5) as u32;
                let mut positions = Vec::new();
                for j in 0..=ny {
                    for i in 0..=nx {
                        positions.push([i as f64, j as f64, rng.grid_coord(1) * 0.5]);
                    }
                }
                let mut face_list = Vec::new();
                let stride = nx + 1;
                for j in 0..ny {
                    for i in 0..nx {
                        let a = j * stride + i;
                        face_list.push(vec![a, a + 1, a + 1 + stride, a + stride]);
                    }
                }
                if rng.usize(2) == 0 {
                    // Plant a triangle touching or crossing an interior cell.
                    let base = positions.len() as u32;
                    let cx = (rng.usize(nx as usize) as f64) + 0.5;
                    let cy = (rng.usize(ny as usize) as f64) + 0.5;
                    let dz = if rng.usize(2) == 0 { 0.5 } else { 0.0 };
                    positions.extend([
                        [cx, cy, -1.0 + dz],
                        [cx, cy, 1.0 + dz],
                        [cx + 0.3, cy + 0.2, 1.0 + dz],
                    ]);
                    face_list.push(vec![base, base + 1, base + 2]);
                }
                Mesh::from_faces(positions, &face_list).unwrap()
            }
            // Fan around a shared hub vertex (exercises 1-shared and 2-shared rules heavily).
            4 => {
                let spokes = 4 + rng.usize(16);
                let mut positions = vec![[0., 0., 0.]];
                for s in 0..spokes {
                    let angle = (s as f64) * std::f64::consts::TAU / spokes as f64;
                    let r = 1.0 + (rng.usize(3) as f64) * 0.25;
                    let z = rng.grid_coord(2);
                    positions.push([r * angle.cos(), r * angle.sin(), z]);
                }
                let mut face_list = Vec::new();
                for s in 0..spokes {
                    let a = 1 + s as u32;
                    let b = 1 + ((s + 1) % spokes) as u32;
                    if rng.usize(6) == 0 {
                        // Occasionally fold a spoke back over the previous triangle.
                        let prev = 1 + ((s + spokes - 1) % spokes) as u32;
                        face_list.push(vec![0, a, prev]);
                    } else {
                        face_list.push(vec![0, a, b]);
                    }
                }
                Mesh::from_faces(positions, &face_list).unwrap()
            }
            // Separate touching/disjoint boxes and polygons (including quads and pentagons).
            _ => {
                let count = 2 + rng.usize(18);
                let mut positions = Vec::new();
                let mut face_list = Vec::new();
                for k in 0..count {
                    let base = positions.len() as u32;
                    let ox = (k % 4) as f64 * 1.0;
                    let oy = (k / 4) as f64 * 1.0;
                    let oz = rng.grid_coord(2);
                    if rng.usize(3) == 0 {
                        // Convex pentagon (exercises ear_work > 0 and multi-triangle faces).
                        positions.extend([
                            [ox, oy, oz],
                            [ox + 0.8, oy, oz],
                            [ox + 1.0, oy + 0.5, oz],
                            [ox + 0.5, oy + 0.9, oz],
                            [ox, oy + 0.6, oz],
                        ]);
                        face_list.push(vec![base, base + 1, base + 2, base + 3, base + 4]);
                    } else {
                        positions.extend([
                            [ox, oy, oz],
                            [ox + 1.0, oy, oz],
                            [ox + 1.0, oy + 1.0, oz],
                            [ox, oy + 1.0, oz],
                        ]);
                        face_list.push(vec![base, base + 1, base + 2, base + 3]);
                    }
                }
                Mesh::from_faces(positions, &face_list).unwrap()
            }
        }
    }

    #[test]
    fn tree_shape_matches_actual_node_count() {
        for n in 0..=160 {
            let mut positions = Vec::with_capacity(n.max(1) * 3);
            let mut faces = Vec::with_capacity(n);
            for k in 0..n {
                let x = k as f64 * 2.0;
                let base = positions.len() as u32;
                positions.extend([[x, 0., 0.], [x + 1., 0., 0.], [x, 1., 0.]]);
                faces.push(vec![base, base + 1, base + 2]);
            }
            if positions.is_empty() {
                positions.push([0.; 3]);
            }
            let mesh = Mesh::from_faces(positions, &faces).unwrap();
            let tris = mesh.triangulate().unwrap();
            let tree = BroadPhase::build(&tris, mesh.positions());
            let (expected_nodes, _) = tree_shape(n);
            assert_eq!(tree.nodes.len(), expected_nodes, "n={n}");
            assert_eq!(tree.nodes.capacity(), expected_nodes, "n={n}");
        }
    }

    #[test]
    fn differential_matches_all_pairs_on_generated_meshes() {
        let mut rng = Rng(0x5eed_c0de_2026_0058);
        let mut checked_clean = 0usize;
        let mut checked_crossing = 0usize;
        let mut not_checked_degenerate = 0usize;

        for case in 0..300 {
            let mesh = generate_mesh(&mut rng, case);
            let n = mesh.indices().len() - 2 * mesh.face_count();
            let total_pairs = n * n.saturating_sub(1) / 2;
            let ear_work: usize = mesh
                .faces()
                .filter(|f| f.len() > 4)
                .map(|f| (f.len() - 2).pow(3))
                .sum();
            let full_budget = total_pairs.max(ear_work);

            let expected = all_pairs_intersection_test(&mesh, Some(full_budget));
            let actual = intersection_test(&mesh, Some(full_budget));
            assert!(
                same_result(&expected, &actual),
                "case {case} (n={n}, budget={full_budget}): expected {expected:?}, got {actual:?}"
            );
            match &expected {
                IntersectionTest::Checked { first_pair: None } => checked_clean += 1,
                IntersectionTest::Checked {
                    first_pair: Some(_),
                } => checked_crossing += 1,
                IntersectionTest::NotChecked { .. } => not_checked_degenerate += 1,
            }

            // Budget = None must match identically.
            assert!(same_result(
                &all_pairs_intersection_test(&mesh, None),
                &intersection_test(&mesh, None),
            ));

            // Smaller budgets: whenever new code returns Checked, it must match the true answer.
            if full_budget > 0 {
                let small = full_budget / 3;
                let partial = intersection_test(&mesh, Some(small));
                if let IntersectionTest::Checked { .. } = &partial {
                    assert!(
                        same_result(&expected, &partial),
                        "case {case} (small budget={small}): expected {expected:?}, got {partial:?}"
                    );
                }
            }
        }
        assert!(checked_clean > 20, "checked_clean={checked_clean}");
        assert!(checked_crossing > 20, "checked_crossing={checked_crossing}");
        assert!(
            not_checked_degenerate > 0,
            "expected some degenerate cases in generator"
        );
    }

    #[test]
    fn first_pair_reports_lexicographical_minimum_and_never_partial_result() {
        // Place > BROAD_LEAF triangles so `tri 1` (right subtree, min_index = 1) and
        // `tri 2` (left subtree alongside `tri 0`, min_index = 0) live in separate subtrees.
        // Because the traversal visits smaller `min_index` first, when testing `tri_cross`
        // it visits `tri 2` BEFORE `tri 1`. It must still report `[1, tri_cross]`, and on
        // a tight budget that expires after `[2, tri_cross]` it must return `NotChecked`,
        // never the non-minimal pair `[2, tri_cross]`.
        let mut positions = vec![
            // tri 0: left side (x in [-10, -8]), puts min_index=0 in left subtree
            [-10., -1., 0.],
            [-8., -1., 0.],
            [-9., 1., 0.],
            // tri 1: right side center (x in [0, 20]), crosses tri_cross at x=0.5, y=0, z=0.25
            [0., -1., 0.25],
            [20., -1., 0.25],
            [0., 2., 0.25],
            // tri 2: left side center (x in [0, 1]), crosses tri_cross at x=0.5, z=-0.25
            [0., -1., -0.25],
            [1., -1., -0.25],
            [0.5, 2., -0.25],
        ];
        let mut faces: Vec<Vec<u32>> = vec![vec![0, 1, 2], vec![3, 4, 5], vec![6, 7, 8]];
        // tri_cross (face 3): crosses BOTH tri 2 (z = -0.25) and tri 1 (z = 0.25) at x = 0.5, y = 0.
        let tri_cross = faces.len() as u32;
        let base = positions.len() as u32;
        positions.extend([[0.5, 0., -1.], [0.5, 0., 1.], [0.5, 0.5, 1.]]);
        faces.push(vec![base, base + 1, base + 2]);
        // tri_later (face 4): crosses tri 0 (later `i`, earlier `j=0` — must NOT win).
        let base = positions.len() as u32;
        positions.extend([[-9., 0., -1.], [-9., 0., 1.], [-9., 0.5, 1.]]);
        faces.push(vec![base, base + 1, base + 2]);
        // Add 18 disjoint filler triangles (8 far left, 10 far right) so left leaf holds
        // tri 0, tri 4, tri 2 (min_index = 0) and right leaf holds tri 1 (min_index = 1).
        for k in 0..18 {
            let x = if k < 8 {
                -50. - k as f64 * 4.
            } else {
                50. + k as f64 * 4.
            };
            let base = positions.len() as u32;
            positions.extend([[x, 10., 0.], [x + 1., 10., 0.], [x, 11., 0.]]);
            faces.push(vec![base, base + 1, base + 2]);
        }

        let mesh = Mesh::from_faces(positions, &faces).unwrap();
        let n = faces.len();
        let total_pairs = n * (n - 1) / 2;

        let expected = all_pairs_intersection_test(&mesh, Some(total_pairs));
        assert!(
            matches!(
                expected,
                IntersectionTest::Checked {
                    first_pair: Some([1, f])
                } if f == tri_cross
            ),
            "{expected:?}"
        );
        let actual = intersection_test(&mesh, Some(total_pairs));
        assert!(same_result(&expected, &actual), "{actual:?}");

        // Tight budgets must either report NotChecked or the exact minimal pair [1, tri_cross],
        // never the partial crossing [2, tri_cross] found earlier in tree order.
        let (one, one_stats) = intersection_test_with_stats(&mesh, Some(1));
        assert!(
            matches!(one, IntersectionTest::NotChecked { .. }),
            "expected NotChecked after finding non-minimal crossing tri 2 first, got {one:?}"
        );
        assert_eq!(one_stats.exact_tests, 1);
        let (two, two_stats) = intersection_test_with_stats(&mesh, Some(2));
        assert!(
            matches!(
                two,
                IntersectionTest::Checked {
                    first_pair: Some([1, f])
                } if f == tri_cross
            ),
            "{two:?}"
        );
        assert_eq!(two_stats.exact_tests, 2);
    }

    fn helical_open_sheet(tris: u32, plant_crossing_at_end: bool) -> Mesh {
        // Connected 3D helical open sheet (1 open shell) spanning all three coordinate axes.
        let n = tris as usize;
        let turns = 100.0;
        let radius = 1000.0;
        let width = 2.0;
        let pitch = 20.0;
        let mut positions = Vec::with_capacity(n + 2 + usize::from(plant_crossing_at_end) * 3);
        for k in 0..n + 2 {
            let frac = k as f64 / n as f64;
            let theta = frac * turns * std::f64::consts::TAU;
            let r = radius + if k % 2 == 0 { 0.0 } else { width };
            let z = frac * turns * pitch;
            positions.push([r * theta.cos(), r * theta.sin(), z]);
        }
        let face_count = n + usize::from(plant_crossing_at_end);
        let mut indices = Vec::with_capacity(face_count * 3);
        let mut offsets = Vec::with_capacity(face_count + 1);
        offsets.push(0);
        for k in 0..n as u32 {
            if k % 2 == 0 {
                indices.extend([k, k + 1, k + 2]);
            } else {
                indices.extend([k, k + 2, k + 1]);
            }
            offsets.push((k + 1) * 3);
        }
        if plant_crossing_at_end {
            // Pierce face `target` cleanly through its centroid along its normal.
            let target = n - 10;
            let a = positions[indices[target * 3] as usize];
            let b = positions[indices[target * 3 + 1] as usize];
            let c = positions[indices[target * 3 + 2] as usize];
            let mid = center([a, b, c]);
            let dir = unit(normal([a, b, c])).unwrap();
            let side = unit(sub(b, a)).unwrap();
            let base = positions.len() as u32;
            positions.extend([
                sub(mid, mul(dir, 0.25)),
                add(mid, mul(dir, 0.25)),
                add(add(mid, mul(dir, 0.25)), mul(side, 0.25)),
            ]);
            indices.extend([base, base + 1, base + 2]);
            offsets.push(indices.len() as u32);
        }
        Mesh::new(positions, indices, offsets, Default::default(), vec![]).unwrap()
    }

    #[test]
    fn open_sheet_of_400k_triangles_is_clean() {
        let mesh = helical_open_sheet(400_000, false);
        let d = describe(&mesh, Some(2_000_000)).unwrap();
        assert!(!d.closed);
        assert_eq!(d.shell_count, 1);
        assert_eq!(d.measurements.face_count, 400_000);
        assert!(matches!(
            d.self_intersection,
            IntersectionTest::Checked { first_pair: None }
        ));
    }

    #[test]
    fn open_sheet_of_400k_triangles_reports_planted_crossing_near_end() {
        let mesh = helical_open_sheet(400_000, true);
        let d = describe(&mesh, Some(2_000_000)).unwrap();
        assert!(
            matches!(
                d.self_intersection,
                IntersectionTest::Checked {
                    first_pair: Some([399_990, 400_000])
                }
            ),
            "{:?}",
            d.self_intersection
        );
    }

    fn quad_grid(nx: u32, ny: u32) -> Mesh {
        let mut positions = Vec::with_capacity(((nx + 1) * (ny + 1)) as usize);
        for j in 0..=ny {
            for i in 0..=nx {
                let (x, y) = (i as f64, j as f64);
                let z = 0.2 * (x * 0.05).sin() * (y * 0.05).cos();
                positions.push([x, y, z]);
            }
        }
        let faces = (nx * ny) as usize;
        let mut indices = Vec::with_capacity(faces * 4);
        let stride = nx + 1;
        for j in 0..ny {
            for i in 0..nx {
                let a = j * stride + i;
                indices.extend([a, a + 1, a + 1 + stride, a + stride]);
            }
        }
        let offsets = (0..=faces as u32).map(|k| k * 4).collect();
        Mesh::new(positions, indices, offsets, Default::default(), vec![]).unwrap()
    }

    #[test]
    fn budget_exhaustion_stops_early_for_exact_and_broad_phase_limits() {
        // 1. Mid-traversal exact-test budget exhaustion on a 5,824-triangle 2D sheet.
        let sheet = quad_grid(56, 52);
        let (full, full_stats) = intersection_test_with_stats(&sheet, Some(200_000));
        assert!(matches!(
            full,
            IntersectionTest::Checked { first_pair: None }
        ));
        assert!(full_stats.exact_tests > 10_000);

        let limit = 1_000;
        let (stopped, stats) = intersection_test_with_stats(&sheet, Some(limit));
        assert!(
            matches!(
                &stopped,
                IntersectionTest::NotChecked { reason } if reason.contains("budget")
            ),
            "{stopped:?}"
        );
        assert_eq!(stats.exact_tests, limit);
        assert!(stats.exact_tests < full_stats.exact_tests);
        assert!(stats.broad_work <= (limit as u128) * BROAD_WORK_PER_PAIR);

        // 2. Preflight broad-phase rejection before allocating triangles or building the tree.
        let large = quad_grid(250, 200); // 100,000 triangles
        let (preflight, pre_stats) = intersection_test_with_stats(&large, Some(10));
        assert!(
            matches!(
                &preflight,
                IntersectionTest::NotChecked { reason } if reason.contains("budget")
            ),
            "{preflight:?}"
        );
        assert_eq!(pre_stats.exact_tests, 0);
        assert_eq!(pre_stats.broad_work, 0);
        assert_eq!(pre_stats.broad_phase_bytes, 0);

        // 3. Mid-traversal broad-phase budget exhaustion with zero overlapping triangle boxes:
        //    300 disjoint triangles have build_work = 300 * 5 = 1,500 <= 30 * 64 = 1,920, so
        //    preflight passes and traversal stops right at broad_budget = 1,920 with 0 exact tests.
        let count = 300usize;
        let mut positions = Vec::with_capacity(count * 3);
        let mut faces = Vec::with_capacity(count);
        for k in 0..count {
            let base = positions.len() as u32;
            let x = k as f64 * 2.0;
            positions.extend([[x, 0., 0.], [x + 1., 0., 0.], [x, 1., 0.]]);
            faces.push(vec![base, base + 1, base + 2]);
        }
        let disjoint_many = Mesh::from_faces(positions, &faces).unwrap();
        let (bp_stopped, bp_stats) = intersection_test_with_stats(&disjoint_many, Some(30));
        assert!(
            matches!(
                &bp_stopped,
                IntersectionTest::NotChecked { reason } if reason.contains("broad phase")
            ),
            "{bp_stopped:?}, stats={bp_stats:?}"
        );
        assert_eq!(bp_stats.exact_tests, 0);
        assert_eq!(bp_stats.broad_work, 30 * BROAD_WORK_PER_PAIR);

        // 4. Zero budget: refused for >= 2 triangles even when boxes are disjoint, clean for <= 1.
        let disjoint = Mesh::from_faces(
            vec![
                [0., 0., 0.],
                [1., 0., 0.],
                [0., 1., 0.],
                [5., 0., 0.],
                [6., 0., 0.],
                [5., 1., 0.],
            ],
            &[vec![0, 1, 2], vec![3, 4, 5]],
        )
        .unwrap();
        let (zero_res, zero_stats) = intersection_test_with_stats(&disjoint, Some(0));
        assert!(matches!(zero_res, IntersectionTest::NotChecked { .. }));
        assert_eq!(zero_stats.exact_tests, 0);

        let single = Mesh::from_faces(
            vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            &[vec![0, 1, 2]],
        )
        .unwrap();
        assert!(matches!(
            intersection_test(&single, Some(0)),
            IntersectionTest::Checked { first_pair: None }
        ));
    }

    fn shuffle(rng: &mut Rng, faces: &mut [Vec<u32>]) {
        for k in (1..faces.len()).rev() {
            let other = rng.usize(k + 1);
            faces.swap(k, other);
        }
    }

    /// Separate triangles scattered in a cube, so triangle order is unrelated to position.
    fn scattered_triangles(rng: &mut Rng, count: usize, span: i32, edge: i32) -> Mesh {
        let mut positions = Vec::with_capacity(count * 3);
        let mut faces = Vec::with_capacity(count);
        while faces.len() < count {
            let origin = rng.point(span);
            let tri = [
                origin,
                add(origin, rng.point(edge)),
                add(origin, rng.point(edge)),
            ];
            if !squared(normal(tri)).is_normal() {
                continue;
            }
            let base = positions.len() as u32;
            positions.extend(tri);
            faces.push(vec![base, base + 1, base + 2]);
        }
        Mesh::from_faces(positions, &faces).unwrap()
    }

    /// A bumpy quad sheet with upright triangles that cross, touch or clear it, faces shuffled.
    fn shuffled_sheet(rng: &mut Rng, nx: u32, ny: u32, planted: usize) -> Mesh {
        let mut positions = Vec::new();
        for j in 0..=ny {
            for i in 0..=nx {
                positions.push([i as f64, j as f64, rng.grid_coord(1) * 0.5]);
            }
        }
        let stride = nx + 1;
        let mut faces = Vec::new();
        for j in 0..ny {
            for i in 0..nx {
                let a = j * stride + i;
                faces.push(vec![a, a + 1, a + 1 + stride, a + stride]);
            }
        }
        for _ in 0..planted {
            let base = positions.len() as u32;
            let x = rng.usize(nx as usize) as f64 + 0.25 + 0.25 * rng.usize(3) as f64;
            let y = rng.usize(ny as usize) as f64 + 0.25 + 0.25 * rng.usize(3) as f64;
            let lift = 0.25 * rng.usize(6) as f64;
            positions.extend([
                [x, y, lift - 1.],
                [x, y, lift + 1.],
                [x + 0.3, y + 0.2, lift + 1.],
            ]);
            faces.push(vec![base, base + 1, base + 2]);
        }
        shuffle(rng, &mut faces);
        Mesh::from_faces(positions, &faces).unwrap()
    }

    /// A flat strip crossed by many separate upright triangles, faces shuffled. Whichever
    /// triangle of the strip comes first in triangle order has several partners spread over
    /// the tree, so the walk often meets a larger partner before the smallest.
    fn shuffled_comb(rng: &mut Rng, teeth: usize, fillers: usize) -> Mesh {
        let length = 2. * teeth as f64;
        let mut positions = vec![
            [-1., -0.5, 0.],
            [length, -0.5, 0.],
            [length, 0.5, 0.],
            [-1., 0.5, 0.],
        ];
        let mut faces = vec![vec![0, 1, 2, 3]];
        for k in 0..teeth {
            let base = positions.len() as u32;
            let x = 2. * k as f64;
            // One tooth in three stands clear of the strip.
            let lift = if rng.usize(3) == 0 { 2. } else { 0. };
            positions.extend([
                [x, 0., lift - 0.5],
                [x, 0., lift + 0.5],
                [x + 0.5, 0.25, lift + 0.5],
            ]);
            faces.push(vec![base, base + 1, base + 2]);
        }
        for k in 0..fillers {
            let base = positions.len() as u32;
            let x = 3. * k as f64;
            positions.extend([[x, 10., 0.], [x + 1., 10., 0.], [x, 11., 0.5]]);
            faces.push(vec![base, base + 1, base + 2]);
        }
        shuffle(rng, &mut faces);
        Mesh::from_faces(positions, &faces).unwrap()
    }

    #[test]
    fn shuffled_meshes_match_all_pairs_for_every_budget() {
        // Trees here are several levels deep and triangle order is unrelated to position, so
        // the smallest partner of a triangle is rarely the first one the walk meets.
        let mut rng = Rng(0x0bad_5eed_1357_9bdf);
        let (mut clean, mut crossing, mut partial_answers) = (0usize, 0usize, 0usize);
        for case in 0..36usize {
            let mesh = match case % 3 {
                0 => {
                    let count = 17 + rng.usize(240);
                    let span = [8, 20, 40, 80][rng.usize(4)];
                    let edge = 2 + rng.usize(6) as i32;
                    scattered_triangles(&mut rng, count, span, edge)
                }
                1 => {
                    let (nx, ny) = (3 + rng.usize(10) as u32, 3 + rng.usize(10) as u32);
                    let planted = rng.usize(6);
                    shuffled_sheet(&mut rng, nx, ny, planted)
                }
                _ => {
                    let (teeth, fillers) = (20 + rng.usize(60), 20 + rng.usize(80));
                    shuffled_comb(&mut rng, teeth, fillers)
                }
            };
            let n = mesh.indices().len() - 2 * mesh.face_count();
            let pairs = n * (n - 1) / 2;
            let expected = all_pairs_intersection_test(&mesh, Some(pairs));
            let (actual, stats) = intersection_test_with_stats(&mesh, Some(pairs));
            assert!(
                same_result(&expected, &actual),
                "case {case} (n={n}): expected {expected:?}, got {actual:?}"
            );
            assert!(stats.exact_tests <= pairs, "case {case}: {stats:?}");
            assert!(
                stats.broad_work <= 4 * pairs as u128,
                "case {case}: {stats:?}"
            );
            match &expected {
                IntersectionTest::Checked { first_pair: None } => clean += 1,
                IntersectionTest::Checked {
                    first_pair: Some(_),
                } => crossing += 1,
                IntersectionTest::NotChecked { reason } => panic!("case {case}: {reason}"),
            }
            for budget in [pairs / 2, pairs / 7, 9 * n, 64, 1 + rng.usize(pairs)] {
                let (partial, stats) = intersection_test_with_stats(&mesh, Some(budget));
                assert!(stats.exact_tests <= budget, "case {case}: {stats:?}");
                assert!(
                    stats.broad_work <= BROAD_WORK_PER_PAIR * budget as u128,
                    "case {case}: {stats:?}"
                );
                if let IntersectionTest::Checked { .. } = &partial {
                    partial_answers += 1;
                    assert!(
                        same_result(&expected, &partial),
                        "case {case} (n={n}, budget={budget}): expected {expected:?}, got {partial:?}"
                    );
                }
            }
        }
        assert!(clean >= 5, "clean={clean}");
        assert!(crossing >= 15, "crossing={crossing}");
        assert!(partial_answers >= 60, "partial_answers={partial_answers}");
    }

    #[test]
    fn tree_shape_matches_a_direct_recursion() {
        fn direct(n: usize) -> (usize, usize) {
            if n <= BROAD_LEAF {
                return (1, 0);
            }
            let (left, right) = (direct(n / 2), direct(n - n / 2));
            (1 + left.0 + right.0, 1 + left.1.max(right.1))
        }
        assert_eq!(tree_shape(0), (0, 0));
        for n in 1..=5_000 {
            assert_eq!(tree_shape(n), direct(n), "n={n}");
        }
    }

    fn row_of_triangles(count: usize) -> Mesh {
        let mut positions = Vec::with_capacity(count * 3);
        let mut faces = Vec::with_capacity(count);
        for k in 0..count {
            let base = positions.len() as u32;
            let x = k as f64 * 2.0;
            positions.extend([[x, 0., 0.], [x + 1., 0., 0.], [x, 1., 0.]]);
            faces.push(vec![base, base + 1, base + 2]);
        }
        Mesh::from_faces(positions, &faces).unwrap()
    }

    #[test]
    fn build_work_is_counted_and_refused_before_the_tree_is_built() {
        // Two separate triangles: 2 for the build, 1 for the root and 1 for the leaf entry.
        let (two, stats) = intersection_test_with_stats(&row_of_triangles(2), Some(1));
        assert!(matches!(
            two,
            IntersectionTest::Checked { first_pair: None }
        ));
        assert_eq!((stats.broad_work, stats.exact_tests), (4, 0));

        // Forty triangles split twice, so the build costs 80 and a budget of 1 (64 units of
        // tree work) is refused before anything is allocated.
        assert_eq!(tree_shape(40), (7, 2));
        let (forty, stats) = intersection_test_with_stats(&row_of_triangles(40), Some(1));
        assert!(
            matches!(
                &forty,
                IntersectionTest::NotChecked { reason } if reason.contains("broad phase")
            ),
            "{forty:?}"
        );
        assert_eq!((stats.broad_work, stats.broad_phase_bytes), (0, 0));
    }

    #[test]
    fn tree_budget_exhaustion_never_reports_a_partial_pair() {
        // The last triangle crosses triangles 1 and 2. Fillers before it use up tree work, so
        // at some budgets the walk has met triangle 2 when the tree budget runs out.
        let mut positions = vec![
            [-10., -1., 0.],
            [-8., -1., 0.],
            [-9., 1., 0.],
            [0., -1., 0.25],
            [20., -1., 0.25],
            [0., 2., 0.25],
            [0., -1., -0.25],
            [1., -1., -0.25],
            [0.5, 2., -0.25],
        ];
        let mut faces: Vec<Vec<u32>> = vec![vec![0, 1, 2], vec![3, 4, 5], vec![6, 7, 8]];
        for k in 0..56 {
            let x = if k % 2 == 0 {
                -50. - 4. * k as f64
            } else {
                50. + 4. * k as f64
            };
            let base = positions.len() as u32;
            positions.extend([[x, 10., 0.], [x + 1., 10., 0.], [x, 11., 0.]]);
            faces.push(vec![base, base + 1, base + 2]);
        }
        let last = faces.len() as u32;
        let base = positions.len() as u32;
        positions.extend([[0.5, 0., -1.], [0.5, 0., 1.], [0.5, 0.5, 1.]]);
        faces.push(vec![base, base + 1, base + 2]);
        let mesh = Mesh::from_faces(positions, &faces).unwrap();

        let (mut refused_by_tree_work, mut answered) = (0usize, 0usize);
        for budget in 1..=80 {
            let (result, stats) = intersection_test_with_stats(&mesh, Some(budget));
            match &result {
                IntersectionTest::Checked { first_pair } => {
                    assert_eq!(*first_pair, Some([1, last]), "budget {budget}");
                    answered += 1;
                }
                IntersectionTest::NotChecked { reason } => {
                    // A crossing had been met when the tree budget ran out.
                    if reason.contains("broad phase") && stats.exact_tests > 0 {
                        refused_by_tree_work += 1;
                    }
                }
            }
        }
        assert!(refused_by_tree_work > 0 && answered > 0);
    }

    #[test]
    fn tilted_flat_sheets_are_clean() {
        // The all-pairs loop reported both as crossing: its exact test finds false contacts
        // between separate triangles in one tilted plane. Their boxes are apart.
        for cells in [4u32, 8] {
            let stride = cells + 1;
            let mut positions = Vec::new();
            for j in 0..stride {
                for i in 0..stride {
                    let (x, y) = (i as f64, j as f64);
                    positions.push([x, y, 0.3 * x + 0.7 * y]);
                }
            }
            let mut faces = Vec::new();
            for j in 0..cells {
                for i in 0..cells {
                    let a = j * stride + i;
                    faces.push(vec![a, a + 1, a + 1 + stride, a + stride]);
                }
            }
            let mesh = Mesh::from_faces(positions, &faces).unwrap();
            let result = intersection_test(&mesh, Some(100_000));
            assert!(
                matches!(result, IntersectionTest::Checked { first_pair: None }),
                "{cells} by {cells}: {result:?}"
            );
        }
    }

    #[test]
    fn the_sign_of_zero_does_not_change_the_tree() {
        // A wall of triangles in the plane x = 0 beside triangles spread along x. Writing some
        // of the wall's zeros as -0 must not change how the tree splits, and so not the work.
        let wall_and_row = |negative_zero: bool| {
            let mut positions = Vec::new();
            let mut faces = Vec::new();
            for k in 0..200u32 {
                let zero = if negative_zero && k % 2 == 1 {
                    -0.0
                } else {
                    0.0
                };
                let (y, z) = ((k % 20) as f64 * 2., (k / 20) as f64 * 2.);
                let base = positions.len() as u32;
                positions.extend([[zero, y, z], [zero, y + 1., z], [zero, y, z + 1.]]);
                faces.push(vec![base, base + 1, base + 2]);
            }
            for k in 0..200u32 {
                let x = (k as f64 - 100.) * 2. + 1.;
                let base = positions.len() as u32;
                positions.extend([[x, 0., 50.], [x + 1., 0., 50.], [x, 1., 50.]]);
                faces.push(vec![base, base + 1, base + 2]);
            }
            Mesh::from_faces(positions, &faces).unwrap()
        };
        let (plain, plain_stats) = intersection_test_with_stats(&wall_and_row(false), Some(80_000));
        let (signed, signed_stats) =
            intersection_test_with_stats(&wall_and_row(true), Some(80_000));
        assert!(matches!(
            plain,
            IntersectionTest::Checked { first_pair: None }
        ));
        assert!(same_result(&plain, &signed));
        assert_eq!(
            (plain_stats.broad_work, plain_stats.exact_tests),
            (signed_stats.broad_work, signed_stats.exact_tests)
        );
    }
}
