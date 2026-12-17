use crate::{
    Options, Pass, Rgb, Swatch,
    camera::*,
    focus::{polygon, range},
};
use mw_geom::{Mesh, Point, Triangle};
use mw_inspect::Hit;
use std::collections::BTreeSet;

pub const BOUNDARY: Rgb = [214, 75, 30];
pub const INK: Rgb = [39, 57, 72];
pub const GHOST: Rgb = [205, 214, 219];

pub struct Surface<'a> {
    mesh: &'a Mesh,
    edges: Vec<Edge>,
    smooth: Option<Smooth>,
    groups: Vec<Rgb>,
}

impl<'a> Surface<'a> {
    pub fn new(mesh: &'a Mesh, o: &Options, legend: &[Swatch]) -> Result<Self, String> {
        let edges = if o.pass == Pass::Lines {
            features(mesh, o.all_edges)
        } else {
            Vec::new()
        };
        let smooth = if o.smooth && matches!(o.pass, Pass::Shaded | Pass::Lines | Pass::Normal) {
            Some(Smooth {
                normals: mesh.vertex_normals(),
                triangles: mesh.triangulate()?,
            })
        } else {
            None
        };
        let mut groups = Vec::new();
        if matches!(o.pass, Pass::Groups { .. }) {
            groups.resize(mesh.face_count(), [161, 169, 178]);
            for swatch in legend.iter().rev() {
                if let Some(faces) = mesh.face_groups().get(&swatch.name) {
                    for &face in faces {
                        groups[face as usize] = swatch.color;
                    }
                }
            }
        }
        Ok(Self {
            mesh,
            edges,
            smooth,
            groups,
        })
    }

    pub fn shade(&self, frame: &Frame, pass: &Pass, hit: &Hit<'_>, dir: Point) -> Rgb {
        if matches!(pass, Pass::Groups { .. }) {
            return self.groups[hit.face as usize];
        }
        if !self.edges.is_empty()
            && let Some(color) = self.line(frame, hit)
        {
            return color;
        }
        let n = match &self.smooth {
            Some(s) => s.interpolate(self.mesh, hit).unwrap_or(hit.normal),
            None => hit.normal,
        };
        if *pass == Pass::Normal {
            return n.map(|x| ((x + 1.) * 127.5).round() as u8);
        }
        let back = dot(hit.normal, dir) > 0.;
        let (normal, albedo) = if back {
            (mul(n, -1.), [228., 118., 152.])
        } else {
            (n, [208., 216., 223.])
        };
        let diffuse = (-0.48 * dot(normal, frame.right) + 0.64 * dot(normal, frame.up)
            - 0.60 * dot(normal, frame.forward))
        .max(0.);
        let lighting = 0.46 + 0.08 * dot(normal, frame.up) + 0.48 * diffuse;
        albedo.map(|x| (x * lighting).round() as u8)
    }

    // Only mark the visible side of a source polygon. Never expose a hidden
    // wire or one of the temporary diagonals introduced by triangulation.
    fn line(&self, frame: &Frame, hit: &Hit<'_>) -> Option<Rgb> {
        let [start, end] = range(self.mesh, hit.face);
        let p = frame.project(hit.point)?;
        let mut color = None;
        for i in start..end {
            let radius = match self.edges[i] {
                Edge::None => continue,
                Edge::Crease => 0.85,
                Edge::Boundary => 2.,
            };
            let j = if i + 1 == end { start } else { i + 1 };
            let project =
                |k: usize| frame.project(self.mesh.positions()[self.mesh.indices()[k] as usize]);
            let (Some(a), Some(b)) = (project(i), project(j)) else {
                continue;
            };
            let [x, y] = [b[0] - a[0], b[1] - a[1]];
            let [dx, dy] = [p[0] - a[0], p[1] - a[1]];
            let t = ((dx * x + dy * y) / (x * x + y * y)).clamp(0., 1.);
            if (dx - t * x).powi(2) + (dy - t * y).powi(2) <= radius * radius {
                if matches!(self.edges[i], Edge::Boundary) {
                    return Some(BOUNDARY);
                }
                color = Some(INK);
            }
        }
        color
    }
}

#[derive(Clone, Copy)]
enum Edge {
    None,
    Crease,
    Boundary,
}

fn face_normal(mesh: &Mesh, id: u32) -> Point {
    let face = polygon(mesh, id);
    let a = mesh.positions()[face[0] as usize];
    let offset = |i: u32| sub(mesh.positions()[i as usize], a);
    let n = face[1..]
        .windows(2)
        .fold([0.; 3], |n, w| add(n, cross(offset(w[0]), offset(w[1]))));
    unit(n).unwrap_or_default()
}

fn features(mesh: &Mesh, all: bool) -> Vec<Edge> {
    let tagged: BTreeSet<_> = mesh
        .creases()
        .iter()
        .filter(|c| c.sharpness > 0.)
        .map(|c| {
            let [a, b] = c.edge;
            [a.min(b), a.max(b)]
        })
        .collect();
    let mut edges = vec![Edge::None; mesh.indices().len()];
    let threshold = 35_f64.to_radians().cos();
    // Keep a byte per corner. The temporary sorted topology drops before
    // building the substantially larger ray index.
    for (edge, uses) in mesh.edge_topology().edges() {
        let kind = match uses {
            [_] => Edge::Boundary,
            [a, b]
                if !all
                    && !tagged.contains(&edge)
                    && dot(face_normal(mesh, a.face), face_normal(mesh, b.face)) >= threshold =>
            {
                continue;
            }
            _ => Edge::Crease,
        };
        for u in uses {
            let k = polygon(mesh, u.face)
                .iter()
                .position(|&v| v == u.from)
                .unwrap();
            edges[mesh.face_offsets()[u.face as usize] as usize + k] = kind;
        }
    }
    edges
}

struct Smooth {
    normals: Vec<Point>,
    triangles: Vec<Triangle>,
}

impl Smooth {
    // RayScene identifies the original polygon. Find the containing triangle
    // only within that polygon, using mw-geom's own triangulation and order.
    fn interpolate(&self, mesh: &Mesh, hit: &Hit<'_>) -> Option<Point> {
        let [a, b] = range(mesh, hit.face);
        let first = a - 2 * hit.face as usize;
        let mut best = f64::INFINITY;
        let mut result = None;
        for t in &self.triangles[first..first + (b - a - 2)] {
            let [p, q, r] = t.indices.map(|i| mesh.positions()[i as usize]);
            let (u, v, w) = (sub(q, p), sub(r, p), sub(hit.point, p));
            let n = cross(u, v);
            let norm2 = dot(n, n);
            let y = dot(cross(w, v), n) / norm2;
            let z = dot(cross(u, w), n) / norm2;
            let x = 1. - y - z;
            let distance = dot(n, w).abs() / norm2.sqrt();
            if x.min(y).min(z) >= -1e-8 && distance < best {
                let [i, j, k] = t.indices.map(|i| self.normals[i as usize]);
                result = unit(add(mul(i, x), add(mul(j, y), mul(k, z))));
                best = distance;
            }
        }
        result
    }
}
