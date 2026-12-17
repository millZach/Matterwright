use crate::math::*;
use mw_geom::{Bounds, Mesh, Point, Triangle};
use serde::Serialize;

const LEAF: usize = 8;

// Leaves refer directly into the partitioned input. Siblings are adjacent.
struct Node {
    bounds: Bounds,
    first: u32,
    count: u32,
}
struct Tree<T> {
    items: Vec<T>,
    nodes: Vec<Node>,
}
impl<T> Tree<T> {
    fn new(mut items: Vec<T>, envelope: impl Fn(&T) -> Bounds) -> Self {
        fn build<T>(
            items: &mut [T],
            start: usize,
            nodes: &mut Vec<Node>,
            id: usize,
            envelope: &impl Fn(&T) -> Bounds,
        ) {
            let b = bounds(items.iter().flat_map(|item| {
                let b = envelope(item);
                [b.min, b.max]
            }))
            .unwrap();
            let span = sub(b.max, b.min);
            if items.len() <= LEAF {
                nodes[id] = Node {
                    bounds: b,
                    first: start as u32,
                    count: items.len() as u32,
                };
                return;
            }
            let axis = (0..3).max_by(|&i, &j| span[i].total_cmp(&span[j])).unwrap();
            let middle = items.len() / 2;
            let key = |item: &T| {
                let b = envelope(item);
                b.min[axis] + b.max[axis]
            };
            items.select_nth_unstable_by(middle, |a, b| key(a).total_cmp(&key(b)));
            let first = nodes.len();
            nodes[id] = Node {
                bounds: b,
                first: first as u32,
                count: 0,
            };
            nodes.resize_with(first + 2, placeholder);
            let (a, b) = items.split_at_mut(middle);
            build(a, start, nodes, first, envelope);
            build(b, start + middle, nodes, first + 1, envelope);
        }
        fn placeholder() -> Node {
            Node {
                bounds: Bounds {
                    min: [0.; 3],
                    max: [0.; 3],
                },
                first: 0,
                count: 0,
            }
        }
        let mut nodes = Vec::with_capacity(items.len().div_ceil(LEAF).next_power_of_two() * 2 - 1);
        if !items.is_empty() {
            nodes.push(placeholder());
            build(&mut items, 0, &mut nodes, 0, &envelope);
        }
        Self { items, nodes }
    }

    fn bytes(&self) -> usize {
        self.items.capacity() * size_of::<T>() + self.nodes.capacity() * size_of::<Node>()
    }

    fn visit(
        &self,
        limit: &mut f64,
        cost: impl Fn(&Bounds) -> f64,
        mut test: impl FnMut(&T, &mut f64),
    ) {
        fn walk<T>(
            tree: &Tree<T>,
            id: usize,
            limit: &mut f64,
            cost: &impl Fn(&Bounds) -> f64,
            test: &mut impl FnMut(&T, &mut f64),
        ) {
            let node = &tree.nodes[id];
            let first = node.first as usize;
            if node.count != 0 {
                for item in &tree.items[first..first + node.count as usize] {
                    test(item, limit);
                }
            } else {
                let mut children = [first, first + 1].map(|i| (i, cost(&tree.nodes[i].bounds)));
                if children[0].1 > children[1].1 {
                    children.swap(0, 1);
                }
                for (child, d) in children {
                    if d <= *limit {
                        walk(tree, child, limit, cost, test);
                    }
                }
            }
        }
        if let Some(root) = self.nodes.first()
            && cost(&root.bounds) <= *limit
        {
            walk(self, 0, limit, &cost, &mut test);
        }
    }
}

pub(crate) struct Surface<'a> {
    pub mesh: &'a Mesh,
    tree: Tree<Triangle>,
}
impl<'a> Surface<'a> {
    pub fn new(mesh: &'a Mesh) -> Result<Self, String> {
        let triangles = mesh.triangulate()?;
        if triangles.is_empty() {
            return Err("mesh has no surface".into());
        }
        if mesh
            .positions()
            .iter()
            .flatten()
            .any(|x| x.abs() > COORDINATE_LIMIT)
        {
            return Err("surface coordinates exceed spatial query range".into());
        }
        let points = |t: &Triangle| t.indices.map(|i| mesh.positions()[i as usize]);
        for t in &triangles {
            if !squared(normal(points(t))).is_normal() {
                return Err(format!(
                    "face {} has zero or unrepresentable triangle area",
                    t.face
                ));
            }
        }
        Ok(Self {
            mesh,
            tree: Tree::new(triangles, |t| bounds(points(t)).unwrap()),
        })
    }
    pub fn bounds(&self) -> &Bounds {
        &self.tree.nodes[0].bounds
    }
    pub fn triangles(&self) -> &[Triangle] {
        &self.tree.items
    }
    pub fn points(&self, t: &Triangle) -> Tri {
        t.indices.map(|i| self.mesh.positions()[i as usize])
    }

    pub fn near(&self, b: &Bounds, limit: &mut f64, mut test: impl FnMut(Tri, &mut f64)) {
        self.tree.visit(
            limit,
            |node| box_distance_squared(node, b),
            |t, best| test(self.points(t), best),
        );
    }
    pub fn closest(&self, p: Point) -> (Point, Triangle) {
        let mut result = None;
        let mut limit = f64::MAX;
        self.tree.visit(
            &mut limit,
            |b| point_cost(p, b),
            |t, best| {
                let q = project(p, self.points(t));
                let d = squared(sub(p, q));
                if d < *best {
                    *best = d;
                    result = Some((q, *t));
                }
            },
        );
        // A nonempty surface and a finite query in range always have a nearest point.
        result.unwrap()
    }
    pub fn cast(&self, ray: &Ray, skip: Option<u32>, limit: &mut f64) -> Option<Triangle> {
        let mut result = None;
        self.tree.visit(
            limit,
            |b| ray.entry(b),
            |t, best| {
                if skip == Some(t.face) {
                    return;
                }
                if let Some(d) = ray.intersection(self.points(t))
                    && d < *best
                {
                    *best = d;
                    result = Some(*t);
                }
            },
        );
        result
    }
    pub fn crossings(&self, ray: &Ray, closed: &[bool], distances: &mut Vec<(f64, bool)>) -> bool {
        let mut limit = f64::MAX;
        distances.clear();
        self.tree.visit(
            &mut limit,
            |b| ray.entry(b),
            |t, _| {
                if closed[t.face as usize]
                    && let Some(d) = ray.intersection(self.points(t))
                {
                    distances.push((d, dot(normal(self.points(t)), ray.direction) > 0.));
                }
            },
        );
        distances.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        // Same-facing hits can share a triangulation edge. Opposite-facing
        // hits at the same depth can be a graze, so retry on another line.
        let mut ambiguous = false;
        distances.dedup_by(|a, b| {
            let same = (a.0 - b.0).abs() <= 32. * f64::EPSILON * a.0.abs().max(b.0.abs());
            ambiguous |= same && a.1 != b.1;
            same
        });
        !ambiguous && distances.len().is_multiple_of(2)
    }
}

fn point_cost(p: Point, b: &Bounds) -> f64 {
    squared(std::array::from_fn(|i| {
        (p[i] - b.max[i]).max(b.min[i] - p[i]).max(0.)
    }))
}

struct Part<'a> {
    name: &'a str,
    surface: Surface<'a>,
}

/// Immutable two-level index. Mesh positions and names stay with the caller.
pub struct RayScene<'a> {
    parts: Tree<Part<'a>>,
}

#[derive(Debug, Serialize)]
pub struct Hit<'a> {
    pub part: &'a str,
    pub face: u32,
    pub point: Point,
    pub distance: f64,
    pub normal: Point,
}
impl<'a> RayScene<'a> {
    pub fn build(parts: impl IntoIterator<Item = (&'a str, &'a Mesh)>) -> Result<Self, String> {
        let mut items = Vec::new();
        for (name, mesh) in parts {
            if mesh.face_count() == 0 {
                continue;
            }
            let surface = Surface::new(mesh).map_err(|e| format!("part '{name}': {e}"))?;
            items.push(Part { name, surface });
        }
        if items.len() > u32::MAX as usize {
            return Err("too many parts".into());
        }
        Ok(Self {
            parts: Tree::new(items, |p| {
                let b = p.surface.bounds();
                Bounds {
                    min: b.min,
                    max: b.max,
                }
            }),
        })
    }

    /// Reserved heap bytes of the index, excluding allocator overhead and borrowed inputs.
    pub fn index_bytes(&self) -> usize {
        self.parts.bytes()
            + self
                .parts
                .items
                .iter()
                .map(|p| p.surface.tree.bytes())
                .sum::<usize>()
    }

    pub fn cast_ray(&self, origin: Point, direction: Point) -> Result<Option<Hit<'a>>, String> {
        // Project using the original direction, but measure in scene units.
        let normalized = unit(direction)?;
        let mut ray = Ray::new(query_point(origin)?, direction);
        ray.direction = normalized;
        let mut result = None;
        let mut limit = f64::MAX;
        self.parts.visit(
            &mut limit,
            |b| ray.entry(b),
            |p, best| {
                if let Some(t) = p.surface.cast(&ray, None, best) {
                    result = Some((p.name, t.face, normal(p.surface.points(&t))));
                }
            },
        );
        result
            .map(|(part, face, n)| {
                Ok(Hit {
                    part,
                    face,
                    point: validate(ray.point(limit))?,
                    distance: limit,
                    normal: unit(n)?,
                })
            })
            .transpose()
    }

    pub fn closest_point(&self, point: Point) -> Result<Option<Hit<'a>>, String> {
        let point = query_point(point)?;
        let mut result = None;
        let mut limit = f64::MAX;
        self.parts.visit(
            &mut limit,
            |b| point_cost(point, b),
            |p, best| {
                if point_cost(point, p.surface.bounds()) > *best {
                    return;
                }
                let (q, t) = p.surface.closest(point);
                let d = squared(sub(point, q));
                if d < *best {
                    *best = d;
                    result = Some((p.name, t.face, q, normal(p.surface.points(&t))));
                }
            },
        );
        result
            .map(|(part, face, point, n)| {
                Ok(Hit {
                    part,
                    face,
                    point: validate(point)?,
                    distance: limit.sqrt(),
                    normal: unit(n)?,
                })
            })
            .transpose()
    }
}
fn query_point(p: Point) -> Result<Point, String> {
    if validate(p)?.into_iter().any(|x| x.abs() > COORDINATE_LIMIT) {
        return Err("point exceeds spatial query range".into());
    }
    Ok(p)
}
