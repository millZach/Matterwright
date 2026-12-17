use mw_core::{Recipe, Registry, Session};
use mw_geom::{Mesh, MeshBuilder, Point};
use mw_inspect::*;
use serde_json::{Value, json};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

const Z: Point = [0., 0., 1.];
const X: Point = [1., 0., 0.];
fn plane(normal: Point) -> Plane {
    Plane {
        origin: [0.; 3],
        normal,
    }
}
fn close(x: f64, y: f64) {
    assert!((x - y).abs() < 1e-10, "{x} != {y}");
}

fn shape(op: &str, params: Value) -> Arc<Mesh> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::path::Path::new("target").join(format!(
        "inspection-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&path).unwrap();
    let mut registry = Registry::default();
    mw_geom::register(&mut registry).unwrap();
    let mut session = Session::open(&path, registry, 0).unwrap();
    let recipe: Recipe = serde_json::from_value(
        json!({"nodes":{"model":{"op":op,"params":params}},"outputs":{"part":"model"}}),
    )
    .unwrap();
    let scene = session.prepare(recipe).unwrap();
    let mesh = session.evaluate(&scene, "part").unwrap();
    fs::remove_dir_all(path).unwrap();
    mesh
}
fn cube() -> Arc<Mesh> {
    shape("box", json!({"size":[2,2,2]}))
}
fn shift(m: &Mesh, delta: Point) -> Mesh {
    m.transform(|p| std::array::from_fn(|k| p[k] + delta[k]))
        .unwrap()
}

fn fins() -> Mesh {
    Mesh::new(
        vec![
            [0., 0., 0.],
            [3., 0., 0.],
            [0., 4., 0.],
            [6., 1., 1.],
            [8., 1., 1.],
            [6., 2., 1.],
        ],
        vec![0, 1, 2, 3, 4, 5],
        vec![0, 3, 6],
        [("sail".into(), vec![0]), ("tip".into(), vec![1])].into(),
        vec![],
    )
    .unwrap()
}

#[test]
fn authored_open_shells_are_facts() {
    let mesh = fins();
    let d = describe(&mesh, None).unwrap();
    assert_eq!(d.shell_count, 2);
    assert_eq!(d.measurements.volume, None);
    assert_eq!(d.measurements.surface_area, 7.);
    assert!(!d.closed);
    assert_eq!(d.boundary_loops.as_ref().unwrap()[0].length, 12.);
    assert_eq!(d.groups["tip"].bounds.as_ref().unwrap().min, [6., 1., 1.]);
    assert_eq!(
        serde_json::to_value(&d).unwrap()["self_intersection"]["status"],
        "not checked"
    );
    let checks = [Check {
        name: "retain both openings".into(),
        part: "fins".into(),
        measure: Measure::BoundaryCount,
        target: Target::Around {
            value: 2.,
            tolerance: 0.,
        },
        units: String::new(),
        required: true,
    }];
    assert_eq!(
        run_checks([("fins", &mesh)], "cm", &checks)[0].status,
        Status::Pass
    );
    println!("description={}", serde_json::to_string(&d).unwrap());
}

#[test]
fn ambiguous_topology_and_unused_points_remain_visible() {
    let mesh = Mesh::from_faces(
        vec![[0.; 3], X, Z, [1., 0., 1.], [2., 0., 0.], [0., 0., -0.]],
        &[vec![0, 1, 2], vec![0, 1, 3], vec![1, 0, 4], vec![1, 2, 3]],
    )
    .unwrap();
    let d = describe(&mesh, Some(10)).unwrap();
    assert_eq!(d.non_manifold_edges[0].edge, [0, 1]);
    assert_eq!(d.winding_conflicts[0].edge, [1, 2]);
    assert_eq!(d.zero_area_faces, [2]);
    assert_eq!(d.unused_vertices, [5]);
    assert_eq!(d.coincident_vertices, [vec![0, 5]]);
    assert!(d.boundary_error.is_some());
    assert!(matches!(
        d.self_intersection,
        IntersectionTest::NotChecked { .. }
    ));
}

#[test]
fn crossing_and_skipped_intersection_tests_are_distinct() {
    let m = Mesh::from_faces(
        vec![
            [-2., -2., 0.],
            [2., -2., 0.],
            [0., 2., 0.],
            [0., 0., -1.],
            [0., 0., 1.],
            [0., 3., 1.],
        ],
        &[vec![0, 1, 2], vec![3, 4, 5]],
    )
    .unwrap();
    assert!(matches!(
        describe(&m, Some(0)).unwrap().self_intersection,
        IntersectionTest::NotChecked { .. }
    ));
    assert!(matches!(
        describe(&m, Some(1)).unwrap().self_intersection,
        IntersectionTest::Checked {
            first_pair: Some([0, 1])
        }
    ));
    assert!(matches!(
        describe(&cube(), Some(66)).unwrap().self_intersection,
        IntersectionTest::Checked { first_pair: None }
    ));
    let crossed = Mesh::from_faces(
        vec![
            [-3., -1., 0.],
            [3., -1., 0.],
            [0., 5., 0.],
            [-3., 1., 0.],
            [3., 1., 0.],
            [0., -5., 0.],
        ],
        &[vec![0, 1, 2], vec![3, 4, 5]],
    )
    .unwrap();
    assert!(matches!(
        describe(&crossed, Some(1)).unwrap().self_intersection,
        IntersectionTest::Checked {
            first_pair: Some([0, 1])
        }
    ));
}

#[test]
fn distance_touch_and_overlap() {
    let a = cube();
    let b = shift(&a, [2.5, 0., 0.]);
    let r = relate(&a, &b, 0.).unwrap();
    assert_eq!(r.distance, 0.5);
    assert_eq!(r.points[0][0], 1.);
    assert_eq!(r.points[1][0], 1.5);
    assert_eq!(r.contact, Contact::Separate { gap: 0.5 });
    assert_eq!(r.contact_area, [0.; 2]);
    for (gap, tolerance) in [(0., 0.), (0.5, 0.5)] {
        let r = relate(&a, &shift(&a, [2. + gap, 0., 0.]), tolerance).unwrap();
        assert_eq!(r.contact, Contact::Touching);
        assert_eq!(r.contact_area, [4.; 2]);
        if gap == 0. {
            println!("relation={}", serde_json::to_string(&r).unwrap());
        }
    }
    for offset in [[1.75, 0., 0.], [1.75, 1.75, 1.75]] {
        let r = relate(&a, &shift(&a, offset), 0.).unwrap();
        assert_eq!(
            r.contact,
            Contact::Overlapping {
                estimated_depth: 0.25
            }
        );
        assert_eq!(r.distance, 0.);
    }
    let inner = a.transform(|p| p.map(|x| x * 0.75)).unwrap();
    let r = relate(&a, &inner, 0.).unwrap();
    assert_eq!(
        r.contact,
        Contact::Overlapping {
            estimated_depth: 1.75
        }
    );
    assert_eq!(r.distance, 0.25);
    assert!(relate(&a, &b, -1.).unwrap_err().contains("nonnegative"));
}

#[test]
fn distance_between_skew_edges_and_between_pierced_surfaces() {
    let a = Mesh::from_faces(
        vec![[-1., 0., 0.], [1., 0., 0.], [1., 1., -1.]],
        &[vec![0, 1, 2]],
    )
    .unwrap();
    let b = Mesh::from_faces(
        vec![[0., -1., 1.], [0., 1., 1.], [1., 1., 2.]],
        &[vec![0, 1, 2]],
    )
    .unwrap();
    assert_eq!(relate(&a, &b, 0.).unwrap().points, [[0.; 3], Z]);
    assert_eq!(
        relate(&a, &shift(&b, [0., 0., -1.25]), 0.)
            .unwrap()
            .distance,
        0.
    );
}

#[test]
fn directions_angles_and_symmetry() {
    let a = cube();
    let b = shift(&a, [2.5, 0., 0.]);
    close(
        extent(&a, None, [3., 3., 0.]).unwrap().length,
        2. * 2f64.sqrt(),
    );
    assert_eq!(extent(&a, Some("x_max"), X).unwrap().length, 0.);
    assert_eq!(
        directional_distance(&a, Some("x_max"), &b, Some("x_min"), X).unwrap(),
        0.5
    );
    assert_eq!(directional_distance(&a, None, &b, None, Z).unwrap(), 0.);
    assert_eq!(normal_angle(&a, "z_max", &a, "x_max").unwrap(), 90.);
    assert_eq!(normal_angle(&a, "x_min", &a, "x_max").unwrap(), 180.);
    assert!(extent(&a, None, [0.; 3]).unwrap_err().contains("nonzero"));
    let s = symmetry(&a, plane(X), 72).unwrap();
    close(s.maximum, 0.);
    close(s.rms, 0.);
    let s = symmetry(&shift(&a, [0.25, 0., 0.]), plane(X), 72).unwrap();
    close(s.maximum, 0.5);
    assert_eq!(s.samples, 72);
    let sheet = shape("grid", json!({}));
    let s = symmetry(&shift(&sheet, [0., 0., 0.75]), plane(Z), 32).unwrap();
    close(s.maximum, 1.5);
    close(s.rms, 1.5);
    assert_eq!(wall_thickness(&sheet, 8).unwrap().minimum, None);
}

#[test]
fn hollow_wall_and_section_hole() {
    let outer = cube();
    let mut inner_indices = Vec::new();
    for f in outer.faces() {
        inner_indices.extend(f.iter().rev().copied());
    }
    let inner = Mesh::new(
        outer
            .positions()
            .iter()
            .map(|p| p.map(|x| x * 0.75))
            .collect(),
        inner_indices,
        outer.face_offsets().to_vec(),
        Default::default(),
        vec![],
    )
    .unwrap();
    let mut builder = MeshBuilder::default();
    builder.append(&outer).unwrap();
    builder.append(&inner).unwrap();
    let mesh = builder.finish().unwrap();
    let t = wall_thickness(&mesh, 48).unwrap();
    close(t.minimum.unwrap(), 0.25);
    assert_eq!(t.hits, 48);
    assert!(t.points.is_some());
    let section = section(&mesh, plane(Z)).unwrap();
    assert_eq!(section.loops.len(), 2);
    close(section.area.unwrap(), 1.75);
    close(section.perimeter, 14.);
}

#[test]
fn section_polygon_caps_and_open_contours() {
    let n = 32;
    let m = shape(
        "cylinder",
        json!({"segments":n,"bottom_radius":1,"top_radius":1,"height":2}),
    );
    let half_angle = std::f64::consts::PI / n as f64;
    assert!(normal_angle(&m, "side", &m, "end").is_err());
    for z in [0., 1.] {
        let s = section(
            &m,
            Plane {
                origin: [0., 0., z],
                normal: Z,
            },
        )
        .unwrap();
        assert_eq!(s.loops.len(), 1);
        assert!(s.loops[0].closed);
        close(s.perimeter, 2. * n as f64 * half_angle.sin());
        close(s.area.unwrap(), 0.5 * n as f64 * (2. * half_angle).sin());
        assert_eq!(s.bounds.unwrap().min, [-1., -1.]);
    }
    let open = section(
        &fins(),
        Plane {
            origin: [1., 0., 0.],
            normal: X,
        },
    )
    .unwrap();
    assert_eq!(open.loops.len(), 1);
    assert!(!open.loops[0].closed);
    assert_eq!(open.area, None);
    close(open.perimeter, 8. / 3.);
}

#[test]
fn group_motion_and_scoped_comparison() {
    let a = fins();
    let b = a
        .transform(|[x, y, z]| [x, y, if x > 5. { z + 0.5 } else { z }])
        .unwrap();
    assert!(compare(&a, &fins(), None, 0).unwrap().unchanged);
    let c = compare(&a, &b, None, 60).unwrap();
    assert_eq!(c.changed_groups, ["tip"]);
    close(c.forward.unwrap().maximum, 0.5);
    close(c.reverse.unwrap().maximum, 0.5);
    assert_eq!(c.bounds_change.unwrap(), [[0.; 3], [0., 0., 0.5]]);
    let tip = Region::Group { name: "tip".into() };
    close(
        compare(&a, &b, Some(&tip), 10)
            .unwrap()
            .forward
            .unwrap()
            .mean,
        0.5,
    );
    let sail = Region::Group {
        name: "sail".into(),
    };
    assert!(compare(&a, &b, Some(&sail), 10).unwrap().unchanged);
    let inside = Region::Box {
        min: [0.25, 0.25, -1.],
        max: [0.75, 0.75, 1.],
    };
    assert!(compare(&a, &b, Some(&inside), 10).unwrap().unchanged);
    let around = Region::Box {
        min: [6., 0., 0.],
        max: [9., 3., 2.],
    };
    let c = compare(&a, &b, Some(&around), 10).unwrap();
    assert_eq!(c.changed_groups, ["tip"]);
    close(c.reverse.unwrap().maximum, 0.5);
}

#[test]
fn checks_are_ordered_and_units_are_explicit() {
    let mesh = fins();
    let checks: Vec<Check> = serde_json::from_value(json!([
        {"name":"two fins","part":"wing","measure":{"kind":"shell_count"},"target":{"min":2,"max":2},"units":"","required":true},
        {"name":"volume","part":"wing","measure":{"kind":"volume"},"target":{"value":1,"tolerance":0.1},"units":"cm^3","required":true},
        {"name":"span","part":"wing","measure":{"kind":"extent","direction":[1,0,0]},"target":{"min":7,"max":9},"units":"mm","required":true},
        {"name":"lost","part":"tail","measure":{"kind":"surface_area"},"target":{"min":1,"max":9},"units":"cm^2","required":true},
        {"name":"budget","part":"wing","measure":{"kind":"self_intersection","pair_budget":0},"target":{"min":0,"max":0},"units":"","required":true},
        {"name":"mirror","part":"wing","measure":{"kind":"symmetry_maximum","plane":{"origin":[0,0,0],"normal":[0,0,1]},"samples":12},"target":{"min":0,"max":1},"units":"cm","required":false}
    ])).unwrap();
    let serialized = serde_json::to_string(&checks).unwrap();
    let checks: Vec<Check> = serde_json::from_str(&serialized).unwrap();
    let results = run_checks([("wing", &mesh)], "cm", &checks);
    use Status::*;
    assert_eq!(
        results.iter().map(|r| r.status).collect::<Vec<_>>(),
        [
            Pass,
            Inapplicable,
            Inapplicable,
            NoEvidence,
            NoEvidence,
            Fail
        ]
    );
    let sampled = results[5].evidence.as_ref().unwrap();
    assert_eq!(sampled.accuracy, Accuracy::Sampled);
    assert_eq!(sampled.samples, Some(12));
    assert!(sampled.points.is_some());
    println!("checks={}", serde_json::to_string(&results).unwrap());
}

#[test]
fn checks_distinguish_surface_distance_from_solid_clearance() {
    let a = cube();
    let b = shift(&a, [1.75, 0., 0.]);
    let check = |name: &str, measure| Check {
        name: name.into(),
        part: "body".into(),
        measure,
        target: Target::Range { min: 0., max: 0. },
        units: "m".into(),
        required: true,
    };
    let checks = [
        check(
            "on surface",
            Measure::Distance {
                other: "insert".into(),
            },
        ),
        check(
            "no penetration",
            Measure::Clearance {
                other: "insert".into(),
            },
        ),
        check(
            "missing mate",
            Measure::Distance {
                other: "cap".into(),
            },
        ),
    ];
    let results = run_checks([("body", a.as_ref()), ("insert", &b)], "m", &checks);
    assert_eq!(results[0].status, Status::Pass);
    assert_eq!(
        results[0].evidence.as_ref().unwrap().accuracy,
        Accuracy::Exact
    );
    assert_eq!(results[1].status, Status::Fail);
    let estimate = results[1].evidence.as_ref().unwrap();
    assert_eq!(estimate.value, -0.25);
    assert_eq!(estimate.accuracy, Accuracy::Sampled);
    assert_eq!(results[2].status, Status::NoEvidence);
}

#[test]
fn scene_rays_return_the_original_polygon_and_part_from_multiple_threads() {
    let a = cube();
    let b = shift(&a, [0., 0., 4.]);
    let scene = RayScene::build([("low", a.as_ref()), ("high", &b)]).unwrap();
    std::thread::scope(|s| {
        for (z, name, distance) in [(7., "high", 2.), (2., "low", 1.)] {
            let scene = &scene;
            s.spawn(move || {
                let hit = scene.cast_ray([0., 0., z], [0., 0., -2.]).unwrap().unwrap();
                assert_eq!(hit.part, name);
                assert_eq!(hit.face, 1);
                assert_eq!(hit.distance, distance);
                assert_eq!(hit.normal, Z);
            });
        }
    });
    let hit = scene.closest_point([3., 0., 4.]).unwrap().unwrap();
    assert_eq!(hit.part, "high");
    assert_eq!(hit.point, [1., 0., 4.]);
    assert_eq!(hit.normal, X);
    assert!(scene.cast_ray([3., 0., 4.], Z).unwrap().is_none());
    assert!(
        scene
            .cast_ray([0.; 3], [0.; 3])
            .unwrap_err()
            .contains("nonzero")
    );
}
