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
        for face in &self.faces {
            sum += dot(sub(p(face[0]), origin), area_vector(face, p));
        }
        let mut volume = sum.abs() / 3.;
        // The combined power of two need not itself fit in a float.
        let mut exponent = exponents.iter().sum::<i32>();
        while exponent != 0 {
            let step = exponent.clamp(-LIMIT, LIMIT);
            volume *= 2_f64.powi(step);
            exponent -= step;
        }
        volume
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

pub(crate) fn cross([a, b, c]: Point, [x, y, z]: Point) -> Point {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}

pub(crate) fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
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

// Sum oriented area vectors before taking the norm, including for concave faces.
fn area_vector(face: &[u32], p: impl Fn(u32) -> Point) -> Point {
    let a = p(face[0]);
    let mut normal = [0.; 3];
    for pair in face[1..].windows(2) {
        let v = cross(sub(p(pair[0]), a), sub(p(pair[1]), a));
        for i in 0..3 {
            normal[i] += 0.5 * v[i];
        }
    }
    normal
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

    fn volume(&self) -> Option<f64> {
        let ids = self.closed_shells()?;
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

    pub fn measure(&self) -> Measurements {
        let mut area = 0.;
        for face in self.faces() {
            let [x, y, z] = area_vector(face, |i| self.positions()[i as usize]);
            area += x.hypot(y).hypot(z);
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
