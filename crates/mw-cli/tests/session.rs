use mw_core::{Artifact, CacheSource, Kind, Recipe, Registry, Session, Value};
use mw_geom::{Bounds, Measurements, Mesh};
use serde_json::json;
use std::{fs, path::PathBuf, sync::Arc};

struct Project(PathBuf);

impl Project {
    fn new(test: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mw-{test}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn open(&self, budget: usize) -> Session<Mesh> {
        let mut registry = Registry::default();
        mw_geom::register(&mut registry).unwrap();
        Session::open(&self.0, registry, budget).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn block() -> Recipe {
    serde_json::from_str(include_str!("../../../examples/box.recipe.json")).unwrap()
}

#[test]
fn empty_settings_use_the_same_units_as_omitted_settings() {
    let mut json = json!({"nodes":{"x":{"op":"box"}}, "outputs":{"part":"x"}});
    let omitted: Recipe = serde_json::from_value(json.clone()).unwrap();
    json["settings"] = json!({});
    let empty: Recipe = serde_json::from_value(json).unwrap();
    assert_eq!(empty.settings, omitted.settings);
    assert_eq!(empty.settings.units, "m");
}

#[test]
fn box_is_exact_and_the_memory_budget_controls_reuse() {
    let project = Project::new("budget");
    let mut session = project.open(1 << 20);
    let scene = session.prepare(block()).unwrap();
    assert_eq!(
        scene.parts()["body"].to_string(),
        "fb44605ec0f2cbf8e574e840d330422baa6d340b06d36107f46896e5273bf441"
    );
    assert_eq!(fs::read_dir(project.0.join("objects")).unwrap().count(), 0);
    let mesh = session.evaluate(&scene, "body").unwrap();
    assert_eq!(
        mesh.measure(),
        Measurements {
            vertex_count: 8,
            face_count: 6,
            bounds: Bounds {
                min: [-1., -2., 0.],
                max: [1., 2., 6.]
            },
            surface_area: 88.,
            volume: Some(48.),
        }
    );
    assert!(Arc::ptr_eq(
        &mesh,
        &session.evaluate(&scene, "body").unwrap()
    ));
    assert_eq!(
        session.stats().operations.last().unwrap().source,
        CacheSource::Memory
    );
    let mut tiny = project.open(mesh.byte_size() - 1);
    let scene = tiny.prepare(block()).unwrap();
    for _ in 0..2 {
        assert_eq!(mesh, tiny.evaluate(&scene, "body").unwrap());
        assert_eq!(
            tiny.stats().operations.last().unwrap().source,
            CacheSource::Disk
        );
    }
}

#[test]
fn only_the_preparing_session_can_use_a_scene() {
    let project = Project::new("owner");
    let mut owner = project.open(0);
    let scene = owner.prepare(block()).unwrap();
    owner.evaluate(&scene, "body").unwrap();
    let mut empty = Session::<Mesh>::open(&project.0, Registry::default(), 0).unwrap();
    assert!(empty.save_revision(&scene, None).is_err());
    assert!(empty.evaluate(&scene, "body").is_err());
    assert!(empty.stats().operations.is_empty());
    let mut shared = project.open(1 << 20);
    let local = shared.prepare(scene.recipe()).unwrap();
    shared.evaluate(&local, "body").unwrap();
    assert_eq!(shared.stats().operations[0].source, CacheSource::Disk);
    assert!(shared.evaluate(&scene, "body").is_err());
}

#[test]
fn extreme_box_measurements_stay_in_range() {
    let project = Project::new("extremes");
    let mut session = project.open(0);
    for [x, y, z] in [[1e-90; 3], [1e90; 3], [4e102; 3], [1e200, 1e-200, 1e-200]] {
        let recipe = serde_json::from_value(json!({
            "nodes":{"b":{"op":"box","params":{"size":[x, y, z]}}},
            "outputs":{"body":"b"}
        }))
        .unwrap();
        let scene = session.prepare(recipe).unwrap();
        let m = session.evaluate(&scene, "body").unwrap().measure();
        assert!((m.surface_area / (2. * (x * y + y * z + z * x)) - 1.).abs() < 1e-14);
        assert!((m.volume.unwrap() / (x * y * z) - 1.).abs() < 1e-14);
    }
}

#[test]
fn rotation_preserves_direction_at_extreme_scales_and_whole_turns() {
    let project = Project::new("rotation");
    let mut session = project.open(0);
    let mut rotate = |axis: [f64; 3], angle: f64| {
        let recipe = serde_json::from_value(json!({
            "nodes":{
                "b":{"op":"box"},
                "r":{"op":"rotate","inputs":["b"],"params":{"axis":axis,"angle":angle}}
            },
            "outputs":{"body":"r"}
        }))
        .unwrap();
        let scene = session.prepare(recipe).unwrap();
        session.evaluate(&scene, "body").unwrap()
    };
    let expected = rotate([1., 1., 0.], 180.);
    for x in [f64::from_bits(1), f64::MAX] {
        assert_eq!(rotate([x, x, 0.], 180.), expected);
    }
    let z = [0., 0., 1.];
    assert_eq!(rotate(z, 360. * 2_f64.powi(53)), rotate(z, 0.));
}

#[test]
fn script_names_and_spelling_do_not_change_identity_but_float_bits_do() {
    let project = Project::new("hash");
    let mut session = project.open(0);
    let mut recipe: Recipe = serde_json::from_value(json!({
        "nodes":{"x":{"op":"box"},"y":{"op":"translate","inputs":["x"]}},
        "outputs":{"part":"y"}
    }))
    .unwrap();
    let original = session.prepare(recipe.clone()).unwrap();
    let expected = original.parts()["part"];
    assert!(original.recipe().nodes["x"].version.is_some());
    recipe
        .nodes
        .get_mut("x")
        .unwrap()
        .params
        .insert("size".into(), json!([1.0, 1, 1]));
    let mut call = recipe.nodes.remove("y").unwrap();
    call.location = Some("script:1".into());
    call.params.insert("offset".into(), json!([0, 0, 0]));
    recipe.nodes.insert("z".into(), call);
    recipe.outputs = [("renamed".into(), "z".into())].into();
    assert_eq!(
        project.open(0).prepare(recipe.clone()).unwrap().parts()["renamed"],
        expected
    );
    recipe
        .nodes
        .get_mut("z")
        .unwrap()
        .params
        .insert("offset".into(), json!([0, -0.0, 0]));
    assert_ne!(
        session.prepare(recipe).unwrap().parts()["renamed"],
        expected
    );
}

#[test]
fn out_of_range_numbers_retain_call_and_affected_parts() {
    let input = r#"{"nodes":{
        "x":{"op":"box","params":{"size":[1,2,1e309]},"location":"model:9"},
        "y":{"op":"translate","inputs":["x"]}},"outputs":{"body":"x","copy":"y"}}"#;
    let error = Recipe::read_json(std::io::Cursor::new(input)).unwrap_err();
    assert_eq!(error.name, "x");
    assert_eq!(error.operation, "box");
    assert_eq!(error.parts, ["body", "copy"]);
    assert_eq!(error.location.as_deref(), Some("model:9"));
    assert_eq!(error.node, None);
    assert!(error.message.contains("number out of range"));
}

#[test]
fn bad_parameters_report_operation_affected_parts_id_and_source() {
    let project = Project::new("errors");
    let mut session = project.open(0);
    let mut recipe = block();
    recipe.outputs.insert("also".into(), "block".into());
    let node = recipe.nodes.get_mut("block").unwrap();
    node.location = Some("model:12".into());
    node.params.insert("size".into(), json!([1, -1, 2]));
    let scene = session.prepare(recipe.clone()).unwrap();
    let err = session.evaluate(&scene, "body").unwrap_err();
    assert_eq!(err.parts, ["also", "body"]);
    assert_eq!(err.operation, "box");
    assert_eq!(err.node, Some(scene.node("block").unwrap().id));
    assert_eq!(err.location.as_deref(), Some("model:12"));
    assert!(err.to_string().contains("size"));
    recipe
        .nodes
        .get_mut("block")
        .unwrap()
        .params
        .insert("size".into(), json!([1, 2]));
    let invalid = session.prepare(recipe).unwrap_err();
    assert_eq!(invalid.operation, "box");
    assert_eq!(invalid.parts, ["also", "body"]);
    assert_eq!(invalid.name, "block");
    assert_eq!(invalid.node, None);
    let mut cycle = block();
    cycle.nodes.get_mut("raised").unwrap().inputs[0] = "raised".into();
    assert!(
        session
            .prepare(cycle)
            .unwrap_err()
            .message
            .contains("cycle")
    );
}

#[test]
fn revisions_reopen_large_literals_and_diff_only_changed_parts() {
    let project = Project::new("revisions");
    let mut session = project.open(0);
    let mut recipe = block();
    let mut raw = session.registry().get("mesh").unwrap().call();
    let points: Vec<_> = (0..200).map(|i| [i as f64, (i % 2) as f64, 0.]).collect();
    raw.params.insert("vertices".into(), json!(points));
    raw.params.insert("faces".into(), json!([[0, 1, 2]]));
    recipe.nodes.insert("patch".into(), raw);
    recipe.outputs.insert("fin".into(), "patch".into());
    let first = session.prepare(recipe).unwrap();
    let Value::Literal { literal } = first.node("patch").unwrap().params["vertices"] else {
        panic!("large literal was not stored")
    };
    let other = Project::new("other");
    assert!(other.open(0).save_revision(&first, None).is_err());
    let mut edited = first.recipe();
    assert_eq!(
        edited.nodes["patch"].params["vertices"],
        json!({"literal": literal})
    );
    edited.inputs.insert("points".into(), literal);
    let before = session.save_revision(&first, None).unwrap();
    edited
        .nodes
        .get_mut("raised")
        .unwrap()
        .params
        .insert("offset".into(), json!([0, 0, 5]));
    let second = session.prepare(edited).unwrap();
    let after = session.save_revision(&second, Some(before)).unwrap();
    drop(session);
    let mut next = project.open(0);
    let parent = next.store().revision(before).unwrap();
    let child = next.store().revision(after).unwrap();
    assert_eq!(child.parent, Some(before));
    assert_eq!(child.inputs["points"], literal);
    assert_eq!(child.settings.units, "mm");
    assert_eq!(child.diff(&parent), ["body".to_owned()].into());
    let restored = next.reopen(after).unwrap();
    assert_eq!(restored.parts(), second.parts());
    let fin = next.evaluate(&restored, "fin").unwrap();
    assert_eq!(fin.positions(), points);
    assert_eq!(fin.measure().volume, None);
    assert_eq!(fs::read_dir(project.0.join("literals")).unwrap().count(), 1);
}

#[test]
fn omitted_and_explicit_large_defaults_save_the_same_revision() {
    let project = Project::new("defaults");
    let mut reg = Registry::<Mesh>::default();
    reg.register(mw_core::Operation {
        name: "sample",
        version: 1,
        description: "test",
        inputs: &[],
        repeat_last: false,
        output: "mesh",
        params: vec![mw_core::Parameter {
            name: "points",
            kind: Kind::Points,
            unit: "scene",
            default: Some(Value::Points(vec![[0.; 3]; 200])),
        }],
        evaluate: |_, _| unreachable!(),
    })
    .unwrap();
    let mut session = Session::open(&project.0, reg, 0).unwrap();
    let mut recipe = Recipe::default();
    recipe
        .nodes
        .insert("x".into(), session.registry().get("sample").unwrap().call());
    recipe.outputs.insert("part".into(), "x".into());
    let mut without_defaults = recipe.clone();
    without_defaults.nodes.get_mut("x").unwrap().params.clear();
    let omitted = session.prepare(without_defaults).unwrap();
    assert!(matches!(
        omitted.node("x").unwrap().params["points"],
        Value::Literal { .. }
    ));
    let id = session.save_revision(&omitted, None).unwrap();
    let reopened = session.reopen(id).unwrap();
    assert_eq!(id, session.save_revision(&reopened, None).unwrap());
    let explicit = session.prepare(recipe).unwrap();
    assert_eq!(id, session.save_revision(&explicit, None).unwrap());
}

#[test]
fn invalid_defaults_cannot_enter_the_registry() {
    let mut reg = Registry::<Mesh>::default();
    for (kind, value) in [
        (Kind::Float, Value::Float(f64::NAN)),
        (Kind::Integer, Value::Float(2.0)),
        (Kind::Boolean, Value::Integer(1)),
        (Kind::Text, Value::Boolean(true)),
        (Kind::Text, Value::Text("bad\nname".into())),
        (Kind::Text, Value::Text("é".repeat(129))),
    ] {
        let op = mw_core::Operation {
            name: "test",
            version: 1,
            description: "test",
            inputs: &[],
            repeat_last: false,
            output: "mesh",
            params: vec![mw_core::Parameter {
                name: "n",
                kind,
                unit: "",
                default: Some(value),
            }],
            evaluate: |_, _| unreachable!(),
        };
        assert!(reg.register(op).is_err());
    }
}
