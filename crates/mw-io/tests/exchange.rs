use mw_core::{Id, Recipe, Registry, Session, Settings};
use mw_geom::{Crease, Mesh, Point};
use mw_io::{ExportOptions, ExportReport, Format, Part, export_glb, import, verify_glb};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, time::Instant};

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> (Self, Session<Mesh>) {
        let path = std::env::current_dir()
            .unwrap()
            .join(format!("mw-io-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let mut registry = Registry::default();
        mw_geom::register(&mut registry).unwrap();
        let session = Session::open(&path, registry, 0).unwrap();
        (Self(path), session)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn id() -> Id {
    Id::try_from("42".repeat(32)).unwrap()
}

fn extras(raw: &gltf::json::Extras) -> Value {
    serde_json::from_str(raw.as_ref().unwrap().get()).unwrap()
}

fn distance(a: Point, b: Point) -> f64 {
    a.into_iter().zip(b).fold(0., |d, (x, y)| d.hypot(x - y))
}

#[test]
fn saved_scene_reopens_in_meters_and_imported_calls_rebuild() {
    let (project, mut session) = Project::new("assembly");
    let recipe: Recipe = serde_json::from_value(json!({
        "settings":{"units":"mm"},
        "nodes":{
            "base":{"op":"box","params":{"size":[1000,2000,3000]}},
            "post":{"op":"cylinder","params":{"segments":8,"bottom_radius":250,"top_radius":200,"height":500}},
            "lift":{"op":"translate","inputs":["post"],"params":{"offset":[1500,250,750]}}
        },
        "outputs":{"plate":"base","pin":"lift"}
    })).unwrap();
    let scene = session.prepare(recipe).unwrap();
    let revision = session.save_revision(&scene, None).unwrap();
    let plate = session.evaluate(&scene, "plate").unwrap();
    let pin = session.evaluate(&scene, "pin").unwrap();
    let parts = [
        Part {
            name: "plate",
            node: scene.parts()["plate"],
            mesh: &plate,
        },
        Part {
            name: "pin",
            node: scene.parts()["pin"],
            mesh: &pin,
        },
    ];
    let opts = ExportOptions::default();
    let exported = export_glb(&parts, scene.settings(), revision, opts).unwrap();
    let file = project.0.join("assembly.glb");
    fs::write(&file, &exported.bytes).unwrap();
    let bytes = fs::read(file).unwrap();
    assert_eq!(
        bytes,
        export_glb(&parts, scene.settings(), revision, opts)
            .unwrap()
            .bytes
    );
    let reopened = verify_glb(&bytes, &parts, scene.settings(), opts).unwrap();
    assert!(reopened.matches && reopened.parts.iter().all(|p| p.found && p.matches));
    assert_eq!(reopened.parts[0].triangles, 12);
    assert_eq!(reopened.parts[1].triangles, 28);
    assert_eq!(
        reopened.parts[0].bounds.as_ref().unwrap().min,
        [-500., -1000., -1500.]
    );
    assert_eq!(
        reopened.parts[1].bounds.as_ref().unwrap().max,
        [1750., 500., 1000.]
    );
    assert_eq!(
        reopened.parts[0].groups,
        ["x_max", "x_min", "y_max", "y_min", "z_max", "z_min"]
    );
    assert_eq!(reopened.parts[1].groups, ["end", "side", "start"]);
    println!(
        "export {}",
        serde_json::to_string(&exported.report).unwrap()
    );

    let gltf = gltf::Gltf::from_slice(&bytes).unwrap();
    let asset = &gltf.as_json().asset;
    assert_eq!(extras(&asset.extras)["revision"], json!(revision));
    assert_eq!(extras(&asset.extras)["up_axis"], "+Z");
    assert_eq!(extras(&asset.extras)["units"], "mm");
    assert!(asset.generator.as_ref().unwrap().contains("Matterwright"));
    assert_eq!(
        (
            gltf.nodes().len(),
            gltf.meshes().len(),
            gltf.materials().len()
        ),
        (2, 2, 1)
    );
    assert_eq!((gltf.textures().len(), gltf.cameras().len()), (0, 0));
    for (i, node) in gltf.default_scene().unwrap().nodes().enumerate() {
        let mesh = node.mesh().unwrap();
        assert_eq!(node.name(), Some(parts[i].name));
        assert_eq!(mesh.name(), node.name());
        assert_eq!(extras(node.extras())["node"], json!(parts[i].node));
        let mut names = Vec::new();
        let mut triangles = 0;
        let mut max = [f32::NEG_INFINITY; 3];
        for primitive in mesh.primitives() {
            names.push(
                extras(primitive.extras())["face_group"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            );
            assert_eq!(primitive.material().name(), Some("Neutral"));
            let reader = primitive.reader(|_| gltf.blob.as_deref());
            let positions: Vec<_> = reader.read_positions().unwrap().collect();
            let indices: Vec<_> = reader.read_indices().unwrap().into_u32().collect();
            triangles += indices.len() / 3;
            let t = node.transform().matrix()[3];
            for index in indices {
                for k in 0..3 {
                    max[k] = max[k].max(positions[index as usize][k] + t[k]);
                }
            }
        }
        assert_eq!(triangles, [12, 28][i]);
        assert_eq!(names, reopened.parts[i].groups);
        assert_eq!(max, [[0.5, 1.5, 1.], [1.75, 1., 0.]][i]);
    }

    let imported = import(Format::Glb, &bytes).unwrap();
    println!(
        "import {}",
        serde_json::to_string(&imported.report).unwrap()
    );
    assert_eq!(
        imported.report.source.to_string(),
        blake3::hash(&bytes).to_string()
    );
    assert_eq!(
        (imported.report.units, imported.report.up_axis),
        (Some("m"), Some("+Z"))
    );
    assert!(imported.report.dropped.contains("material: Neutral"));
    assert!(imported.report.dropped.contains("NORMAL"));
    for provenance in ["asset extras: revision", "node extras: node"] {
        assert!(imported.report.dropped.contains(provenance));
    }
    let mut recipe = Recipe::default();
    recipe
        .inputs
        .insert("assembly".into(), imported.report.source);
    for (i, part) in imported.parts.into_iter().enumerate() {
        assert_eq!(part.name, parts[i].name);
        recipe.outputs.insert(part.name.clone(), part.name.clone());
        recipe.nodes.insert(part.name, part.call);
    }
    let rebuilt = session.prepare(recipe).unwrap();
    for (part, check) in parts.iter().zip(&reopened.parts) {
        let mesh = session.evaluate(&rebuilt, part.name).unwrap();
        assert_eq!(mesh.face_count(), check.triangles);
        for &p in part.mesh.positions() {
            assert!(
                mesh.positions()
                    .iter()
                    .any(|q| distance(p, q.map(|x| x / 0.001)) <= check.worst_rounding_error)
            );
        }
    }
    let missing = verify_glb(
        &bytes,
        &[Part {
            name: "missing",
            ..parts[0]
        }],
        scene.settings(),
        opts,
    )
    .unwrap();
    assert!(!missing.matches && !missing.parts[0].found);
    assert_eq!(missing.unexpected, ["pin", "plate"]);

    // A same-named mesh cannot stand in for a missing node name on delivery.
    let mut altered = gltf::binary::Glb::from_slice(&bytes).unwrap();
    let mut root: Value = serde_json::from_slice(&altered.json).unwrap();
    root["nodes"][0].as_object_mut().unwrap().remove("name");
    altered.json = serde_json::to_vec(&root).unwrap().into();
    let check = verify_glb(&altered.to_vec().unwrap(), &parts, scene.settings(), opts).unwrap();
    assert!(!check.matches && !check.parts[0].matches && check.parts[1].matches);
}

#[test]
fn distant_asymmetric_open_parts_preserve_detail_and_require_a_scale() {
    let mesh = Mesh::from_faces(
        vec![
            [1000000.011, 0., 3.],
            [1000000.013, 0., 3.],
            [1000000.012, 0.004, 3.],
            [1000000.021, 0., 3.],
            [1000000.025, 0., 3.],
            [1000000.023, 0.002, 3.01],
        ],
        &[vec![0, 1, 2], vec![3, 4, 5]],
    )
    .unwrap();
    let parts = [Part {
        name: "fins",
        mesh: &mesh,
        node: id(),
    }];
    let settings = Settings {
        units: "custom".into(),
    };
    let mut opts = ExportOptions::default();
    assert!(
        export_glb(&parts, &settings, id(), opts)
            .unwrap_err()
            .contains("unknown units")
    );
    opts.meters_per_unit = Some(1.);
    let export = export_glb(&parts, &settings, id(), opts).unwrap();
    let error = export.report.parts[0].worst_rounding_error;
    assert!(error > 0. && error < 2e-9, "{error}");
    let imported = import(Format::Glb, &export.bytes).unwrap();
    let call = &imported.parts[0].call;
    let positions: Vec<Point> = serde_json::from_value(call.params["vertices"].clone()).unwrap();
    assert_eq!(call.params["faces"], json!([[0, 1, 2], [3, 4, 5]]));
    for (p, q) in mesh.positions().iter().zip(positions) {
        assert!(distance(*p, q) <= error);
    }
    let mut corrupt = export.bytes;
    let start = 28 + u32::from_le_bytes(corrupt[12..16].try_into().unwrap()) as usize;
    // Change one position, leaving the accessor min/max unchanged.
    corrupt[start + 24..start + 28].copy_from_slice(&7f32.to_le_bytes());
    let check = verify_glb(&corrupt, &parts, &settings, opts).unwrap();
    assert!(!check.matches && !check.parts[0].matches);
}

#[test]
fn creases_and_angle_split_normals_and_overlaps_draw_once() {
    for (angle, crease, expected) in [
        (None, false, 6),
        (Some(89.), false, 6),
        (Some(100.), true, 6),
        (Some(100.), false, 4),
    ] {
        let mesh = Mesh::new(
            vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            vec![0, 1, 2, 1, 0, 3],
            vec![0, 3, 6],
            [
                ("a".into(), vec![0]),
                ("b".into(), vec![0]),
                ("empty".into(), vec![]),
            ]
            .into(),
            if crease {
                vec![Crease {
                    edge: [1, 0],
                    sharpness: 0.1,
                }]
            } else {
                vec![]
            },
        )
        .unwrap();
        let opts = ExportOptions {
            smooth_angle_degrees: angle,
            ..Default::default()
        };
        let export = export_glb(
            &[Part {
                name: "fold",
                mesh: &mesh,
                node: id(),
            }],
            &Settings::default(),
            id(),
            opts,
        )
        .unwrap();
        let check = &export.report.parts[0];
        assert_eq!(check.groups, ["a", "b", "empty"]);
        assert_eq!(check.triangles, 2);
        let gltf = gltf::Gltf::from_slice(&export.bytes).unwrap();
        let mesh = gltf.meshes().next().unwrap();
        let mut primitives = mesh.primitives();
        let p = primitives.next().unwrap();
        assert_eq!(extras(p.extras())["face_group"], "a");
        assert_eq!(
            extras(primitives.next().unwrap().extras())["face_group"],
            Value::Null
        );
        assert!(primitives.next().is_none());
        let normals: Vec<_> = p
            .reader(|_| gltf.blob.as_deref())
            .read_normals()
            .unwrap()
            .collect();
        assert_eq!(normals.len(), expected);
        let c = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(
            normals[0],
            if expected == 6 {
                [0., 1., 0.]
            } else {
                [0., c, -c]
            }
        );
    }
}

#[test]
fn a_closed_fan_cannot_smooth_around_a_sharp_edge() {
    let crease = Crease {
        edge: [0, 1],
        sharpness: 1.,
    };
    for (height, angle, creases, pairs) in [
        (1., 180., vec![crease], [(0, 3), (2, 4)]),
        (0.1, 120., vec![], [(2, 6), (1, 7)]),
    ] {
        let mesh = Mesh::new(
            vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., height]],
            vec![0, 2, 1, 0, 1, 3, 1, 2, 3, 0, 3, 2],
            vec![0, 3, 6, 9, 12],
            Default::default(),
            creases,
        )
        .unwrap();
        let part = Part {
            name: "tetrahedron",
            mesh: &mesh,
            node: id(),
        };
        let opts = ExportOptions {
            smooth_angle_degrees: Some(angle),
            ..Default::default()
        };
        let export = export_glb(&[part], &Settings::default(), id(), opts).unwrap();
        let gltf = gltf::Gltf::from_slice(&export.bytes).unwrap();
        let primitive = gltf.meshes().next().unwrap().primitives().next().unwrap();
        let reader = primitive.reader(|_| gltf.blob.as_deref());
        let indices: Vec<_> = reader.read_indices().unwrap().into_u32().collect();
        let normals: Vec<_> = reader.read_normals().unwrap().collect();
        for (a, b) in pairs {
            assert_ne!(indices[a], indices[b]);
            assert_ne!(normals[indices[a] as usize], normals[indices[b] as usize]);
        }
    }
}

#[test]
fn triangle_orientation_must_survive_storage() {
    let settings = Settings { units: "mm".into() };
    let opts = ExportOptions::default();
    for y in [300.00001, 300., 301.] {
        let mesh = Mesh::from_faces(
            vec![[0.; 3], [1000., 3000., 0.], [100., y, 0.]],
            &[vec![0, 1, 2]],
        )
        .unwrap();
        let parts = [Part {
            name: "sliver",
            mesh: &mesh,
            node: id(),
        }];
        let export = export_glb(&parts, &settings, id(), opts);
        if y == 301. {
            let mut bytes = export.unwrap().bytes;
            let start = 28 + u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
            bytes[start..start + 8].rotate_left(4);
            assert!(!verify_glb(&bytes, &parts, &settings, opts).unwrap().matches);
        } else {
            let error = export.unwrap_err();
            assert!(error.contains("face 0"), "{error}");
        }
    }
}

#[test]
fn undefined_smooth_normals_and_non_finite_stored_normals_are_rejected() {
    let mesh = Mesh::from_faces(
        vec![[0.; 3], [1., 0., 0.], [0., 1., 0.]],
        &[vec![0, 1, 2], vec![2, 1, 0]],
    )
    .unwrap();
    let parts = [Part {
        name: "sheet",
        mesh: &mesh,
        node: id(),
    }];
    let settings = Settings::default();
    let smooth = ExportOptions {
        smooth_angle_degrees: Some(180.),
        ..Default::default()
    };
    assert!(
        export_glb(&parts, &settings, id(), smooth)
            .unwrap_err()
            .contains("undefined normal")
    );
    let opts = ExportOptions::default();
    let mut bytes = export_glb(&parts, &settings, id(), opts).unwrap().bytes;
    let start = 28 + u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    // Two triangles of indices, one interleaved vertex, then the next position.
    let normal = start + 24 + 24 + 12;
    bytes[normal..normal + 4].copy_from_slice(&f32::NAN.to_le_bytes());
    for error in [
        verify_glb(&bytes, &parts, &settings, opts).unwrap_err(),
        import(Format::Glb, &bytes).unwrap_err(),
    ] {
        assert!(
            error.contains("non-finite NORMAL") && error.contains("element 1"),
            "{error}"
        );
    }
}

#[test]
fn collinear_source_is_refused_for_every_starting_corner() {
    let mut points = vec![[-1., -3., 0.], [-10., -30., 0.], [-0.03, -0.09, 0.]];
    for _ in 0..3 {
        let mesh = Mesh::from_faces(points.clone(), &[vec![0, 1, 2]]).unwrap();
        let part = Part {
            name: "line",
            node: id(),
            mesh: &mesh,
        };
        let error = export_glb(
            &[part],
            &Settings::default(),
            id(),
            ExportOptions::default(),
        )
        .unwrap_err();
        assert!(error.contains("face 0"), "{error}");
        points.rotate_left(1);
    }
}

// Two index triples followed by four interleaved POSITION/NORMAL pairs.
fn edited_square(edit: impl FnOnce(&mut Value, &mut [u8])) -> Result<ExportReport, String> {
    let mesh = Mesh::from_faces(
        vec![[0.; 3], [2., 0., 0.], [2., 2., 0.], [0., 2., 0.]],
        &[vec![0, 1, 2], vec![2, 3, 0]],
    )
    .unwrap();
    let parts = [Part {
        name: "tile",
        node: id(),
        mesh: &mesh,
    }];
    let settings = Settings::default();
    let opts = ExportOptions::default();
    let bytes = export_glb(&parts, &settings, id(), opts).unwrap().bytes;
    let mut glb = gltf::binary::Glb::from_slice(&bytes).unwrap();
    let mut root = serde_json::from_slice(&glb.json).unwrap();
    edit(&mut root, glb.bin.as_mut().unwrap().to_mut());
    glb.json = serde_json::to_vec(&root).unwrap().into();
    verify_glb(&glb.to_vec().unwrap(), &parts, &settings, opts)
}

#[test]
fn reopen_measures_drawn_corners_even_when_bounds_agree() {
    let report = edited_square(|_, bin| bin[48..52].fill(0)).unwrap();
    let part = &report.parts[0];
    assert!(!report.matches && !part.matches);
    assert_eq!(part.worst_rounding_error, 1.);
    assert!(part.tolerance < 1e-14);
    assert!(
        edited_square(|_, bin| bin[..12].rotate_left(4))
            .unwrap()
            .matches
    );
}

#[test]
fn reopen_accounts_for_reflection_through_the_surface() {
    for reverse in [false, true] {
        let report = edited_square(|root, bin| {
            root["nodes"][0]["scale"] = json!([1, -1, 1]);
            if reverse {
                for face in bin[..24].as_chunks_mut::<12>().0 {
                    face[4..].rotate_left(4);
                }
                for vertex in bin[24..].as_chunks_mut::<24>().0 {
                    vertex[16..20].copy_from_slice(&(-1f32).to_le_bytes());
                }
            }
        })
        .unwrap();
        assert_eq!(report.matches, reverse);
    }
}

#[test]
fn reopen_refuses_active_deformation() {
    let error = edited_square(|root, _| {
        root["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"translation":[10,0,0]}));
        root["scenes"][0]["nodes"] = json!([0, 1]);
        root["skins"] = json!([{"joints":[1]}]);
        root["nodes"][0]["skin"] = json!(0);
    })
    .unwrap_err();
    assert!(
        error.contains("cannot verify") && error.contains("skin"),
        "{error}"
    );
    for (mesh, node) in [(1, None), (0, Some(1)), (1, Some(0))] {
        let result = edited_square(|root, _| {
            root["meshes"][0]["primitives"][0]["targets"] = json!([{"POSITION":0}]);
            root["meshes"][0]["weights"] = json!([mesh]);
            if let Some(weight) = node {
                root["nodes"][0]["weights"] = json!([weight]);
            }
        });
        if node == Some(0) {
            assert!(result.unwrap().matches);
        } else {
            let error = result.unwrap_err();
            assert!(
                error.contains("cannot verify") && error.contains("POSITION morph"),
                "{error}"
            );
        }
    }
}

#[test]
fn reopen_requires_float_vec3_unit_normals() {
    for error in [
        edited_square(|r, _| r["accessors"][1]["type"] = json!("SCALAR")).unwrap_err(),
        edited_square(|r, _| r["accessors"][1]["componentType"] = json!(5123)).unwrap_err(),
        edited_square(|_, bin| bin[36..48].fill(0)).unwrap_err(),
        edited_square(|_, bin| bin[40..44].copy_from_slice(&1.01f32.to_le_bytes())).unwrap_err(),
    ] {
        assert!(error.contains("NORMAL"), "{error}");
    }
}

#[test]
#[ignore = "run alone in release mode to measure lifetime peak working set"]
fn million_triangles() {
    let (_project, mut session) = Project::new("large");
    let recipe: Recipe = serde_json::from_value(json!({
        "nodes":{"sheet":{"op":"grid","params":{"x_divisions":1000,"y_divisions":500}}},
        "outputs":{"sheet":"sheet"}
    }))
    .unwrap();
    let scene = session.prepare(recipe).unwrap();
    let revision = session.save_revision(&scene, None).unwrap();
    let mesh = session.evaluate(&scene, "sheet").unwrap();
    let parts = [Part {
        name: "sheet",
        node: scene.parts()["sheet"],
        mesh: &mesh,
    }];
    let start = Instant::now();
    let export = export_glb(&parts, scene.settings(), revision, ExportOptions::default()).unwrap();
    let elapsed = start.elapsed();
    assert_eq!(export.report.parts[0].triangles, 1_000_000);
    println!(
        "export + reopen {elapsed:?}, {} bytes, peak bytes {:?}",
        export.bytes.len(),
        session.stats().peak_memory_bytes
    );
}
