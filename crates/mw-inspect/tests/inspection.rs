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
    assert_eq!(d.winding_conflicts.len(), 2);
    assert_eq!(d.winding_conflicts[0].edge, [0, 1]);
    assert_eq!(d.winding_conflicts[0].faces, [0, 1]);
    assert_eq!(d.winding_conflicts[1].edge, [1, 2]);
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

#[test]
fn crossing_within_one_face_is_not_an_internal_joint() {
    let bow = Mesh::from_faces(
        vec![[0.; 3], [3., 2., 0.], [0., 2., 0.], [2., 0., 0.]],
        &[vec![0, 1, 2, 3]],
    )
    .unwrap();
    assert!(matches!(
        describe(&bow, Some(1)).unwrap().self_intersection,
        IntersectionTest::Checked {
            first_pair: Some([0, 0])
        }
    ));
}

fn joined(a: &Mesh, b: &Mesh) -> Mesh {
    let mut builder = MeshBuilder::default();
    builder.append(a).unwrap();
    builder.append(b).unwrap();
    builder.finish().unwrap()
}

#[test]
fn separate_coplanar_quads_with_nearly_parallel_diagonals() {
    let left = Mesh::from_faces(
        vec![[-3., -2., 1.], [-1., -2., 1.], [-1., 0., 1.], [-3., 0., 1.]],
        &[vec![0, 1, 2, 3]],
    )
    .unwrap();
    let x = 0.4999999999999998;
    let right = Mesh::from_faces(
        vec![[-0.5, 0.5, 1.], [x, 0.5, 1.], [x, 1.5, 1.], [-0.5, 1.5, 1.]],
        &[vec![0, 1, 2, 3]],
    )
    .unwrap();
    for (first, second) in [(&left, &right), (&right, &left)] {
        let r = relate(first, second, 0.).unwrap();
        close(r.distance, 0.5_f64.sqrt());
        assert_eq!(r.contact, Contact::Separate { gap: r.distance });
        let d = describe(&joined(first, second), Some(6)).unwrap();
        assert!(matches!(
            d.self_intersection,
            IntersectionTest::Checked { first_pair: None }
        ));
    }
}

#[test]
fn coplanar_edges_cross_where_rounding_tilts_the_computed_normal() {
    // Thin triangles in the plane y = 9x/8. Rounding makes Z, a direction
    // inside that plane, the largest component of the edges' cross product.
    let h = 2f64.powi(-53);
    let f = |x: f64, z: f64| [x, 9. * x / 8., z * h / 16.];
    let a = Mesh::from_faces(
        vec![f(-0.25, 0.), f(0.25 + 4. * h, 26.), f(-0.25, -5.)],
        &[vec![0, 1, 2]],
    )
    .unwrap();
    let b = Mesh::from_faces(
        vec![
            f(-0.125 - 2. * h, 0.),
            f(0.1875 - 4. * h, 29.),
            f(0.1875 - 4. * h, 24.),
        ],
        &[vec![0, 1, 2]],
    )
    .unwrap();
    for (first, second) in [(&a, &b), (&b, &a)] {
        let r = relate(first, second, 0.).unwrap();
        assert_eq!(r.distance, 0.);
        assert_eq!(r.contact, Contact::Touching);
    }
}

#[test]
fn nearly_parallel_coplanar_edges_cross_without_a_rounding_gap() {
    // Two thin triangles cross without containing any of each other's vertices.
    let h = 1e-16;
    let a = Mesh::from_faces(
        vec![[-3., -h, 0.], [3., -h, 0.], [0., 5. * h, 0.]],
        &[vec![0, 1, 2]],
    )
    .unwrap();
    let b = a.transform(|[x, y, z]| [x, -y, z]).unwrap();
    let r = relate(&a, &b, 0.).unwrap();
    assert_eq!(r.distance, 0.);
    assert_eq!(r.contact, Contact::Touching);
    let d = describe(&joined(&a, &b), Some(1)).unwrap();
    assert!(matches!(
        d.self_intersection,
        IntersectionTest::Checked {
            first_pair: Some([0, 1])
        }
    ));
}

#[test]
fn two_tangencies_do_not_bound_an_occupied_interval() {
    let base = cube();
    let prism = |cx, cy| {
        base.transform(|[x, y, z]| [cx + (x - y) * 0.5, cy + (x + y) * 0.5, z])
            .unwrap()
    };
    let pair = joined(&prism(-4., 1.), &prism(4., -1.));
    let middle = base.transform(|[x, y, z]| [x, 1.5 * y + 0.5, z]).unwrap();
    for (a, b) in [(&pair, &middle), (&middle, &pair)] {
        let r = relate(a, b, 0.).unwrap();
        assert_eq!(r.distance, 2.);
        assert_eq!(r.contact, Contact::Separate { gap: 2. });
    }
}

#[test]
fn an_open_component_does_not_erase_a_closed_interior() {
    let inner = cube();
    let outer = inner.transform(|p| p.map(|x| 2. * x)).unwrap();
    let sheet = Mesh::from_faces(
        vec![[5., 0., 1.], [6., 0., 1.], [5., 1., 1.]],
        &[vec![0, 1, 2]],
    )
    .unwrap();
    let combined = joined(&outer, &sheet);
    for x in [0., 2.] {
        let b = shift(&inner, [x, 0., 0.]);
        let r = relate(&combined, &b, 0.).unwrap();
        assert_eq!(
            r.contact,
            Contact::Overlapping {
                estimated_depth: 3. - x
            }
        );
        assert!(r.overlap_samples > 0);
    }
    assert_eq!(relate(&combined, &sheet, 0.).unwrap().distance, 0.);
    let mut indices = outer.indices().to_vec();
    indices[..4].reverse();
    let inconsistent = Mesh::new(
        outer.positions().to_vec(),
        indices,
        outer.face_offsets().to_vec(),
        Default::default(),
        vec![],
    )
    .unwrap();
    let checks = [Check {
        name: "gap".into(),
        part: "outer".into(),
        measure: Measure::Clearance {
            other: "inner".into(),
        },
        target: Target::Range { min: 1., max: 1. },
        units: "m".into(),
        required: true,
    }];
    for (mesh, status) in [
        (&combined, Status::Fail),
        (&inconsistent, Status::NoEvidence),
    ] {
        let result = &run_checks([("outer", mesh), ("inner", inner.as_ref())], "m", &checks)[0];
        assert_eq!(result.status, status);
    }
}

#[test]
fn contact_area_counts_partial_and_duplicate_coverage() {
    let a = cube();
    for (size, y, area) in [(1., 1., 2.), (0.5, 0., 1.)] {
        let b = a
            .transform(|[i, j, k]| [1. + size * (1. + i), y + size * j, size * k])
            .unwrap();
        assert_eq!(relate(&a, &b, 0.).unwrap().contact_area, [area; 2]);
        assert_eq!(
            relate(&a, &joined(&b, &b), 0.).unwrap().contact_area[0],
            area
        );
    }
    let tri =
        Mesh::from_faces(vec![[0.; 3], [1., 0., 5.], [0., 1., 1.]], &[vec![0, 1, 2]]).unwrap();
    let checks = [Check {
        name: "contact".into(),
        part: "a".into(),
        measure: Measure::ContactArea {
            other: "b".into(),
            tolerance: 0.,
        },
        target: Target::Around {
            value: 27f64.sqrt() / 2.,
            tolerance: 1e-12,
        },
        units: "m^2".into(),
        required: true,
    }];
    let result = &run_checks([("a", &tri), ("b", &tri)], "m", &checks)[0];
    assert_eq!(result.status, Status::Pass);
    assert_eq!(result.evidence.as_ref().unwrap().accuracy, Accuracy::Exact);

    let flat = Mesh::from_faces(vec![[0.; 3], X, [0., 1., 0.]], &[vec![0, 1, 2]]).unwrap();
    let tilted = flat.transform(|[x, y, _]| [x, y, x * 1e-16]).unwrap();
    assert_eq!(relate(&flat, &tilted, 0.).unwrap().contact_area, [0.; 2]);

    let b = shift(&a, [2., 1., 0.]);
    let mut checks = checks;
    checks[0].measure = Measure::ContactArea {
        other: "b".into(),
        tolerance: 0.1,
    };
    let result = &run_checks([("a", a.as_ref()), ("b", &b)], "m", &checks)[0];
    let estimate = result.evidence.as_ref().unwrap();
    assert_eq!(estimate.accuracy, Accuracy::Sampled);
    assert!(estimate.samples.unwrap() > 0 && estimate.value > 2.);
}

#[test]
fn preview_includes_the_boundary_but_excludes_a_near_miss() {
    let square = Mesh::from_faces(
        vec![[0.; 3], X, [1., 1., 0.], [0., 1., 0.]],
        &[vec![0, 1, 2, 3]],
    )
    .unwrap();
    let back = square
        .transform(|[x, y, _]| [8. * x - 4., 8. * y - 4., -1.])
        .unwrap();
    let scene = RayScene::build([("square", &square), ("back", &back)]).unwrap();
    let cast = |x| {
        scene
            .cast_ray([x, 3.5, 1.], [-3., -3., -1.])
            .unwrap()
            .unwrap()
    };
    assert_eq!(cast(3.).part, "square");
    close(cast(3.).distance, 19f64.sqrt());
    assert_eq!(cast(3. - 1e-12).part, "back");
}

#[test]
fn section_touching_at_first_vertex_keeps_both_areas() {
    let a = cube();
    let rotated = a.transform(|[x, y, z]| [-x, -y, z]).unwrap();
    let b = shift(&a, [2., 2., 0.]);
    for first in [a.as_ref(), &rotated] {
        let mesh = joined(first, &b);
        assert_eq!(section(&mesh, plane(Z)).unwrap().area, Some(8.));
    }
    let duplicated = section(&joined(&a, &a), plane(Z)).unwrap();
    assert_eq!(duplicated.area, Some(0.));
    let crossing = section(&joined(&a, &shift(&a, [1., 1., 0.])), plane(Z)).unwrap();
    assert_eq!(crossing.area, Some(6.));
    let slanted = a
        .transform(|[x, y, z]| [0.7 * (x + y), 0.7 * (y - x), z])
        .unwrap();
    let ambiguous = joined(&a, &slanted);
    let checks = [Check {
        name: "area".into(),
        part: "cut".into(),
        measure: Measure::SectionArea { plane: plane(Z) },
        target: Target::Range { min: 0., max: 8. },
        units: "m^2".into(),
        required: true,
    }];
    assert_eq!(
        run_checks([("cut", &ambiguous)], "m", &checks)[0].status,
        Status::NoEvidence
    );
}

#[test]
fn outside_edits_cannot_move_a_clipped_polygons_internal_diagonal() {
    let a = Mesh::new(
        vec![[-2., -2., 0.], [2., -2., 0.], [2., 2., 0.], [-2., 2., 0.]],
        vec![0, 1, 2, 3],
        vec![0, 4],
        [("plate".into(), vec![0])].into(),
        vec![],
    )
    .unwrap();
    let region = Region::Box {
        min: [-1.; 3],
        max: [1.; 3],
    };
    let edit = |edge| {
        a.transform(|[x, y, z]| [if x > 0. { edge } else { x }, y, z])
            .unwrap()
    };
    let c = compare(&a, &edit(4.), Some(&region), 100).unwrap();
    assert!(c.unchanged);
    assert!(c.changed_groups.is_empty());
    let c = compare(&a, &edit(0.5), Some(&region), 1).unwrap();
    assert!(!c.unchanged);
    assert_eq!(c.changed_groups, ["plate"]);
}

#[test]
fn clipped_concave_face_has_two_disconnected_patches() {
    let u = Mesh::from_faces(
        vec![
            [-3., -2., 0.],
            [3., -2., 0.],
            [3., 2., 0.],
            [1., 2., 0.],
            [1., -1., 0.],
            [-1., -1., 0.],
            [-1., 2., 0.],
            [-3., 2., 0.],
        ],
        &[(0..8).collect()],
    )
    .unwrap();
    let region = Region::Box {
        min: [-2., 0., -1.],
        max: [2., 1., 1.],
    };
    let wider = u
        .transform(|[x, y, z]| [if x == 3. { 5. } else { x }, y, z])
        .unwrap();
    assert!(compare(&u, &wider, Some(&region), 0).unwrap().unchanged);
    let c = compare(&u, &shift(&u, [0., 0., 0.5]), Some(&region), 24).unwrap();
    close(c.forward.unwrap().maximum, 0.5);
    close(c.reverse.unwrap().maximum, 0.5);
}

#[test]
fn group_selection_retains_nested_group_membership() {
    let a = Mesh::new(
        vec![[0.; 3], X, [0., 1., 0.], [1., 1., 0.]],
        vec![0, 1, 2, 1, 3, 2],
        vec![0, 3, 6],
        [("panel".into(), vec![0, 1]), ("tip".into(), vec![1])].into(),
        vec![],
    )
    .unwrap();
    let b = a.transform(|[x, y, _]| [x, y, x * y]).unwrap();
    for name in ["panel", "tip"] {
        let c = compare(&a, &b, Some(&Region::Group { name: name.into() }), 6).unwrap();
        assert_eq!(c.changed_groups, ["panel", "tip"]);
    }
}

#[test]
fn small_projections_are_independent_of_large_translation() {
    let a = Mesh::from_faces(
        vec![[0., 1e9, 0.], [1., 1e9, 0.], [1., 1e9, 1.], [0., 1e9, 1.]],
        &[vec![0, 1, 2, 3]],
    )
    .unwrap();
    let b = shift(&a, [2., 0., 0.]);
    let direction = [1e-6, 1., 0.];
    let expected = 1e-6 / (1. + 1e-12_f64).sqrt();
    close(extent(&a, None, direction).unwrap().length, expected);
    close(
        directional_distance(&a, None, &b, None, direction).unwrap(),
        expected,
    );
}

#[test]
fn an_enclosing_box_keeps_the_evaluated_diagonal_of_a_warped_face() {
    let skin = |indices| {
        Mesh::new(
            vec![[0.; 3], X, [1.; 3], [0., 1., 0.]],
            indices,
            vec![0, 4],
            [("skin".into(), vec![0])].into(),
            vec![],
        )
        .unwrap()
    };
    let (a, b) = (skin(vec![0, 1, 2, 3]), skin(vec![1, 2, 3, 0]));
    let region = Region::Box {
        min: [-1.; 3],
        max: [2.; 3],
    };
    let c = compare(&a, &b, Some(&region), 24).unwrap();
    assert!(!c.unchanged);
    assert_eq!(c.changed_groups, ["skin"]);
    assert!(c.forward.unwrap().maximum > 0.3);
}

fn block(min: Point, max: Point) -> Mesh {
    cube()
        .transform(|p| std::array::from_fn(|k| if p[k] < 0. { min[k] } else { max[k] }))
        .unwrap()
}

#[test]
fn unrelated_rays_cannot_certify_clearance_of_an_enclosed_shell() {
    let mut a = block([0.; 3], [4.; 3]);
    for k in 0..3 {
        let mut delta = [0.; 3];
        delta[k] = 4.;
        a = joined(&a, &block(delta, delta.map(|x| x + 4.)));
    }
    let b = joined(&block([1.; 3], [2.; 3]), &block([6.; 3], [7.; 3]));
    let checks = [
        Measure::Distance { other: "b".into() },
        Measure::Clearance { other: "b".into() },
    ]
    .map(|measure| Check {
        name: "gap".into(),
        part: "a".into(),
        measure,
        target: Target::Range { min: 1., max: 1. },
        units: "m".into(),
        required: true,
    });
    for (x, y) in [(&a, &b), (&b, &a)] {
        let results = run_checks([("a", x), ("b", y)], "m", &checks);
        assert_eq!(results[0].status, Status::Pass);
        assert_eq!(results[1].status, Status::NoEvidence);
    }
}

#[test]
fn a_ray_along_a_shared_wall_is_not_solid_overlap() {
    let a = joined(&block([0.; 3], [1.; 3]), &block([0., 0., 2.], [3., 1., 3.]));
    let b = joined(
        &block([1., 0., 0.], [2., 1., 1.]),
        &block([-1., 2., 3.], [0., 3., 4.]),
    );
    for (x, y) in [(&a, &b), (&b, &a)] {
        let r = relate(x, y, 0.).unwrap();
        assert_eq!(r.contact, Contact::Touching);
        assert_eq!(r.contact_area, [1.; 2]);
    }
}

const P: Point = [0.7, 0., -0.7];
const Q: Point = [0., 0.5, -0.5];
const R: Point = [0.175, 0.125, -0.3]; // (P + Q) / 4

#[test]
fn coplanar_overlap_beyond_a_shared_edge_is_an_intersection() {
    let m = Mesh::from_faces(vec![[0.; 3], P, Q, R], &[vec![0, 1, 2], vec![1, 0, 3]]).unwrap();
    assert!(matches!(
        describe(&m, Some(1)).unwrap().self_intersection,
        IntersectionTest::Checked {
            first_pair: Some([0, 1])
        }
    ));
}

#[test]
fn coplanar_contact_is_clipped_on_both_sides() {
    let a = Mesh::from_faces(vec![[0.; 3], P, Q], &[vec![0, 1, 2]]).unwrap();
    let b = Mesh::from_faces(
        vec![P.map(|x| x / 4.), Q.map(|x| x / 4.), R],
        &[vec![0, 1, 2]],
    )
    .unwrap();
    for (x, y) in [(&a, &b), (&b, &a)] {
        let r = relate(x, y, 0.).unwrap();
        assert_eq!(r.contact_samples, [0; 2]);
        for area in r.contact_area {
            close(area, 0.175 * 0.125 * 3f64.sqrt() / 2.);
        }
    }
}

#[test]
fn opposite_skinny_triangles_have_no_average_normal() {
    let m = Mesh::new(
        vec![
            [0.; 3],
            [2., 1.9, 0.],
            [2.1, 2., 0.],
            Z,
            [2., 1.9, 1.],
            [2.1, 2., 1.],
        ],
        vec![0, 1, 2, 4, 3, 5],
        vec![0, 3, 6],
        [("both".into(), vec![0, 1]), ("first".into(), vec![0])].into(),
        vec![],
    )
    .unwrap();
    assert!(normal_angle(&m, "both", &m, "first").is_err());
}

#[test]
fn a_clipped_away_arm_cannot_extend_the_retained_patch() {
    let rim = |x| {
        Mesh::new(
            vec![
                [-3., -3., 0.],
                [x, -3., 0.],
                [x, -1., 0.],
                [-1., -1., 0.],
                [-1., 1., 0.],
                [2., 1., 0.],
                [2., 3., 0.],
                [-3., 3., 0.],
            ],
            (0..8).collect(),
            vec![0, 8],
            [("rim".into(), vec![0])].into(),
            vec![],
        )
        .unwrap()
    };
    let region = Region::Box {
        min: [0., 0., -1.],
        max: [1., 4., 1.],
    };
    let a = rim(2.);
    for b in [&a, &rim(-0.5)] {
        let c = compare(&a, b, Some(&region), 24).unwrap();
        assert_eq!(c.before_bounds.unwrap().min, [0., 1., 0.]);
        assert_eq!(c.after_bounds.unwrap().max, [1., 3., 0.]);
        assert_eq!(c.bounds_change, Some([[0.; 3]; 2]));
        assert!(c.unchanged);
        assert!(c.changed_groups.is_empty());
    }
}

#[test]
fn rays_starting_on_a_face_hit_it_at_zero_for_either_direction() {
    let m = block([0.; 3], [1.; 3]);
    let scene = RayScene::build([("box", &m)]).unwrap();
    for direction in [[1., 0., -0.3], [10., 0., -3.], [1., 0.2, 0.4], [5., 1., 2.]] {
        let hit = scene
            .cast_ray([0.25, 0.75, 1.], direction)
            .unwrap()
            .unwrap();
        assert_eq!((hit.face, hit.distance), (1, 0.));
    }
}

#[test]
fn coplanar_edges_with_odd_multiplicity_survive_sectioning() {
    let m = Mesh::from_faces(vec![[0.; 3], X, [0., 1., 0.]], &vec![vec![0, 1, 2]; 3]).unwrap();
    let cut = section(&m, plane(Z)).unwrap();
    assert_eq!(cut.area, Some(0.5));
    assert_eq!(cut.loops.len(), 1);
}

#[test]
fn a_front_facing_hit_is_not_the_far_side_of_a_wall() {
    // Two open sheets that both face up enclose no material between them.
    let sheets = Mesh::from_faces(
        vec![
            [0.; 3],
            X,
            [0., 1., 0.],
            [0., 0., 1.],
            [1., 0., 1.],
            [0., 1., 1.],
        ],
        &[vec![0, 1, 2], vec![3, 4, 5]],
    )
    .unwrap();
    let t = wall_thickness(&sheets, 2).unwrap();
    assert_eq!((t.minimum, t.hits), (None, 0));
}

#[test]
fn a_group_listing_a_face_twice_counts_it_once() {
    let m = Mesh::new(
        vec![[0.; 3], X, [0., 1., 0.]],
        vec![0, 1, 2],
        vec![0, 3],
        [("twice".into(), vec![0, 0])].into(),
        vec![],
    )
    .unwrap();
    assert_eq!(describe(&m, None).unwrap().groups["twice"].face_count, 1);
    let checks: Vec<Check> = serde_json::from_value(json!([
        {"name":"one face","part":"m","measure":{"kind":"face_count","group":"twice"},"target":{"min":1,"max":1},"units":"","required":true}
    ]))
    .unwrap();
    assert_eq!(
        run_checks([("m", &m)], "mm", &checks)[0].status,
        Status::Pass
    );
}

#[test]
fn splitting_a_shared_edge_changes_an_enclosing_region() {
    let corners = vec![[0.; 3], X, [1., 1., 0.], [0., 1., 0.]];
    let joined = Mesh::from_faces(corners.clone(), &[vec![0, 1, 2], vec![0, 2, 3]]).unwrap();
    // The same two triangles, numbered differently, still share the edge.
    let renumbered = Mesh::from_faces(
        vec![X, [0.; 3], [1., 1., 0.], [0., 1., 0.]],
        &[vec![1, 0, 2], vec![1, 2, 3]],
    )
    .unwrap();
    // Duplicate both ends of the shared edge. Nothing moves. One shell becomes two.
    let mut split_corners = corners;
    split_corners.extend([[0.; 3], [1., 1., 0.]]);
    let split = Mesh::from_faces(split_corners, &[vec![0, 1, 2], vec![4, 5, 3]]).unwrap();
    let region = Region::Box {
        min: [-1.; 3],
        max: [2.; 3],
    };
    assert!(
        compare(&joined, &renumbered, Some(&region), 8)
            .unwrap()
            .unchanged
    );
    let c = compare(&joined, &split, Some(&region), 8).unwrap();
    assert!(!c.unchanged);
    assert!(c.changed_groups.is_empty());
    assert_eq!(c.forward.unwrap().maximum, 0.);
    assert_eq!(c.reverse.unwrap().maximum, 0.);
}
