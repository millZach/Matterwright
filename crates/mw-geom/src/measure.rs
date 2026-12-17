use crate::{
    Mesh, Point, exact,
    math::{area_sum, cross, dot, length, scale_by, sub},
};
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

struct Shell<'a> {
    bounds: Bounds,
    faces: Vec<&'a [u32]>,
}

impl Shell<'_> {
    // Fans to a common point cover the solid. They may overestimate a concave
    // shell, so require a proven gap for every pair, including interior regions.
    fn tetrahedra(&self, positions: &[Point]) -> impl Iterator<Item = [Point; 4]> + Clone {
        let p = move |index: u32| positions[index as usize];
        let mut center = [0.; 3];
        let count = self.faces.iter().map(|f| f.len()).sum::<usize>() as f64;
        for &index in self.faces.iter().copied().flatten() {
            for (x, v) in center.iter_mut().zip(p(index)) {
                *x += v / count;
            }
        }
        self.faces.iter().flat_map(move |face| {
            face[1..]
                .windows(2)
                .map(move |pair| [center, p(face[0]), p(pair[0]), p(pair[1])])
        })
    }

    fn separated(&self, other: &Self, positions: &[Point]) -> bool {
        let right = other.tetrahedra(positions);
        self.tetrahedra(positions)
            .all(|a| right.clone().all(|b| tetrahedra_separated(a, b)))
    }

    fn volume(&self, positions: &[Point]) -> f64 {
        // Balance each axis before the cross products. A face area can underflow
        // even when the volume it contributes is representable.
        const LIMIT: i32 = 1 - f64::MIN_EXP;
        let exponents: [i32; 3] = std::array::from_fn(|i| {
            let max = self.bounds.min[i].abs().max(self.bounds.max[i].abs());
            (max.log2() as i32).clamp(-LIMIT, LIMIT)
        });
        let scale = exponents.map(|e| 2_f64.powi(-e));
        let p = |index: u32| std::array::from_fn(|i| positions[index as usize][i] * scale[i]);
        let origin = p(self.faces[0][0]);
        let mut sum = 0.;
        let mut magnitude = 0.;
        for face in &self.faces {
            let offset = sub(p(face[0]), origin);
            let (area, products) = area_sum(face, p);
            sum += dot(offset, area);
            magnitude += dot(offset.map(f64::abs), products);
        }
        if sum.abs() <= f64::EPSILON.sqrt() * magnitude || !sum.is_normal() {
            return exact::volume(&self.faces, positions);
        }
        scale_by(sum.abs() / 3., exponents.iter().sum())
    }
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Measurements {
    pub bounds: Bounds,
    pub vertex_count: usize,
    pub face_count: usize,
    pub surface_area: f64,
    pub volume: Option<f64>,
}

// Separating axes for two tetrahedra are face normals or crosses of skew edges.
fn tetrahedra_separated(a: [Point; 4], b: [Point; 4]) -> bool {
    let gap = |axis: Point| {
        let project = |points: &[Point; 4]| {
            let mut min = f64::INFINITY;
            let mut max = f64::NEG_INFINITY;
            for &p in points {
                let v = sub(p, a[0]);
                let x = dot(v, axis);
                // Widen the interval for rounding in the difference and dot product.
                let magnitude = dot(v.map(f64::abs), axis.map(f64::abs));
                let error = 8. * f64::EPSILON * magnitude.max(f64::MIN_POSITIVE);
                if !x.is_finite() || !error.is_finite() {
                    return (f64::NEG_INFINITY, f64::INFINITY);
                }
                min = min.min(x - error);
                max = max.max(x + error);
            }
            (min, max)
        };
        let (low_a, high_a) = project(&a);
        let (low_b, high_b) = project(&b);
        high_a < low_b || high_b < low_a
    };
    for p in [&a, &b] {
        for [i, j, k] in [[1, 2, 3], [0, 1, 2], [0, 1, 3], [0, 2, 3]] {
            if gap(cross(sub(p[j], p[i]), sub(p[k], p[i]))) {
                return true;
            }
        }
    }
    let edges = |p: &[Point; 4]| {
        [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]].map(|[i, j]| sub(p[i], p[j]))
    };
    let right = edges(&b);
    edges(&a)
        .into_iter()
        .any(|u| right.iter().any(|&v| gap(cross(u, v))))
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

    fn volume(&self) -> Option<f64> {
        let ids = {
            let edges = self.edge_topology();
            if !edges.is_closed() {
                return None;
            }
            edges.connected_shells()
        };
        let p = |index: u32| self.positions()[index as usize];
        let mut shells = Vec::new();
        for (id, face) in ids.into_iter().zip(self.faces()) {
            if id == shells.len() {
                let a = p(face[0]);
                shells.push(Shell {
                    bounds: Bounds { min: a, max: a },
                    faces: Vec::new(),
                });
            }
            let shell = &mut shells[id];
            shell.faces.push(face);
            for &index in face {
                shell.bounds.include(p(index));
            }
        }
        let mut volume = 0.;
        for (i, shell) in shells.iter().enumerate() {
            for other in &shells[..i] {
                if shell.bounds.overlaps(&other.bounds) && !shell.separated(other, self.positions())
                {
                    return None;
                }
            }
            volume += shell.volume(self.positions());
        }
        (!shells.is_empty()).then_some(volume)
    }

    // `run` caches these results in mw-core's store. Change its format tag if any result can change.
    pub fn measure(&self) -> Measurements {
        let mut area = 0.;
        for face in self.faces() {
            let (vector, exponent) = self.face_area_vector(face);
            area += scale_by(length(vector), exponent);
        }
        Measurements {
            bounds: self.bounds(),
            vertex_count: self.vertex_count(),
            face_count: self.face_count(),
            surface_area: area,
            volume: self.volume(),
        }
    }
}
