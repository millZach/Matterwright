use crate::{Mesh, Point};
use serde::Serialize;

#[derive(Debug, Serialize, PartialEq)]
pub struct Bounds {
    pub min: Point,
    pub max: Point,
}

impl Bounds {
    fn include(&mut self, p: Point) {
        for (i, x) in p.into_iter().enumerate() {
            self.min[i] = self.min[i].min(x);
            self.max[i] = self.max[i].max(x);
        }
    }

    fn overlaps(&self, other: &Self) -> bool {
        (0..3).all(|i| self.min[i] <= other.max[i] && other.min[i] <= self.max[i])
    }
}

struct Shell {
    origin: Point,
    bounds: Bounds,
    volume: f64,
}

fn total_volume(shells: &[Shell]) -> Option<f64> {
    let mut volume = 0.;
    for (i, shell) in shells.iter().enumerate() {
        // Overlapping bounds cannot distinguish a cavity from a separate solid.
        if shells[..i].iter().any(|s| s.bounds.overlaps(&shell.bounds)) {
            return None;
        }
        volume += shell.volume.abs();
    }
    (!shells.is_empty()).then_some(volume)
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Measurements {
    pub bounds: Bounds,
    pub vertex_count: usize,
    pub face_count: usize,
    pub surface_area: f64,
    pub volume: Option<f64>,
}

pub(crate) fn cross([a, b, c]: Point, [x, y, z]: Point) -> Point {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}

pub(crate) fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

impl Mesh {
    pub fn bounds(&self) -> Bounds {
        let first = self.positions()[0];
        let mut bounds = Bounds {
            min: first,
            max: first,
        };
        for &p in self.positions() {
            bounds.include(p);
        }
        bounds
    }

    pub fn vertex_count(&self) -> usize {
        self.positions().len()
    }

    pub fn face_count(&self) -> usize {
        self.face_offsets().len() - 1
    }

    // Each undirected edge must occur exactly twice in opposite directions.
    fn closed_shells(&self) -> Option<Vec<usize>> {
        fn root(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }

        let mut edges = Vec::with_capacity(self.indices().len());
        for (i, face) in self.faces().enumerate() {
            for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                edges.push((a, b, i as u32));
            }
        }
        edges.sort_unstable_by_key(|&(a, b, _)| (a.min(b), a.max(b)));
        let mut parent: Vec<_> = (0..self.face_count()).collect();
        for group in edges.chunk_by(|&(a, b, _), &(c, d, _)| (a, b) == (c, d) || (a, b) == (d, c)) {
            let &[(a, b, i), (c, d, j)] = group else {
                return None;
            };
            if a == b || a != d || b != c {
                return None;
            }
            let left = root(&mut parent, i as usize);
            let right = root(&mut parent, j as usize);
            parent[left.max(right)] = left.min(right);
        }
        // Parents precede their children, so one pass assigns dense shell indices.
        let mut count = 0;
        for i in 0..parent.len() {
            if parent[i] == i {
                parent[i] = count;
                count += 1;
            } else {
                parent[i] = parent[parent[i]];
            }
        }
        Some(parent)
    }

    pub fn measure(&self) -> Measurements {
        let mut area = 0.0;
        let shell_ids = self.closed_shells();
        let mut shells = Vec::new();
        let p = |index: u32| self.positions()[index as usize];
        for (i, face) in self.faces().enumerate() {
            // Sum oriented area vectors before taking the norm, including for concave faces.
            let a = p(face[0]);
            let mut normal = [0.; 3];
            for pair in face[1..].windows(2) {
                let v = cross(sub(p(pair[0]), a), sub(p(pair[1]), a));
                for i in 0..3 {
                    normal[i] += 0.5 * v[i];
                }
            }
            area += normal[0].hypot(normal[1]).hypot(normal[2]);
            if let Some(ids) = &shell_ids {
                let id = ids[i];
                if id == shells.len() {
                    shells.push(Shell {
                        origin: a,
                        bounds: Bounds { min: a, max: a },
                        volume: 0.,
                    });
                }
                let shell = &mut shells[id];
                for &index in face {
                    shell.bounds.include(p(index));
                }
                shell.volume += dot(sub(a, shell.origin), normal.map(|x| x / 3.));
            }
        }
        Measurements {
            bounds: self.bounds(),
            vertex_count: self.vertex_count(),
            face_count: self.face_count(),
            surface_area: area,
            volume: total_volume(&shells),
        }
    }
}
