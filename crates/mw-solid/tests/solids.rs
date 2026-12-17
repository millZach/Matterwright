use mw_core::{Artifact, Operation, Recipe, Registry, RunStats, Session};
use mw_geom::{Crease, Mesh};
use serde_json::{Value, json};
use std::{
    f64::consts::TAU,
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

fn run(nodes: Value) -> (Result<Arc<Mesh>, String>, RunStats) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "solid-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&path).unwrap();
    let mut registry = Registry::default();
    mw_geom::register(&mut registry).unwrap();
    mw_solid::register(&mut registry).unwrap();
    registry
        .register(Operation {
            name: "tagged",
            description: "Give one face two group names and an edge crease.",
            version: 1,
            params: vec![],
            inputs: &["mesh"],
            repeat_last: false,
            output: "mesh",
            evaluate: |_, inputs| {
                let src = &inputs[0];
                let mut groups = src.face_groups().clone();
                groups.insert("base".into(), vec![0]);
                Mesh::new(
                    src.positions().to_vec(),
                    src.indices().to_vec(),
                    src.face_offsets().to_vec(),
                    groups,
                    vec![Crease {
                        edge: [0, 3],
                        sharpness: 1.,
                    }],
                )
            },
        })
        .unwrap();
    let mut session = Session::open(&path, registry, Session::<Mesh>::DEFAULT_BUDGET).unwrap();
    let recipe: Recipe =
        serde_json::from_value(json!({"nodes":nodes,"outputs":{"result":"out"}})).unwrap();
    let result = session
        .prepare(recipe)
        .and_then(|scene| session.evaluate(&scene, "result"));
    fs::remove_dir_all(path).unwrap();
    (result.map_err(|e| e.to_string()), session.stats().clone())
}

fn evaluate(nodes: Value) -> Arc<Mesh> {
    let mesh = run(nodes).0.unwrap();
    assert!(mesh.edge_topology().is_closed());
    assert!(mesh.faces().all(|f| f.len() == 3));
    mesh
}

fn volume(mesh: &Mesh) -> f64 {
    mesh.measure().volume.unwrap()
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-10 * expected.abs(),
        "{actual} != {expected}"
    );
}

fn bytes(mesh: &Mesh) -> Vec<u8> {
    let mut data = vec![];
    mesh.encode(&mut data).unwrap();
    data
}

fn refusal(nodes: Value, fragments: &[&str]) {
    let error = run(nodes).0.unwrap_err();
    for fragment in fragments {
        assert!(error.contains(fragment), "missing {fragment:?} in {error}");
    }
}

#[test]
fn bore_keeps_both_sources_and_is_reproducible() {
    let n = 23;
    let nodes = json!({
        "blank":{"op":"box","params":{"size":[6,4,2]}},
        "plate":{"op":"tagged","inputs":["blank"]},
        "drill":{"op":"cylinder","params":{"height":4,"segments":n}},
        "out":{"op":"difference","inputs":["plate","drill"]}
    });
    let mesh = evaluate(nodes.clone());
    let area = f64::from(n) * (TAU / f64::from(n)).sin() / 2.;
    close(volume(&mesh), 48. - 2. * area);
    let groups = mesh.face_groups();
    assert_eq!(groups["base"], groups["z_min"]);
    assert!(mesh.creases().is_empty());
    assert!(groups["start"].is_empty() && groups["end"].is_empty());
    assert!(!groups["side"].is_empty());
    let normals = mesh.face_normals();
    for (i, f) in mesh.faces().enumerate() {
        let normal = normals[i];
        let p = mesh.positions()[f[0] as usize];
        if groups["side"].contains(&(i as u32)) {
            assert!((normal[0] * p[0] + normal[1] * p[1]) < -0.9);
            for &index in f {
                let [x, y, _] = mesh.positions()[index as usize];
                close(x.hypot(y), 1.);
            }
        } else {
            let k = normal.iter().position(|x| x.abs() == 1.).unwrap();
            let group = ["x_min", "x_max", "y_min", "y_max", "z_min", "z_max"]
                [2 * k + usize::from(normal[k] > 0.)];
            assert!(groups[group].contains(&(i as u32)));
        }
    }
    assert_eq!(bytes(&mesh), bytes(&evaluate(nodes)));
}

fn boxes(op: &str, offset: f64, scale: f64) -> Value {
    json!({
        "a":{"op":"box","params":{"size":[2.*scale,2.*scale,2.*scale]}},
        "b":{"op":"translate","inputs":["a"],"params":{"offset":[offset*scale,0,0]}},
        "out":{"op":op,"inputs":["a","b"]}
    })
}

#[test]
fn exact_overlap_disjoint_shells_and_empty_results() {
    assert_eq!(volume(&evaluate(boxes("union", 1., 1.))), 8. + 8. - 4.);
    assert_eq!(volume(&evaluate(boxes("intersection", 1., 1.))), 4.);
    let separate = evaluate(boxes("union", 3., 1.));
    assert_eq!(volume(&separate), 16.);
    assert_eq!(
        separate
            .edge_topology()
            .connected_shells()
            .into_iter()
            .max(),
        Some(1)
    );
    refusal(boxes("intersection", 3., 1.), &["empty", "volume"]);
    refusal(boxes("difference", 0., 1.), &["empty", "volume"]);
}

#[test]
fn repeated_cutters_and_disconnected_stock_keep_the_untouched_end() {
    let mesh = evaluate(json!({
        "part":{"op":"box","params":{"size":[6,2,1]}},
        "end":{"op":"translate","inputs":["part"],"params":{"offset":[10,0,0]}},
        "stock":{"op":"join","inputs":["part","end"]},
        "slot":{"op":"box","params":{"size":[1,1,2]}},
        "offset":{"op":"translate","inputs":["slot"],"params":{"offset":[2,0,0]}},
        "out":{"op":"difference","inputs":["stock","slot","offset"]}
    }));
    assert_eq!(volume(&mesh), 22.);
    assert_eq!(mesh.bounds().max, [13., 1., 0.5]);
    assert_eq!(
        mesh.edge_topology().connected_shells().into_iter().max(),
        Some(1)
    );
}

#[test]
fn cavity_wall_winds_toward_the_void_and_can_be_trimmed() {
    let half = evaluate(json!({
        "outer":{"op":"box","params":{"size":[4,4,4]}},
        "inner":{"op":"box","params":{"size":[2,2,2]}},
        "hollow":{"op":"difference","inputs":["outer","inner"]},
        "out":{"op":"trim","inputs":["hollow"],"params":{"normal":[1,2,-4]}}
    }));
    close(volume(&half), (64. - 8.) / 2.);
    assert!(!half.face_groups()["cut"].is_empty());
    let normals = half.face_normals();
    for &face in &half.face_groups()["cut"] {
        let [x, y, z] = normals[face as usize];
        close(-x - 2. * y + 4. * z, 21_f64.sqrt());
    }
}

#[test]
fn keep_the_normal_side_and_tag_only_the_cut() {
    let sphere = evaluate(json!({"s":{"op":"sphere"},"out":{"op":"union","inputs":["s"]}}));
    let half = evaluate(json!({
        "s":{"op":"sphere"},
        "out":{"op":"trim","inputs":["s"],"params":{"normal":[0,0,-7],"group":"equator"}}
    }));
    close(volume(&half), volume(&sphere) / 2.);
    assert_eq!(half.bounds().max[2], 0.);
    let cap = &half.face_groups()["equator"];
    assert!(!cap.is_empty());
    assert!(half.face_groups()["north"].is_empty());
    assert!(!half.face_groups()["south"].is_empty());
    for (i, f) in half.faces().enumerate() {
        assert_eq!(
            cap.contains(&(i as u32)),
            f.iter().all(|&v| half.positions()[v as usize][2] == 0.)
        );
    }
    for x in [0., -5e8] {
        let offset = evaluate(json!({
            "a":{"op":"box"},
            "b":{"op":"translate","inputs":["a"],"params":{"offset":[x,0,0]}},
            "out":{"op":"trim","inputs":["b"],"params":{"point":[x+0.25,9,1],"normal":[2,0,0]}}
        }));
        assert_eq!(volume(&offset), 0.25);
        assert_eq!(offset.bounds().min[0], x + 0.25);
        assert!(!offset.face_groups()["cut"].is_empty());
    }
    let tangent = evaluate(json!({
        "a":{"op":"box"},
        "out":{"op":"trim","inputs":["a"],"params":{"point":[0,0,-0.5]}}
    }));
    assert_eq!(volume(&tangent), 1.);
    assert!(tangent.face_groups()["cut"].is_empty());
    assert!(!tangent.face_groups()["z_min"].is_empty());
    refusal(
        json!({
            "a":{"op":"box"},
            "out":{"op":"trim","inputs":["a"],"params":{"point":[0,0,0.5]}}
        }),
        &["empty"],
    );
}

#[test]
fn trim_preserves_small_tilt() {
    let tilt = 1e-8;
    let result = evaluate(json!({
        "a":{"op":"box"},
        "out":{"op":"trim","inputs":["a"],"params":{"normal":[tilt,0,1]}}
    }));
    assert!(!result.face_groups()["cut"].is_empty());
    for &i in &result.face_groups()["cut"] {
        let start = result.face_offsets()[i as usize] as usize;
        for &v in &result.indices()[start..start + 3] {
            let [x, _, z] = result.positions()[v as usize];
            assert!((z + tilt * x).abs() < 1e-12, "{x}, {z}");
        }
    }
}

#[test]
fn hull_of_concave_prism_separate_shells_and_open_sheets() {
    let prism = evaluate(json!({
        "angle":{"op":"extrude","params":{"profile":[[0,0,0],[2,0,0],[2,1,0],[1,1,0],[1,2,0],[0,2,0]],"height":3}},
        "out":{"op":"hull","inputs":["angle"]}
    }));
    assert_eq!(volume(&prism), 3. * (4. - 0.5));
    let mut joined = boxes("join", 3., 1.);
    joined["pair"] = joined["out"].take();
    joined["out"] = json!({"op":"hull","inputs":["pair"]});
    assert_eq!(volume(&evaluate(joined)), 20.);
    let sheets = evaluate(json!({
        "a":{"op":"grid"},
        "b":{"op":"translate","inputs":["a"],"params":{"offset":[0,0,3]}},
        "out":{"op":"hull","inputs":["a","b"]}
    }));
    assert_eq!(volume(&sheets), 3.);
    refusal(
        json!({"a":{"op":"grid"},"out":{"op":"hull","inputs":["a"]}}),
        &["noncoplanar"],
    );
}

#[test]
fn reject_open_inward_and_intersecting_inputs_by_position() {
    refusal(
        json!({
            "a":{"op":"grid"},"out":{"op":"trim","inputs":["a"]}
        }),
        &["input 1", "4 boundary edges"],
    );
    refusal(
        json!({
            "a":{"op":"box"},"b":{"op":"cylinder","params":{"caps":false}},
            "out":{"op":"difference","inputs":["a","b"]}
        }),
        &["input 2", "64 boundary edges"],
    );
    refusal(
        json!({
            "a":{"op":"box"},"b":{"op":"flip","inputs":["a"]},
            "out":{"op":"union","inputs":["a","a","b"]}
        }),
        &["input 3", "inward"],
    );
    refusal(
        json!({
            "a":{"op":"box"},"b":{"op":"translate","inputs":["a"],"params":{"offset":[0.5,0,0]}},
            "pair":{"op":"join","inputs":["a","b"]},"out":{"op":"union","inputs":["pair"]}
        }),
        &["input 1", "self-intersection"],
    );
    refusal(
        json!({
            "a":{"op":"box","params":{"size":[3,3,3]}},"b":{"op":"box"},
            "c":{"op":"flip","inputs":["b"]},
            "d":{"op":"translate","inputs":["c"],"params":{"offset":[4,0,0]}},
            "pair":{"op":"join","inputs":["a","d"]},"out":{"op":"union","inputs":["pair"]}
        }),
        &["input 1", "shell 2", "inward"],
    );
    refusal(
        json!({
            "a":{"op":"box"},"out":{"op":"trim","inputs":["a"],"params":{"normal":[0,0,0]}}
        }),
        &["normal", "nonzero"],
    );
    refusal(
        json!({
            "a":{"op":"box"},
            "pair":{"op":"repeat","inputs":["a"],"params":{"offset":[1,1,1]}},
            "pinch":{"op":"weld","inputs":["pair"]},
            "out":{"op":"union","inputs":["pinch"]}
        }),
        &["input 1", "pinched vertex"],
    );
}

#[test]
fn translated_reversed_shell_is_not_a_cavity() {
    refusal(
        json!({
            "body":{"op":"box","params":{"size":[2,2,2]}},
            "plate":{"op":"box","params":{"size":[1,1,0.003]}},
            "flipped":{"op":"flip","inputs":["plate"]},
            "above":{"op":"translate","inputs":["flipped"],"params":{"offset":[0,0,1.004]}},
            "pair":{"op":"join","inputs":["body","above"]},
            "far":{"op":"translate","inputs":["pair"],"params":{"offset":[5e8,0,0]}},
            "out":{"op":"union","inputs":["far"]}
        }),
        &["input 1", "shell 2", "inward"],
    );
}

#[test]
fn translated_hull_keeps_every_corner() {
    let hull = evaluate(json!({
        "a":{"op":"box"},
        "far":{"op":"translate","inputs":["a"],"params":{"offset":[5e6,0,0]}},
        "out":{"op":"hull","inputs":["far"]}
    }));
    assert_eq!(hull.face_count(), 12);
    assert_eq!(volume(&hull), 1.);
    assert!(hull.positions().contains(&[5e6 + 0.5, 0.5, 0.5]));
}

#[test]
fn hull_keeps_all_outer_corners_of_widely_separated_boxes() {
    for inputs in [["left", "right"], ["right", "left"]] {
        let hull = evaluate(json!({
            "box":{"op":"box","params":{"size":[1,1,2]}},
            "left":{"op":"translate","inputs":["box"],"params":{"offset":[-250000,0,0]}},
            "right":{"op":"translate","inputs":["box"],"params":{"offset":[250000,0,0]}},
            "out":{"op":"hull","inputs":inputs}
        }));
        for x in [-250_000.5, 250_000.5] {
            for y in [-0.5, 0.5] {
                for z in [-1., 1.] {
                    assert!(
                        hull.positions().contains(&[x, y, z]),
                        "missing {x}, {y}, {z}"
                    );
                }
            }
        }
        assert_eq!(volume(&hull), 1_000_002.);
    }
}

#[test]
fn translated_union_preserves_the_gap_and_original_vertices() {
    let mut nodes = json!({
        "a":{"op":"box","params":{"size":[2,2,0.01]}},
        "base":{"op":"translate","inputs":["a"],"params":{"offset":[5e8,0,0]}},
        "top":{"op":"translate","inputs":["base"],"params":{"offset":[0,0,0.0101]}},
        "out":{"op":"union","inputs":["base","top"]}
    });
    let plates = evaluate(nodes.clone());
    assert_eq!(
        plates.edge_topology().connected_shells().into_iter().max(),
        Some(1)
    );
    close(volume(&plates), 0.08);
    nodes["out"]["op"] = json!("join");
    let original = run(nodes).0.unwrap();
    assert_eq!(plates.vertex_count(), original.vertex_count());
    for p in original.positions() {
        assert!(
            plates
                .positions()
                .iter()
                .any(|q| p.map(f64::to_bits) == q.map(f64::to_bits))
        );
    }
}

#[test]
fn trim_uses_the_same_plane_for_distant_coplanar_points() {
    for point in [[0.; 3], [1e9; 3]] {
        let half = evaluate(json!({
            "cube":{"op":"box","params":{"size":[1e-5,1e-5,1e-5]}},
            "out":{"op":"trim","inputs":["cube"],"params":{"normal":[3,5,-8],"point":point}}
        }));
        close(volume(&half), 5e-16);
    }
}

#[test]
fn refuse_edge_and_point_contacts_at_the_producing_operation() {
    for offset in [[1, 1, 0], [1, 1, 1]] {
        refusal(
            json!({
                "a":{"op":"box"},
                "b":{"op":"translate","inputs":["a"],"params":{"offset":offset}},
                "out":{"op":"union","inputs":["a","b"]}
            }),
            &[
                "union in node out",
                "result surface touches or crosses itself, as when shells meet at an edge or point",
            ],
        );
    }
    refusal(
        json!({
            "a":{"op":"box"},
            "b":{"op":"cylinder","params":{"height":2,"segments":8,"bottom_radius":0.5,"top_radius":0.5}},
            "out":{"op":"difference","inputs":["a","b"]}
        }),
        &[
            "difference in node out",
            "result surface touches or crosses itself, as when shells meet at an edge or point",
        ],
    );
}

#[test]
fn full_face_contact_tangent_cutter_and_scale_extremes() {
    for scale in [1e-6, 1., 1e6] {
        close(
            volume(&evaluate(boxes("union", 2., scale))),
            16. * scale.powi(3),
        );
        close(
            volume(&evaluate(boxes("intersection", 1., scale))),
            4. * scale.powi(3),
        );
        let tangent = evaluate(json!({
            "block":{"op":"box","params":{"size":[2.*scale,2.*scale,2.*scale]}},
            "tool":{"op":"cylinder","params":{"height":4.*scale,"bottom_radius":scale,"top_radius":scale}},
            "at_edge":{"op":"translate","inputs":["tool"],"params":{"offset":[2.*scale,0,0]}},
            "out":{"op":"difference","inputs":["block","at_edge"]}
        }));
        close(volume(&tangent), 8. * scale.powi(3));
        assert!(tangent.face_groups()["side"].is_empty());
    }
}

#[test]
#[ignore = "release memory and time measurement in a separate test process"]
fn large_difference() {
    let (result, stats) = run(json!({
        "a":{"op":"sphere","params":{"segments":400,"rings":251}},
        "b":{"op":"translate","inputs":["a"],"params":{"offset":[0.75,0,0]}},
        "out":{"op":"difference","inputs":["a","b"]}
    }));
    let mesh = result.unwrap();
    let op = stats.operations.last().unwrap();
    assert_eq!(op.operation, "difference");
    println!(
        "{} triangles out, {} ns for difference, {:?} peak bytes",
        mesh.face_count(),
        op.elapsed_ns,
        stats.peak_memory_bytes
    );
    assert!(mesh.edge_topology().is_closed());
}
