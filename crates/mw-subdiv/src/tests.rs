use super::{register, subdivide};
use mw_core::{Artifact, CacheSource, Recipe, Registry, Session};
use mw_geom::{Crease, Mesh};
use serde_json::json;
use std::{fs, time::Instant};

fn with_session(test: impl FnOnce(&mut Session<Mesh>)) {
    let mut registry = Registry::default();
    mw_geom::register(&mut registry).unwrap();
    register(&mut registry).unwrap();
    let path = std::env::temp_dir().join(format!(
        "mw-subdiv-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir(&path).unwrap();
    test(&mut Session::open(&path, registry, 0).unwrap());
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn session_cube_and_errors() {
    with_session(|session| {
        let recipe = |params| -> Recipe {
            serde_json::from_value(json!({
                "nodes":{"base":{"op":"box"}, "smooth":{"op":"subdivide","inputs":["base"],"params":params}},
                "outputs":{"body":"smooth"}
            })).unwrap()
        };
        let scene = session.prepare(recipe(json!({}))).unwrap();
        let cube = session.evaluate(&scene, "body").unwrap();
        assert_eq!((cube.vertex_count(), cube.face_count()), (26, 24));
        assert!((cube.positions()[0][0] + 0.25).abs() < 1e-12);
        let id = session.save_revision(&scene, None).unwrap();
        let restored = session.reopen(id).unwrap();
        assert_eq!(session.evaluate(&restored, "body").unwrap(), cube);
        assert_eq!(session.stats().operations[0].source, CacheSource::Disk);

        assert!(
            session
                .prepare(recipe(json!({"levels":1.5})))
                .unwrap_err()
                .message
                .contains("Integer")
        );
        for (params, reason) in [
            (json!({"levels":0}), "levels"),
            (json!({"levels":i64::MAX}), "levels"),
            (json!({"levels":10}), "128 MiB"),
            (json!({"boundary":"wrap"}), "preserve_corners"),
        ] {
            let scene = session.prepare(recipe(params)).unwrap();
            let error = session.evaluate(&scene, "body").unwrap_err();
            assert_eq!(error.name, "smooth");
            assert!(error.message.contains(reason), "{error}");
        }
    })
}

#[test]
fn groups_follow_each_polygon_and_keep_their_overlap() {
    let cage = Mesh::new(
        vec![
            [0., 0., 0.],
            [2., 0., 0.],
            [0., 2., 0.],
            [5., 0., 1.],
            [7., 0., 1.],
            [7., 2., 1.],
            [5., 2., 1.],
        ],
        vec![0, 1, 2, 3, 4, 5, 6],
        vec![0, 3, 7],
        [("panel".into(), vec![1]), ("both".into(), vec![0, 1])].into(),
        vec![],
    )
    .unwrap();
    let output = subdivide(&cage, 2, "preserve_corners", false).unwrap();
    assert_eq!(output.face_groups()["both"], (0..28).collect::<Vec<_>>());
    assert_eq!(output.face_groups()["panel"], (12..28).collect::<Vec<_>>());
    for (f, quad) in output.faces().enumerate() {
        for &v in quad {
            assert_eq!(
                output.positions()[v as usize][2],
                if f < 12 { 0. } else { 1. }
            );
        }
    }
    assert!(output.positions().contains(&[7., 2., 1.]));
}

#[test]
fn two_creases_at_a_valence_two_corner_match_blender() {
    // Blender 5.2, level 1, smooth boundaries. Check the junction and a
    // neighboring vertex touched by only one crease.
    for (weight, finite, limit) in [(1., 0., 0.), (0.25, 0.375, 0.8828125), (0., 1., 1.3125)] {
        let cage = Mesh::new(
            vec![[0., 0., 0.], [8., 0., 0.], [8., 8., 0.], [0., 8., 0.]],
            vec![0, 1, 2, 3],
            vec![0, 4],
            Default::default(),
            vec![
                Crease {
                    edge: [0, 1],
                    sharpness: 1.,
                },
                Crease {
                    edge: [0, 3],
                    sharpness: weight,
                },
            ],
        )
        .unwrap();
        for (on_limit, expected, neighbor) in [(true, limit, 1.3125), (false, finite, 1.)] {
            let output = subdivide(&cage, 1, "all", on_limit).unwrap();
            for &x in &output.positions()[0][..2] {
                assert!((x - expected).abs() < 1e-6, "{weight} {on_limit}: {x}");
            }
            assert!((output.positions()[1][1] - neighbor).abs() < 1e-6);
            let pinned = subdivide(&cage, 1, "preserve_corners", on_limit).unwrap();
            assert!(pinned.positions()[0].iter().all(|x| x.abs() < 1e-6));
        }
    }
}

#[test]
fn translated_planes_stay_flat_per_shell() {
    let h = 2_f64.powi(52);
    let cage = Mesh::from_faces(
        vec![
            [0., 0., h],
            [1., 0., h],
            [1., 1., h],
            [0., 1., h],
            [0., 0., f64::MAX],
            [1., 0., f64::MAX],
            [0., 1., f64::MAX],
        ],
        &[vec![0, 1, 2, 3], vec![4, 5, 6]],
    )
    .unwrap();
    for limit in [true, false] {
        let output = subdivide(&cage, 1, "all", limit).unwrap();
        for (f, quad) in output.faces().enumerate() {
            for &v in quad {
                assert_eq!(
                    output.positions()[v as usize][2],
                    if f < 4 { h } else { f64::MAX }
                );
            }
        }
    }
}

#[test]
fn extreme_heights_survive_subdivision() {
    let surface = |height: f64, limit| {
        let mut points: Vec<_> = (0..11)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / 11.;
                [a.cos(), a.sin(), height]
            })
            .collect();
        points.push([2., 1., -height]);
        let cage = Mesh::from_faces(points, &[(0..11).collect(), vec![1, 0, 11]]).unwrap();
        subdivide(&cage, 1, "all", limit).unwrap()
    };
    for limit in [false, true] {
        let unit = surface(1., limit);
        for height in [f64::MAX, 1.75e308] {
            let scaled = surface(height, limit);
            for (p, q) in scaled.positions().iter().zip(unit.positions()) {
                assert!((p[2] / height - q[2]).abs() < 1e-14);
            }
        }
    }
    // The 11-gon face point averages eleven identical heights.
    let tiny = f64::from_bits(4);
    assert_eq!(surface(tiny, false).positions()[25][2], tiny);
}

#[test]
fn a_distant_vertex_does_not_collapse_a_short_boundary_edge() {
    let cage = Mesh::from_faces(
        vec![
            [1., 0., 0.],
            [2., 0., 0.],
            [2_f64.powi(58), 1., 0.],
            [1., 1., 0.],
        ],
        &[vec![0, 1, 2, 3]],
    )
    .unwrap();
    for limit in [false, true] {
        let output = subdivide(&cage, 1, "preserve_corners", limit).unwrap();
        for (i, x) in [(0, 1.), (1, 2.), (4, 1.5)] {
            let actual = output.positions()[i][0];
            assert!((actual - x).abs() < 1e-14, "{limit} {i}: {actual}");
        }
    }
    let smooth = subdivide(&cage, 1, "all", false).unwrap();
    assert_eq!(smooth.positions()[4][0], 1.5);
}

#[test]
fn repeated_creases_only_charge_for_positive_child_edges() {
    for sharpness in [0., 0.5] {
        let cage = Mesh::new(
            vec![[0., 0., 0.], [8., 0., 0.], [0., 16., 0.]],
            vec![0, 1, 2],
            vec![0, 3],
            Default::default(),
            vec![
                Crease {
                    edge: [0, 1],
                    sharpness
                };
                6144
            ],
        )
        .unwrap();
        let count = usize::from(sharpness > 0.);
        let tags = super::grid::build(&cage, 1).unwrap().tags;
        assert_eq!(tags.pairs.len(), count);
        assert_eq!(tags.weights.len(), count);
        let output = subdivide(&cage, 10, "all", true).unwrap();
        assert_eq!(output.creases().len(), 1024 * count);
    }
}

#[test]
fn native_declaration_has_a_safety_comment() {
    let (before, _) = include_str!("native.rs")
        .split_once("unsafe extern")
        .unwrap();
    assert!(
        before
            .lines()
            .rev()
            .take_while(|line| line.starts_with("//"))
            .any(|line| line.starts_with("// SAFETY:"))
    );
}

#[test]
fn rejects_invalid_cages_and_unindexable_outputs() {
    let cage = |faces: &[Vec<u32>]| Mesh::from_faces(vec![[0.; 3]; 5], faces).unwrap();
    for (faces, reason) in [
        (vec![vec![0, 1, 0, 2, 3, 4]], "repeats vertex"),
        (vec![vec![0, 1, 2], vec![0, 1, 3, 4]], "wound edge"),
        (vec![vec![0, 1, 2], vec![0, 3, 4]], "non-manifold vertex"),
    ] {
        let error = subdivide(&cage(&faces), 1, "all", true).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
    // Even the repeated faces cannot reach the topology builder.
    let huge = cage(&vec![vec![0, 1, 2, 3]; 1024]);
    assert!(
        subdivide(&huge, 10, "all", true)
            .unwrap_err()
            .contains("32-bit")
    );
}

#[test]
#[ignore = "release measurement, run alone to isolate peak working set"]
fn two_million_quads_limit() {
    measure_grid(true);
}

#[test]
#[ignore = "release measurement, run alone to isolate peak working set"]
fn two_million_quads_control() {
    measure_grid(false);
}

fn measure_grid(limit: bool) {
    with_session(|session| {
        let points = (0..=40)
            .flat_map(|y| (0..=50).map(move |x| [x as f64, y as f64, (x * y) as f64 / 200.]))
            .collect();
        let faces: Vec<_> = (0..40)
            .flat_map(|y| {
                (0..50).map(move |x| {
                    let i = y * 51 + x;
                    vec![i, i + 1, i + 52, i + 51]
                })
            })
            .collect();
        let cage = Mesh::from_faces(points, &faces).unwrap();
        drop(faces);
        let start = Instant::now();
        let result = subdivide(&cage, 5, "all", limit).unwrap();
        let elapsed = start.elapsed();
        let peak = session.stats().peak_memory_bytes.unwrap();
        assert_eq!(result.face_count(), 2_048_000);
        assert_eq!(result.vertex_count(), 1_601 * 1_281);
        println!(
            "input={} output={} peak={peak} bytes elapsed={elapsed:?}",
            cage.byte_size(),
            result.byte_size()
        );
    })
}
