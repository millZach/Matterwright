use super::{register, subdivide};
use mw_core::{Artifact, CacheSource, Recipe, Registry, Session};
use mw_geom::Mesh;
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
