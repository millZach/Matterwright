use crate::{
    Options, Pass, Rgb, Swatch,
    camera::*,
    focus::{Rays, polygon, range},
    render::View,
};
use mw_geom::{Mesh, Point, Triangle};
use mw_inspect::Hit;
use std::collections::BTreeSet;

pub const BOUNDARY: Rgb = [214, 75, 30];
pub const INK: Rgb = [39, 57, 72];
pub const GHOST: Rgb = [205, 214, 219];

pub struct Surface<'a> {
    mesh: &'a Mesh,
    edges: Vec<u8>,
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
                // Every face has at least three corners. A triangle-only
                // mesh already stores exactly the indices we need.
                triangles: if mesh.indices().len() == 3 * mesh.face_count() {
                    Vec::new()
                } else {
                    mesh.triangulate()?
                },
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

    // Stream original edges over the completed image, even when no ray
    // happened to hit the narrow polygon that owns an edge.
    pub fn lines(
        &self,
        frame: &Frame,
        name: &str,
        part: u32,
        rays: &Rays<'_>,
        view: &mut View,
    ) -> Result<(), String> {
        let count = rays
            .subset
            .map_or(self.mesh.face_count(), |s| s.source.len());
        for index in 0..count {
            let face = rays.subset.map_or(index as u32, |s| s.source[index]);
            let [start, end] = range(self.mesh, face);
            for i in start..end {
                let (color, radius) = match (self.edges[i / 4] >> corner_shift(i)) & 3 {
                    CREASE => (INK, 0.85),
                    OPEN => (BOUNDARY, 2.),
                    _ => continue,
                };
                let j = if i + 1 == end { start } else { i + 1 };
                let edge = [self.mesh.indices()[i], self.mesh.indices()[j]];
                let [a, b] = edge.map(|v| self.mesh.positions()[v as usize]);
                let Some(segment) = frame.segment(a, b, rays.focus) else {
                    continue;
                };
                let incident = |hit: &Hit<'_>| {
                    hit.part == name
                        && (hit.face == face || {
                            let other = polygon(self.mesh, hit.face);
                            edge.iter().all(|v| other.contains(v))
                        })
                };
                stroke(segment, radius, frame, |k, point| {
                    if view.samples[k].part != part
                        || matches!(view.colors[k], GHOST | BOUNDARY)
                        || view.colors[k] == color
                        || behind_surface(point, frame, view)
                    {
                        return Ok(());
                    }
                    // Compare depths on the edge ray itself. The destination
                    // may be several small faces away on a curved surface.
                    let [x, y, z] = point;
                    let (origin, dir) = frame.ray_at(x, y);
                    if let Some(hit) = rays.selected_hit(origin, dir)? {
                        // Only incident faces get a roundoff allowance. A
                        // distant eye must not make a real gap disappear.
                        let gap = z - hit.distance * dot(dir, frame.forward);
                        if gap > 32. * f64::EPSILON * z || (gap > 0. && !incident(&hit)) {
                            return Ok(());
                        }
                    }
                    view.colors[k] = color;
                    Ok(())
                })?;
            }
        }
        Ok(())
    }
}

// Cull only behind a continuous foreground face. Four nearer centers on
// different faces could straddle a gap or the far side of a steep sheet.
fn behind_surface([x, y, z]: Point, frame: &Frame, view: &View) -> bool {
    let [w, h] = frame.size;
    if x < 0. || y < 0. || x >= (w - 1) as f64 || y >= (h - 1) as f64 {
        return false;
    }
    let k = y as usize * w + x as usize;
    let first = view.samples[k];
    [k, k + 1, k + w, k + w + 1].into_iter().all(|i| {
        let s = view.samples[i];
        // Ray distance bounds axial depth from above, even in perspective.
        z - s.depth > 32. * f64::EPSILON * z
            && s.part == first.part
            && s.face == first.face
            && view.colors[i] != GHOST
    })
}

// Scan the long axis so work is proportional to length even for diagonals.
fn stroke(
    [a, b]: [Point; 2],
    radius: f64,
    frame: &Frame,
    mut paint: impl FnMut(usize, Point) -> Result<(), String>,
) -> Result<(), String> {
    let d = sub(b, a);
    let len2 = d[0] * d[0] + d[1] * d[1];
    let u = usize::from(d[1].abs() > d[0].abs());
    let v = 1 - u;
    let span = |min: f64, max: f64, size: usize| {
        min.ceil() as usize..=(max.floor() as usize).min(size - 1)
    };
    for i in span(
        a[u].min(b[u]) - radius,
        a[u].max(b[u]) + radius,
        frame.size[u],
    ) {
        let t = if d[u] == 0. {
            0.
        } else {
            ((i as f64 - a[u]) / d[u]).clamp(0., 1.)
        };
        let center = a[v] + t * d[v];
        let reach = radius * std::f64::consts::SQRT_2;
        for j in span(center - reach, center + reach, frame.size[v]) {
            let (du, dv) = (i as f64 - a[u], j as f64 - a[v]);
            let t = if len2 == 0. {
                f64::from(b[2] < a[2])
            } else {
                ((du * d[u] + dv * d[v]) / len2).clamp(0., 1.)
            };
            if (du - t * d[u]).powi(2) + (dv - t * d[v]).powi(2) > radius * radius {
                continue;
            }
            let z = if frame.perspective {
                // Reciprocal axial depth varies linearly on screen.
                1. / ((1. - t) / a[2] + t / b[2])
            } else {
                a[2] + t * d[2]
            };
            let [x, y] = if u == 0 { [i, j] } else { [j, i] };
            paint(y * frame.size[0] + x, [a[0] + t * d[0], a[1] + t * d[1], z])?;
        }
    }
    Ok(())
}

// Two bits per polygon corner, including on dense wireframe previews.
const CREASE: u8 = 1;
const OPEN: u8 = 2;

fn corner_shift(i: usize) -> usize {
    2 * (i % 4)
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

fn features(mesh: &Mesh, all: bool) -> Vec<u8> {
    let tagged: BTreeSet<_> = mesh
        .creases()
        .iter()
        .filter(|c| c.sharpness > 0.)
        .map(|c| {
            let [a, b] = c.edge;
            [a.min(b), a.max(b)]
        })
        .collect();
    let mut edges = vec![0; mesh.indices().len().div_ceil(4)];
    let threshold = 35_f64.to_radians().cos();
    // Drop the temporary sorted topology before building the ray index.
    for (edge, uses) in mesh.edge_topology().edges() {
        let kind = match uses {
            [_] => OPEN,
            [a, b]
                if !all
                    && !tagged.contains(&edge)
                    && dot(face_normal(mesh, a.face), face_normal(mesh, b.face)) >= threshold =>
            {
                continue;
            }
            _ => CREASE,
        };
        for u in uses {
            let k = polygon(mesh, u.face)
                .iter()
                .position(|&v| v == u.from)
                .unwrap();
            let i = mesh.face_offsets()[u.face as usize] as usize + k;
            edges[i / 4] |= kind << corner_shift(i);
        }
    }
    edges
}

struct Smooth {
    normals: Vec<Point>,
    triangles: Vec<Triangle>,
}

#[test]
fn smooth_triangles_use_original_corners_without_a_second_triangle_buffer() {
    let mesh = Mesh::from_faces(
        vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        &[vec![0, 1, 2], vec![0, 2, 3]],
    )
    .unwrap();
    let o = Options {
        pass: Pass::Normal,
        smooth: true,
        ..Options::default()
    };
    let surface = Surface::new(&mesh, &o, &[]).unwrap();
    let smooth = surface.smooth.unwrap();
    assert_eq!(smooth.triangles.capacity(), 0);
    let shared = Hit {
        part: "fold",
        face: 1,
        point: [0., 0.5, 0.],
        distance: 1.,
        normal: [1., 0., 0.],
    };
    let normal = smooth.interpolate(&mesh, &shared).unwrap();
    assert!(normal[0] > 0. && normal[0] == normal[2] && normal[1] == 0.);
}

impl Smooth {
    // RayScene identifies the original polygon. Find the containing triangle
    // only within that polygon, using mw-geom's own triangulation and order.
    fn interpolate(&self, mesh: &Mesh, hit: &Hit<'_>) -> Option<Point> {
        let [a, b] = range(mesh, hit.face);
        let direct;
        let triangles = if self.triangles.is_empty() {
            direct = [Triangle {
                indices: mesh.indices()[a..b].try_into().ok()?,
                face: hit.face,
            }];
            &direct[..]
        } else {
            let first = a - 2 * hit.face as usize;
            &self.triangles[first..first + (b - a - 2)]
        };
        let mut best = f64::INFINITY;
        let mut result = None;
        for t in triangles {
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
