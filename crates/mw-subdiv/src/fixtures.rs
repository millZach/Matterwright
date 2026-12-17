use super::subdivide;
use mw_geom::{Crease, Mesh, Point};
use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Deserialize)]
struct Fixture {
    blender: String,
    quality: u32,
    levels: i64,
    boundary: String,
    limit_surface: bool,
    cage: Geometry,
    result: Geometry,
}

#[derive(Deserialize)]
struct Geometry {
    vertices: Vec<Point>,
    faces: Vec<Vec<u32>>,
    creases: Vec<Weight>,
}

#[derive(Deserialize)]
struct Weight {
    edge: [u32; 2],
    sharpness: f64,
}

impl Geometry {
    fn mesh(self) -> Mesh {
        let mut offsets = vec![0];
        let mut indices = Vec::new();
        for face in self.faces {
            indices.extend(face);
            offsets.push(indices.len() as u32);
        }
        let creases = self
            .creases
            .into_iter()
            .map(|w| Crease {
                edge: w.edge,
                sharpness: w.sharpness,
            })
            .collect();
        Mesh::new(self.vertices, indices, offsets, Default::default(), creases).unwrap()
    }
}

fn distance(a: Point, b: Point) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn nearest(from: &Mesh, to: &Mesh) -> (f64, Vec<u32>) {
    let mut worst = 0_f64;
    let ids = from
        .positions()
        .iter()
        .map(|&p| {
            let (d, id) = to
                .positions()
                .iter()
                .enumerate()
                .map(|(i, &q)| (distance(p, q), i))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap();
            worst = worst.max(d);
            id as u32
        })
        .collect();
    (worst, ids)
}

// Rotate but never reverse a face, so this also checks winding.
fn faces(mesh: &Mesh, ids: &[u32]) -> Vec<[u32; 4]> {
    let mut result: Vec<_> = mesh
        .faces()
        .map(|face| {
            let quad: [u32; 4] = face.try_into().unwrap();
            let mut mapped = quad.map(|i| ids[i as usize]);
            let first = (0..4).min_by_key(|&i| mapped[i]).unwrap();
            mapped.rotate_left(first);
            mapped
        })
        .collect();
    result.sort_unstable();
    result
}

fn creases(mesh: &Mesh, ids: &[u32]) -> Vec<([u32; 2], f64)> {
    let mut result: Vec<_> = mesh
        .creases()
        .iter()
        .map(|c| {
            let mut edge = c.edge.map(|i| ids[i as usize]);
            edge.sort();
            (edge, c.sharpness)
        })
        .collect();
    result.sort_by_key(|c| c.0);
    result
}

#[test]
fn fractional_creases_cross_the_same_sharpness_threshold_as_blender() {
    // Blender 5.2 stores this weight as a float and maps it to exactly 3.
    let weight = 0.547722578048706;
    let crease = |v, sharpness| Weight {
        edge: [0, v],
        sharpness,
    };
    for third in [false, true] {
        let mut cube: Fixture =
            serde_json::from_str(include_str!("../fixtures/cube.json")).unwrap();
        cube.cage.creases = vec![crease(1, weight), crease(3, 0.5)];
        if third {
            cube.cage.creases.push(crease(4, 1.));
        }
        let cage = cube.cage.mesh();
        for (levels, limit, expected_z) in [(1, true, -0.921875), (3, false, -0.9722223)] {
            let output = subdivide(&cage, levels, "all", limit).unwrap();
            let z = output.positions()[0][2];
            assert!((z - expected_z).abs() < 5e-7, "{third} {limit}: {z}");
            assert_eq!(output.creases()[0].sharpness, weight);
        }
    }
}

#[test]
fn blender_surfaces() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    assert!(files.len() >= 14);
    let mut failures = Vec::new();
    for path in files {
        let name = path.file_stem().unwrap().to_str().unwrap();
        let f: Fixture = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(f.blender.starts_with("5.2") && f.quality == 3);
        let cage = f.cage.mesh();
        let bounds = cage.bounds();
        let expected = f.result.mesh();
        let actual = subdivide(&cage, f.levels, &f.boundary, f.limit_surface).unwrap();
        assert_eq!(actual.vertex_count(), expected.vertex_count(), "{name}");
        assert_eq!(actual.face_count(), expected.face_count(), "{name}");
        let (forward, ids) = nearest(&actual, &expected);
        let (reverse, _) = nearest(&expected, &actual);
        let error = forward.max(reverse) / distance(bounds.min, bounds.max);
        let identity: Vec<_> = (0..expected.vertex_count() as u32).collect();
        let topology = faces(&actual, &ids) == faces(&expected, &identity);
        let weights = creases(&actual, &ids) == creases(&expected, &identity);
        println!("{name:20} {error:.6e} faces={topology} creases={weights}");
        if error > 5e-7 || !topology || !weights {
            failures.push(path);
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}
