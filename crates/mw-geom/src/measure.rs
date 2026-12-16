use crate::{Mesh, Point};
use serde::Serialize;

#[derive(Debug, Serialize, PartialEq)]
pub struct Bounds {
    pub min: Point,
    pub max: Point,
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
        let mut min = self.positions()[0];
        let mut max = min;
        for p in self.positions() {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        Bounds { min, max }
    }

    pub fn vertex_count(&self) -> usize {
        self.positions().len()
    }

    pub fn face_count(&self) -> usize {
        self.face_offsets().len() - 1
    }

    // Each undirected edge must occur exactly twice in opposite directions.
    fn closed(&self) -> bool {
        let mut edges = Vec::with_capacity(self.indices().len());
        for face in self.faces() {
            for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                edges.push((a, b));
            }
        }
        edges.sort_unstable_by_key(|&(a, b)| (a.min(b), a.max(b)));
        !edges.is_empty()
            && edges
                .chunk_by(|&(a, b), &(c, d)| (a, b) == (c, d) || (a, b) == (d, c))
                .all(|group| matches!(group, [(a,b),(c,d)] if a != b && a == d && b == c))
    }

    pub fn measure(&self) -> Measurements {
        let mut area = 0.0;
        let mut volume6 = 0.0;
        let p = |index: u32| self.positions()[index as usize];
        let origin = self.positions()[0];
        for face in self.faces() {
            // Sum oriented area vectors before taking the norm, including for concave faces.
            let a = p(face[0]);
            let mut normal = [0.; 3];
            for pair in face[1..].windows(2) {
                let v = cross(sub(p(pair[0]), a), sub(p(pair[1]), a));
                for i in 0..3 {
                    normal[i] += v[i];
                }
            }
            area += 0.5 * dot(normal, normal).sqrt();
            volume6 += dot(sub(a, origin), normal);
        }
        Measurements {
            bounds: self.bounds(),
            vertex_count: self.vertex_count(),
            face_count: self.face_count(),
            surface_area: area,
            volume: self.closed().then_some(volume6.abs() / 6.0),
        }
    }
}
