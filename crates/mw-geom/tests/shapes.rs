use mw_core::{Operation, Recipe, Registry, Session};
use mw_geom::{Crease, Mesh, MeshBuilder, Point};
use serde_json::{Value, json};
use std::{
    f64::consts::TAU,
    fs,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[path = "shapes/faces.rs"]
mod faces;
#[path = "shapes/net.rs"]
mod net;

// A quad and a narrow triangle with independent groups, sharing a crease.
// The last point welds across a cell boundary to the first.
fn tagged() -> Mesh {
    Mesh::new(
        vec![
            [0., 0., 0.],
            [2., 0., 0.],
            [2., 1., 0.],
            [0., 1., 0.],
            [-0.01, 0., 0.],
        ],
        vec![0, 1, 2, 3, 3, 4, 0],
        vec![0, 4, 7],
        [("patch".into(), vec![0, 1]), ("lip".into(), vec![1])].into(),
        vec![
            Crease {
                edge: [0, 3],
                sharpness: 0.75,
            },
            Crease {
                edge: [0, 4],
                sharpness: 1.,
            },
        ],
    )
    .unwrap()
}

// Exercise the same binding, defaults and ordered input paths used by the CLI.
fn evaluate(nodes: Value) -> Result<Arc<Mesh>, String> {
    evaluate_with_tagged(nodes, |_, _| Ok(tagged()))
}

fn evaluate_with_tagged(
    nodes: Value,
    fixture: mw_core::Evaluate<Mesh>,
) -> Result<Arc<Mesh>, String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "mw-geom-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&path).unwrap();
    let mut registry = Registry::default();
    mw_geom::register(&mut registry).unwrap();
    registry
        .register(Operation {
            name: "tagged",
            version: 1,
            description: "test",
            params: vec![],
            inputs: &[],
            repeat_last: false,
            output: "mesh",
            evaluate: fixture,
        })
        .unwrap();
    let mut session = Session::open(&path, registry, 0).unwrap();
    let recipe: Recipe =
        serde_json::from_value(json!({"nodes":nodes,"outputs":{"result":"out"}})).unwrap();
    let result = session
        .prepare(recipe)
        .and_then(|scene| session.evaluate(&scene, "result"));
    fs::remove_dir_all(path).unwrap();
    result.map_err(|e| e.to_string())
}

fn make(op: &str, params: Value) -> Arc<Mesh> {
    evaluate(json!({"out":{"op":op,"params":params}})).unwrap()
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-10 * expected.abs().max(1.),
        "{actual} != {expected}"
    );
}

fn close_point(a: Point, b: Point) {
    for (x, y) in a.into_iter().zip(b) {
        close(x, y);
    }
}

fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

// Volume measurements use absolute values, so check the sign independently.
fn solid(m: &Mesh) -> f64 {
    let vol = m.measure().volume.unwrap();
    assert!(vol > 0.);
    assert!(m.edge_topology().is_closed());
    let mut signed = 0.;
    for t in m.triangulate().unwrap() {
        let [a, b, c] = t.indices.map(|i| m.positions()[i as usize]);
        for (i, x) in a.into_iter().enumerate() {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            signed += x * (b[j] * c[k] - b[k] * c[j]);
        }
    }
    assert!(signed > 0.);
    vol
}

fn regions(m: &Mesh, names: &[&str]) {
    assert_eq!(m.face_groups().len(), names.len());
    let mut faces: Vec<_> = names
        .iter()
        .flat_map(|&key| m.face_groups()[key].iter().copied())
        .collect();
    faces.sort_unstable();
    assert_eq!(faces, (0..m.face_count() as u32).collect::<Vec<_>>());
}

fn ends(m: &Mesh, start: Point, end: Point) {
    regions(m, &["start", "side", "end"]);
    let normals = m.face_normals();
    for (name, expected) in [("start", start), ("end", end)] {
        let &[i] = m.face_groups()[name].as_slice() else {
            panic!("expected a single {name} cap")
        };
        close_point(normals[i as usize], expected);
    }
}

#[test]
fn box_and_grid_expose_oriented_faces() {
    let cube = make("box", json!({}));
    assert_eq!(solid(&cube), 1.);
    let names = ["x_min", "x_max", "y_min", "y_max", "z_min", "z_max"];
    regions(&cube, &names);
    for (i, name) in names.into_iter().enumerate() {
        let mut expected = [0.; 3];
        expected[i / 2] = if i % 2 == 0 { -1. } else { 1. };
        assert_eq!(
            cube.face_normals()[cube.face_groups()[name][0] as usize],
            expected
        );
    }

    let grid = make(
        "grid",
        json!({"width":4,"depth":6,"x_divisions":2,"y_divisions":3}),
    );
    regions(&grid, &["surface"]);
    assert_eq!(grid.measure().volume, None);
    assert_eq!(grid.measure().surface_area, 24.);
    assert_eq!(grid.face_normals(), vec![[0., 0., 1.]; 6]);
    let edges = grid.edge_topology();
    assert_eq!(
        edges.boundary_loops().unwrap(),
        [vec![0, 1, 2, 5, 8, 11, 10, 9, 6, 3]]
    );
    assert_eq!(edges.edges().filter(|(_, uses)| uses.len() == 2).count(), 7);
    assert_eq!(edges.connected_shells(), [0; 6]);
}

#[test]
fn prisms_cones_and_frusta_match_polygonal_volumes() {
    let n = 13;
    let base = 0.5 * n as f64 * (TAU / n as f64).sin();
    for (a, b) in [(2., 2.), (2., 0.), (0., 2.), (2., 1.)] {
        let m = make(
            "cylinder",
            json!({"bottom_radius":a,"top_radius":b,"segments":n,"height":3}),
        );
        close(solid(&m), base * (a * a + a * b + b * b));
        regions(&m, &["side", "start", "end"]);
        assert_eq!(m.face_groups()["side"].len(), n);
        for (name, r, sign) in [("start", a, -1.), ("end", b, 1.)] {
            assert_eq!(m.face_groups()[name].len(), usize::from(r > 0.));
            for &i in &m.face_groups()[name] {
                assert_eq!(m.face_normals()[i as usize], [0., 0., sign]);
            }
        }
        assert_eq!(m.bounds().min[2], -1.5);
    }
    let tube = make("cylinder", json!({"caps":false}));
    assert_eq!(tube.measure().volume, None);
    assert_eq!(tube.edge_topology().boundary_loops().unwrap().len(), 2);
    assert!(tube.face_groups()["start"].is_empty() && tube.face_groups()["end"].is_empty());
}

#[test]
fn sphere_poles_and_torus_bands_are_outward() {
    let ball = make("sphere", json!({"segments":9,"rings":6}));
    solid(&ball);
    regions(&ball, &["south", "side", "north"]);
    let faces: Vec<_> = ball.faces().collect();
    for (region, sign) in [("south", -1.), ("side", 0.), ("north", 1.)] {
        for &id in &ball.face_groups()[region] {
            let face = faces[id as usize];
            assert_eq!(face.len(), if sign == 0. { 4 } else { 3 });
            assert_eq!(
                face.iter()
                    .any(|&i| ball.positions()[i as usize][2].abs() == 1.),
                sign != 0.
            );
            if sign != 0. {
                assert!(ball.face_normals()[id as usize][2] * sign > 0.);
            }
        }
    }
    let ring = make(
        "torus",
        json!({"major_radius":3,"minor_radius":0.5,"major_segments":17,"minor_segments":7}),
    );
    regions(&ring, &["surface"]);
    assert!(ring.faces().all(|face| face.len() == 4));
    let section = 7. * 0.5 * 0.5 * 0.5 * (TAU / 7.).sin();
    close(solid(&ring), section * 17. * 3. * (TAU / 17.).sin());
    assert!(ring.face_normals()[0][0] > 0.);
}

#[test]
fn revolve_collapses_poles_and_caps_only_closed_partial_turns() {
    // Clockwise input, including an edge on the axis.
    let contour = json!([[0, 0, 0], [0, 0, 3], [2, 0, 3], [2, 0, 0]]);
    let full = make(
        "revolve",
        json!({"profile":contour,"closed":true,"segments":12}),
    );
    close(solid(&full), 36.);
    assert_eq!(full.vertex_count(), 26);
    assert_eq!(full.face_count(), 36);
    assert!(full.face_normals().iter().all(|n| *n != [0.; 3]));
    assert_eq!(full.face_groups()["side"].len(), 36);
    assert!(full.face_groups()["start"].is_empty() && full.face_groups()["end"].is_empty());
    let quarter = make(
        "revolve",
        json!({"profile":contour,"closed":true,"angle":90,"segments":3}),
    );
    close(solid(&quarter), 9.);
    ends(&quarter, [0., -1., 0.], [-1., 0., 0.]);
    let open = make(
        "revolve",
        json!({"profile":[[1,0,0],[2,0,1],[1,0,2]],"angle":180}),
    );
    assert_eq!(open.measure().volume, None);
    assert_eq!(open.edge_topology().boundary_loops().unwrap().len(), 1);
    let annulus = make(
        "revolve",
        json!({"profile":[[1,0,0],[3,0,0],[3,0,1],[1,0,1],[1,0,0]],"segments":8}),
    );
    close(solid(&annulus), 4. * (TAU / 8.).sin() * 8.);
}

#[test]
fn concave_caps_preserve_area_winding_and_source_faces() {
    let l = vec![
        [0., 0., 0.],
        [0., 3., 0.],
        [1., 3., 0.],
        [1., 1., 0.],
        [4., 1., 0.],
        [4., 0., 0.],
    ];
    let star = (0..10)
        .map(|i| {
            let r = if i % 2 == 0 { 2. } else { 1. };
            let (s, c) = (TAU * i as f64 / 10.).sin_cos();
            [r * c, r * s, 0.]
        })
        .collect();
    for (profile, area) in [(l, 6.), (star, 10. * (TAU / 10.).sin())] {
        let params = json!({"profile":profile,"height":2});
        let mesh = make("extrude", params.clone());
        let perimeter: f64 = profile
            .iter()
            .zip(profile.iter().cycle().skip(1))
            .map(|(&a, &b)| distance(a, b))
            .sum();
        ends(&mesh, [0., 0., -1.], [0., 0., 1.]);
        let tris = mesh.triangulate().unwrap();
        assert_eq!(tris, mesh.triangulate().unwrap());
        let split = evaluate(
            json!({"a":{"op":"extrude","params":params},"out":{"op":"triangulate","inputs":["a"]}}),
        )
        .unwrap();
        for m in [&mesh, &split] {
            close(solid(m), 2. * area);
            close(m.measure().surface_area, 2. * area + 2. * perimeter);
        }
        let normals = mesh.face_normals();
        assert_eq!(split.face_count(), tris.len());
        for ((t, f), n) in tris.iter().zip(split.faces()).zip(split.face_normals()) {
            assert_eq!(t.indices, f);
            close_point(n, normals[t.face as usize]);
        }
        for (name, group) in mesh.face_groups() {
            let ids = tris
                .iter()
                .enumerate()
                .filter(|(_, t)| group.contains(&t.face))
                .map(|(i, _)| i as u32)
                .collect::<Vec<_>>();
            assert_eq!(split.face_groups()[name], ids);
        }
    }
}

#[test]
fn triangulate_uses_a_spatial_diagonal_when_projection_fails() {
    let split = evaluate(json!({
        "a":{"op":"mesh","params":{
            "vertices":[[0,0,0],[2,2,0],[0,2,1],[2,0,0]],"faces":[[0,1,2,3]]
        }},
        "out":{"op":"triangulate","inputs":["a"]}
    }))
    .unwrap();
    assert_eq!(split.indices(), [0, 1, 2, 2, 3, 0]);
    close(split.measure().surface_area, 6_f64.sqrt() + 5_f64.sqrt());
}

#[test]
fn sweep_keeps_the_section_through_a_bend_and_closes_a_spatial_loop() {
    let profile = json!([[-1, -0.5, 0], [1, -0.5, 0], [1, 0.5, 0], [-1, 0.5, 0]]);
    let bent = make(
        "sweep",
        json!({"profile":profile,"path":[[0,0,0],[0,0,5],[5,0,5]]}),
    );
    solid(&bent);
    ends(&bent, [0., 0., -1.], [1., 0., 0.]);
    let k = std::f64::consts::FRAC_1_SQRT_2;
    for (ring, corner) in
        bent.positions()
            .chunks(4)
            .zip([[-1., -0.5, 0.], [-k, -0.5, 5. + k], [5., -0.5, 6.]])
    {
        close_point(ring[0], corner);
        close(distance(ring[0], ring[1]), 2.);
        close(distance(ring[1], ring[2]), 1.);
    }
    let taper = make(
        "sweep",
        json!({"profile":profile,"path":[[0,0,0],[0,0,1],[0,0,4]],"end_scale":0.5}),
    );
    close(solid(&taper), 8. * 1.75 / 3.);
    close(distance(taper.positions()[4], taper.positions()[5]), 1.75);

    let tube = make(
        "sweep",
        json!({"profile":profile,"path":[[0,0,0],[6,0,1],[7,5,3],[1,7,0],[-2,3,1]],"closed":true}),
    );
    solid(&tube);
    assert_eq!(tube.face_count(), 20);
    assert!(tube.face_groups()["start"].is_empty() && tube.face_groups()["end"].is_empty());
    assert!(tube.edge_topology().boundary_loops().unwrap().is_empty());
}

#[test]
fn mirror_closes_a_half_solid_and_keeps_open_features() {
    let m = evaluate(json!({
        "a":{"op":"box","params":{"size":[1,3,4]}},
        "b":{"op":"translate","inputs":["a"],"params":{"offset":[0.5,0,0]}},
        "out":{"op":"mirror","inputs":["b"],"params":{"keep_original":true}}
    }))
    .unwrap();
    close(solid(&m), 24.);
    assert_eq!(m.vertex_count(), 12);
    assert_eq!(m.edge_topology().connected_shells(), [0; 10]);
    assert!(m.face_groups()["x_min"].is_empty());
    assert_eq!(m.face_groups()["x_max"].len(), 2);

    let fold = evaluate(json!({
        "a":{"op":"mesh","params":{
            "vertices":[[0,0,0],[0,1,0],[0,0,1],[1,0,0]],"faces":[[0,1,2],[1,0,3]]
        }},
        "out":{"op":"mirror","inputs":["a"],"params":{"keep_original":true}}
    }))
    .unwrap();
    assert_eq!(fold.face_count(), 3);
    assert_eq!(fold.faces().next().unwrap(), [0, 1, 2]);
}

#[test]
fn mirror_closes_a_box_rotated_after_translation() {
    let m = evaluate(json!({
        "a":{"op":"box"},
        "b":{"op":"translate","inputs":["a"],"params":{"offset":[100,0,0.5]}},
        "c":{"op":"rotate","inputs":["b"],"params":{"axis":[0,1,0],"angle":90}},
        "out":{"op":"mirror","inputs":["c"],"params":{"keep_original":true}}
    }))
    .unwrap();
    assert_eq!(m.edge_topology().connected_shells(), [0; 10]);
    close(solid(&m), 2.);
}

#[test]
fn mirror_tolerance_controls_thin_features_and_includes_the_plane() {
    let run = |tolerance: f64| {
        evaluate(json!({
            "a":{"op":"mesh","params":{
                "vertices":[[0,0,0],[0,1,0],[5e-7,0,0]],"faces":[[0,1,2]]
            }},
            "out":{"op":"mirror","inputs":["a"],"params":{"keep_original":true,"tolerance":tolerance}}
        }))
    };
    for tolerance in [1e-6, 5e-7] {
        let m = run(tolerance).unwrap();
        assert_eq!((m.vertex_count(), m.face_count()), (3, 1));
    }
    for tolerance in [1e-7, 0.] {
        let m = run(tolerance).unwrap();
        assert_eq!((m.vertex_count(), m.face_count()), (4, 2));
        assert_eq!(m.edge_topology().connected_shells(), [0, 0]);
    }
    assert!(run(-1.).unwrap_err().contains("nonnegative"));
}

#[test]
fn repeat_steps_from_the_original_and_join_preserves_separate_shells() {
    let n = 11;
    let ring = evaluate(json!({
        "a":{"op":"mesh","params":{"vertices":[[3,0,0]],"faces":[]}},
        "out":{"op":"repeat","inputs":["a"],"params":{"count":n,"angle":360./n as f64}}
    }))
    .unwrap();
    for (i, &p) in ring.positions().iter().enumerate() {
        let (s, c) = (TAU * i as f64 / n as f64).sin_cos();
        close_point(p, [3. * c, 3. * s, 0.]);
    }
    let row = evaluate(json!({
        "a":{"op":"box"},"out":{"op":"repeat","inputs":["a"],"params":{"count":2,"offset":[0,4,0]}}
    }))
    .unwrap();
    let pair = evaluate(json!({
        "a":{"op":"box"},
        "b":{"op":"translate","inputs":["a"],"params":{"offset":[0,4,0]}},
        "out":{"op":"join","inputs":["a","b"]}
    }))
    .unwrap();
    assert_eq!(pair, row);
    assert_eq!(
        pair.edge_topology().connected_shells(),
        [0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1]
    );
    assert_eq!(pair.face_groups()["x_max"], [3, 9]);
    close(solid(&pair), 2.);
}

#[test]
fn group_and_crease_remapping_survives_every_modifier() {
    let m = tagged();
    let mut builder = MeshBuilder::default();
    builder.append(&m).unwrap();
    builder.append(&m).unwrap();
    let both = builder.finish().unwrap();
    let joined =
        evaluate(json!({"a":{"op":"tagged"},"out":{"op":"join","inputs":["a","a"]}})).unwrap();
    assert_eq!(*joined, both);
    assert_eq!(both.face_groups()["lip"], [1, 3]);
    assert_eq!(
        both.creases()[2],
        Crease {
            edge: [5, 8],
            sharpness: 0.75
        }
    );
    let apply = |op: &str, params: Value| {
        evaluate(json!({"a":{"op":"tagged"},"out":{"op":op,"inputs":["a"],"params":params}}))
            .unwrap()
    };
    assert_eq!(*apply("repeat", json!({})), both);
    let flip = apply("flip", json!({}));
    assert_eq!(flip.face_groups(), m.face_groups());
    assert_eq!(flip.creases(), m.creases());
    assert_eq!(flip.face_normals(), vec![[0., 0., -1.]; 2]);
    let mirror = apply("mirror", json!({"normal":[1,1,0]}));
    assert_eq!(mirror.face_groups(), m.face_groups());
    assert_eq!(mirror.creases(), m.creases());
    close_point(mirror.positions()[1], [0., -2., 0.]);
    close_point(mirror.face_normals()[0], [0., 0., 1.]);
    let split = apply("triangulate", json!({}));
    assert_eq!(split.face_groups()["lip"], [2]);
    assert_eq!(split.creases(), m.creases());
    let welded = apply("weld", json!({"distance":0.1}));
    assert_eq!(welded.face_groups()["patch"], [0]);
    assert!(welded.face_groups()["lip"].is_empty());
    assert_eq!(welded.creases(), &m.creases()[..1]);
    assert_eq!(welded.vertex_count(), 4);
}

#[test]
fn weld_keeps_both_lobes_of_a_pinched_face_in_its_group() {
    let m = evaluate_with_tagged(
        json!({
            "a":{"op":"tagged"},
            "out":{"op":"weld","inputs":["a"],"params":{"distance":0.11}}
        }),
        |_, _| {
            Mesh::new(
                vec![
                    [-2., -1., 0.],
                    [0., -0.05, 0.],
                    [2., -1., 0.],
                    [2., 1., 0.],
                    [0., 0.05, 0.],
                    [-2., 1., 0.],
                ],
                vec![0, 1, 2, 3, 4, 5],
                vec![0, 6],
                [("patch".into(), vec![0])].into(),
                vec![Crease {
                    edge: [3, 4],
                    sharpness: 0.5,
                }],
            )
        },
    )
    .unwrap();
    assert_eq!(m.vertex_count(), 5);
    assert_eq!(m.face_groups()["patch"], [0, 1]);
    assert_eq!(m.face_normals(), [[0., 0., 1.]; 2]);
    assert!(m.faces().all(|face| face.len() == 3));
    assert_eq!(m.measure().surface_area, 4.);
    assert_eq!(m.creases()[0].edge, [1, 3]);
}

#[test]
fn weld_drops_collinear_remnants_and_respects_the_strict_threshold() {
    let run = |d: f64| {
        evaluate(json!({
            "a":{"op":"mesh","params":{
                "vertices":[[1,0,0],[0,0,0],[2,0,0],[1,0.01,0]],"faces":[[1,2,3]]
            }},
            "out":{"op":"weld","inputs":["a"],"params":{"distance":d}}
        }))
        .unwrap()
    };
    assert_eq!(run(0.01).face_count(), 1);
    assert_eq!(run(0.1).face_count(), 0);

    // Two points in the same cell can be farther apart than the weld
    // radius. The last point must find the earlier, non-head neighbor.
    let m = evaluate(json!({
        "a":{"op":"mesh","params":{
            "vertices":[[0,0,0],[0.9,0.9,0],[0.9,0.9,0],[0.1,0.1,0]],"faces":[]
        }},
        "out":{"op":"weld","inputs":["a"],"params":{"distance":1}}
    }))
    .unwrap();
    assert_eq!(m.positions(), [[0., 0., 0.], [0.9, 0.9, 0.]]);
}

#[test]
fn invalid_shapes_fail_with_the_offending_constraint() {
    for (op, params, reason) in [
        ("grid", json!({"width":0}), "positive"),
        ("grid", json!({"y_divisions":0}), "y_divisions"),
        ("sphere", json!({"radius":-2}), "positive"),
        ("sphere", json!({"segments":2}), "segments"),
        (
            "sphere",
            json!({"segments":u32::MAX,"rings":u32::MAX}),
            "capacity",
        ),
        ("cylinder", json!({"height":-1}), "height"),
        (
            "cylinder",
            json!({"bottom_radius":0,"top_radius":0}),
            "positive",
        ),
        ("torus", json!({"minor_segments":2}), "minor_segments"),
        (
            "extrude",
            json!({"profile":[[1,0,0],[0,1,0]]}),
            "three points",
        ),
        (
            "extrude",
            json!({"profile":[[0,0,0],[1,1,0],[1,0,0],[0,1,0]]}),
            "self-intersection",
        ),
        (
            "extrude",
            json!({"profile":[[0,0,0],[1,0,1],[0,1,0]]}),
            "XY plane",
        ),
        (
            "revolve",
            json!({"profile":[[-1,0,0],[1,0,0],[0,0,1]]}),
            "XZ half-plane",
        ),
        (
            "revolve",
            json!({"profile":[[1,0,0],[3,0,2],[1,0,2],[3,0,0]]}),
            "self-intersection between edges 0 and 2",
        ),
        (
            "sweep",
            json!({"profile":[[0,0,0],[1,0,0],[0,1,0]],"path":[[1,1,1]]}),
            "two points",
        ),
        ("join", json!({}), "at least 1 input"),
    ] {
        let error = evaluate(json!({"out":{"op":op,"params":params}})).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn mirror_seam_survives_subdivision() {
    for n in [32, 64] {
        let sleeve = evaluate(json!({
            "a":{"op":"revolve","params":{"closed":true,"angle":180,"segments":n,
                "profile":[[1,0,0],[1.01,0,0],[1.01,0,0.01],[1,0,0.01]]}},
            "b":{"op":"rotate","inputs":["a"],"params":{"angle":90}},
            "out":{"op":"mirror","inputs":["b"],"params":{"keep_original":true}}
        }))
        .unwrap();
        assert_eq!((sleeve.vertex_count(), sleeve.face_count()), (8 * n, 8 * n));
        assert!(sleeve.face_groups()["start"].is_empty() && sleeve.face_groups()["end"].is_empty());
        let n = n as f64;
        close(
            solid(&sleeve),
            n * (TAU / (2. * n)).sin() * (1.01 * 1.01 - 1.) * 0.01,
        );
    }
}

#[test]
fn mirror_keeps_a_rotated_fine_grid_once() {
    let sheet = evaluate(json!({
        "a":{"op":"grid","params":{"x_divisions":32,"y_divisions":32}},
        "b":{"op":"rotate","inputs":["a"],"params":{"axis":[0,1,0],"angle":90}},
        "out":{"op":"mirror","inputs":["b"],"params":{"keep_original":true}}
    }))
    .unwrap();
    assert_eq!(sheet.measure().surface_area, 1.);
    assert_eq!(sheet.vertex_count(), 33 * 33);
}

#[test]
fn mirror_preserves_thickness_and_gaps_parallel_to_long_edges() {
    let plate = evaluate(json!({
        "a":{"op":"box","params":{"size":[2,0.01,1]}},
        "b":{"op":"translate","inputs":["a"],"params":{"offset":[0,0.005,0]}},
        "c":{"op":"rotate","inputs":["b"],"params":{"angle":90}},
        "out":{"op":"mirror","inputs":["c"],"params":{"keep_original":true}}
    }))
    .unwrap();
    close(solid(&plate), 0.04);
    let h = 2_f64.powi(52);
    let m = evaluate(json!({
        "a":{"op":"box","params":{"size":[1,h,1]}},
        "b":{"op":"translate","inputs":["a"],"params":{"offset":[0.5,0,0]}},
        "out":{"op":"mirror","inputs":["b"],"params":{"keep_original":true}}
    }))
    .unwrap();
    assert_eq!((m.bounds().min[0], m.bounds().max[0]), (-1., 1.));
    assert_eq!(m.face_count(), 10);
    assert_eq!(solid(&m), 2. * h);
    let sheets = evaluate(json!({
        "a":{"op":"mesh","params":{"vertices":[[1,0,0],[1,h,0],[1,0,h]],"faces":[[0,1,2]]}},
        "out":{"op":"mirror","inputs":["a"],"params":{"keep_original":true}}
    }))
    .unwrap();
    assert_eq!(sheets.edge_topology().connected_shells(), [0, 1]);
}

#[test]
fn mirror_joins_a_rotated_open_half() {
    let m = evaluate(json!({
        "a":{"op":"revolve","params":{
            "profile":[[0,0,0],[1,0,0],[1,0,1],[0,0,1]],"angle":180,"segments":6
        }},
        "b":{"op":"rotate","inputs":["a"],"params":{"angle":90}},
        "out":{"op":"mirror","inputs":["b"],"params":{"keep_original":true}}
    }))
    .unwrap();
    close(solid(&m), 3.);
}

#[test]
fn mirror_seam_is_independent_of_a_large_offset_along_the_plane() {
    // The height is large enough to remain exactly representable after translation.
    let half = json!({"op":"box","params":{"size":[1,3,8]}});
    for z in [0., 1e16] {
        let m = evaluate(json!({
            "a":half,
            "b":{"op":"translate","inputs":["a"],"params":{"offset":[0.5,0,z]}},
            "out":{"op":"mirror","inputs":["b"],"params":{"keep_original":true}}
        }))
        .unwrap();
        assert_eq!(m.bounds().min[0], -1.);
        assert_eq!(m.measure().volume, Some(48.));
        assert_eq!(m.edge_topology().connected_shells(), [0; 10]);
    }

    // A quarter turn can leave tiny residuals even when every point is on the seam.
    let sheet = evaluate(json!({
        "a":{"op":"grid"},
        "b":{"op":"rotate","inputs":["a"],"params":{"axis":[0,1,0],"angle":90}},
        "out":{"op":"mirror","inputs":["b"],"params":{"keep_original":true}}
    }))
    .unwrap();
    assert_eq!(sheet.vertex_count(), 4);
    assert_eq!(sheet.face_groups()["surface"], [0]);
}

#[test]
fn normals_preserve_direction_and_area_weights_at_extreme_scales() {
    let triangle = Mesh::from_faces(
        vec![[0.; 3], [1., 1e160, 1e160], [0., 1e160, 1e160]],
        &[vec![0, 1, 2]],
    )
    .unwrap();
    let k = std::f64::consts::FRAC_1_SQRT_2;
    for n in triangle
        .face_normals()
        .into_iter()
        .chain(triangle.vertex_normals())
    {
        close_point(n, [0., -k, k]);
    }
    close(triangle.measure().surface_area, k * 1e160);
    for r in [1e-200, 1e200] {
        let folded = Mesh::from_faces(
            vec![[0.; 3], [r, 0., 0.], [0., r, 0.], [0., 0., 2. * r]],
            &[vec![0, 1, 2], vec![1, 0, 3]],
        )
        .unwrap();
        let d = 5_f64.sqrt();
        close_point(folded.vertex_normals()[0], [0., 2. / d, 1. / d]);
    }
}

#[test]
fn weld_preserves_a_spatial_face_whose_area_vectors_cancel() {
    let vertices = json!([
        [0, 0, 0],
        [-2, -1, 0],
        [-2, -2, 2],
        [-2, 0, 1],
        [-1, -1, -2],
        [-2, 2, 1],
        [-2, 0, 0]
    ]);
    let face = [0, 1, 2, 3, 4, 5, 6];
    let m = evaluate(json!({
        "a":{"op":"mesh","params":{"vertices":vertices,"faces":[face]}},
        "out":{"op":"weld","inputs":["a"],"params":{"distance":0.1}}
    }))
    .unwrap();
    assert_eq!(m.vertex_count(), 7);
    assert_eq!(m.indices(), face);
    assert_eq!(m.edge_topology().boundary_loops().unwrap(), [face]);
}

#[test]
fn weld_keeps_nonzero_faces_even_when_products_round_to_zero_or_cancel() {
    let tube = evaluate(json!({
        "a":{"op":"cylinder","params":{"segments":4,"bottom_radius":1e-200,"top_radius":1e-200,"height":1e200}},
        "out":{"op":"weld","inputs":["a"],"params":{"distance":1e-210}}
    })).unwrap();
    assert_eq!(tube.face_count(), 6);
    ends(&tube, [0., 0., -1.], [0., 0., 1.]);
    close(tube.measure().volume.unwrap() / 1e-200, 2.);
    let n = 1 << 27;
    let face = evaluate(json!({
        "a":{"op":"mesh","params":{"vertices":[[0,0,0],[n,n-1,0],[n+1,n,0]],"faces":[[0,1,2]]}},
        "out":{"op":"weld","inputs":["a"],"params":{"distance":0.125}}
    }))
    .unwrap();
    assert_eq!(face.measure().surface_area, 0.5);
}

#[test]
fn mirror_uses_local_seams_near_the_origin_and_on_distant_shells() {
    let prism = evaluate(json!({
        "a":{"op":"revolve","params":{
            "profile":[[0,0,0],[1,0,0],[1,0,1],[0,0,1]],"angle":180,"segments":6
        }},
        "b":{"op":"rotate","inputs":["a"],"params":{"angle":90}},
        "c":{"op":"translate","inputs":["b"],"params":{"offset":[0,-1,0]}},
        "out":{"op":"mirror","inputs":["c"],"params":{"keep_original":true}}
    }))
    .unwrap();
    assert_eq!(prism.vertex_count(), 26);
    close(solid(&prism), 3.);

    let pair = evaluate(json!({
        "a":{"op":"box","params":{"size":[1,3,8]}},
        "b":{"op":"translate","inputs":["a"],"params":{"offset":[0.5,0,0]}},
        "c":{"op":"translate","inputs":["b"],"params":{"offset":[0,0,1e16]}},
        "d":{"op":"join","inputs":["b","c"]},
        "out":{"op":"mirror","inputs":["d"],"params":{"keep_original":true}}
    }))
    .unwrap();
    assert_eq!((pair.vertex_count(), pair.face_count()), (24, 20));
    assert_eq!(pair.measure().volume, Some(96.));
}

#[test]
fn weld_threshold_is_strict_in_three_dimensions() {
    for scale in [1., 2_f64.powi(600), 2_f64.powi(-600)] {
        let vertices = [
            [0.; 3],
            [12. * scale, 3. * scale, 4. * scale],
            [0., 0., 30. * scale],
        ];
        let run = |distance: f64| {
            evaluate(json!({
                "a":{"op":"mesh","params":{"vertices":vertices,"faces":[[0,1,2]]}},
                "out":{"op":"weld","inputs":["a"],"params":{"distance":distance}}
            }))
            .unwrap()
        };
        let d = 13. * scale;
        assert_eq!(run(d).face_count(), 1);
        assert_eq!(run(d.next_up()).vertex_count(), 2);
    }
}

#[test]
fn small_turns_and_near_diagonals_survive_clipping_and_extrusion() {
    let n = 134217728.;
    let d = 2_f64.powi(-48);
    for (points, area) in [
        (
            [[0., 0.], [n + 1., n], [n, n - 1.], [n, n - 2.], [0., -1.]],
            n + 0.5,
        ),
        (
            [
                [0., 0.],
                [2., 2.],
                [2., 2. + 2. * d],
                [1., 1. + d],
                [0., 2. * d],
            ],
            3. * d,
        ),
    ] {
        let profile = points.map(|[x, y]| [x, y, 0.]);
        let face = Mesh::from_faces(profile.to_vec(), &[vec![0, 1, 2, 3, 4]]).unwrap();
        assert_eq!(face.triangulate().unwrap().len(), 3);
        assert_eq!(face.measure().surface_area, area);
        let extrusion = make("extrude", json!({"profile":profile}));
        assert_eq!(extrusion.triangulate().unwrap().len(), 16);
        assert_eq!(extrusion.measure().volume, Some(area));
    }
}

#[test]
fn dominant_projection_and_winding_survive_extreme_scales() {
    let cylinder = make(
        "cylinder",
        json!({"segments":4,"bottom_radius":1e-200,"top_radius":1e-200,"height":1e200}),
    );
    assert_eq!(cylinder.triangulate().unwrap().len(), 12);
    let square = make("grid", json!({"width":1e154,"depth":1e154}));
    assert_eq!(square.triangulate().unwrap().len(), 2);
    close(square.measure().surface_area, 1e308);
}

#[test]
fn reject_unrepresentable_primitive_samples() {
    for (op, params, reason) in [
        (
            "sweep",
            json!({"profile":[[0,0,0],[1,0,0],[0,1,0]],"path":[[1e16,0,0],[1e16,0,8]]}),
            "section",
        ),
        (
            "sweep",
            json!({"profile":[[0,0,0],[1,1,0],[0,2,0]],"path":[[1e16,0,0],[1e16,0,8]]}),
            "section",
        ),
        (
            "torus",
            json!({"major_radius":1e16,"minor_radius":1,"major_segments":4,"minor_segments":4}),
            "minor_radius",
        ),
        (
            "grid",
            json!({"width":f64::from_bits(1),"depth":1e308}),
            "width",
        ),
        (
            "revolve",
            json!({"profile":[[0,0,0],[1e100,0,0],[1e100,0,2],[0,0,2]],"closed":true,"angle":1e-322,"segments":4}),
            "angle",
        ),
    ] {
        let error = evaluate(json!({"out":{"op":op,"params":params}})).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
    let prism = make(
        "sweep",
        json!({
            "profile":[[0,0,0],[2,1,0],[0,2,0]],"path":[[1e16,0,0],[1e16,0,8]]
        }),
    );
    assert_eq!(prism.measure().volume, Some(16.));
}

#[test]
fn thin_torus_matches_its_exact_polygonal_volume() {
    let r = 2_f64.powi(53);
    let torus = make(
        "torus",
        json!({"major_radius":r,"minor_radius":2,"major_segments":4,"minor_segments":4}),
    );
    assert_eq!(torus.measure().volume, Some(4. * 8. * r));
}

#[test]
fn torus_checks_the_radius_sum_before_ring_capacity() {
    let error = evaluate(json!({"out":{"op":"torus","params":{
        "major_radius":1.7e308,"minor_radius":1.2e308,"minor_segments":u32::MAX
    }}}))
    .unwrap_err();
    assert!(error.contains("major_radius + minor_radius"), "{error}");
}

#[test]
fn sweep_rejects_reversed_or_pinched_rounded_sections() {
    for (x, profile) in [
        (2_f64.powi(53), json!([[0, 0, 0], [1, 1, 0], [2, 3, 0]])),
        (1e16, json!([[0, 0, 0], [2, -1, 0], [1, 0, 0], [2, 1, 0]])),
    ] {
        let error = evaluate(json!({"out":{"op":"sweep","params":{
            "profile":profile,"path":[[x,0,0],[x,0,8]]
        }}}))
        .unwrap_err();
        assert!(error.contains("section"), "{error}");
    }
}

#[test]
fn revolve_rejects_coincident_rings_even_at_the_last_partial_step() {
    // At 45 degrees these products coincide for both adjacent roundings of sqrt(0.5).
    let r = 1.5000000000000024_f64;
    let s = r.next_up();
    for (angle, segments) in [(360, 8), (45, 3)] {
        let error = evaluate(json!({"out":{"op":"revolve","params":{
            "profile":[[r,0,0],[s,0,0],[s,0,1],[r,0,1]],
            "closed":true,"angle":angle,"segments":segments
        }}}))
        .unwrap_err();
        assert!(error.contains("distinct profile samples"), "{error}");
    }
}

#[test]
fn repeat_allows_a_finite_row_when_the_step_product_overflows() {
    let m = evaluate(json!({
        "a":{"op":"mesh","params":{"vertices":[[-1e308,0,0]],"faces":[]}},
        "out":{"op":"repeat","inputs":["a"],"params":{"count":3,"offset":[1e308,0,0]}}
    }))
    .unwrap();
    assert_eq!(m.positions(), [[-1e308, 0., 0.], [0.; 3], [1e308, 0., 0.]]);
}

#[test]
fn mirror_and_repeat_keep_representable_large_coordinates() {
    let vertices = [
        [1e308, 0., 0.],
        [1e308, 2., 0.],
        [1e308, 0., 3.],
        [1e308, f64::from_bits(1), 0.],
    ];
    let run = |op: &str, params: Value| {
        evaluate(json!({
            "a":{"op":"mesh","params":{"vertices":vertices,"faces":[[0,1,2]]}},
            "out":{"op":op,"inputs":["a"],"params":params}
        }))
    };
    let reflected = run("mirror", json!({})).unwrap();
    assert_eq!(reflected.positions(), vertices.map(|[x, y, z]| [-x, y, z]));
    let repeated = run("repeat", json!({"axis":[1,0,0],"angle":180})).unwrap();
    assert_eq!(
        &repeated.positions()[vertices.len()..],
        vertices.map(|[x, y, z]| [x, -y, -z])
    );
    assert!(
        run("repeat", json!({"offset":[1e308,0,0]}))
            .unwrap_err()
            .contains("finite")
    );
}
