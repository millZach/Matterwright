use mw_engine::{Engine, Options, Response};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Project(PathBuf);
impl Project {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mw-engine-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn engine(&self, helper: Option<PathBuf>) -> Engine {
        Engine::open(&self.0, Options { helper }).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn send(engine: &mut Engine, request: Value) -> Response {
    engine.handle(serde_json::from_value(request).unwrap())
}

fn success(engine: &mut Engine, request: Value) -> Value {
    let response = send(engine, request);
    assert!(response.ok, "{response:?}");
    serde_json::from_str(response.result.unwrap().get()).unwrap()
}

fn failure(response: Response) -> mw_engine::Failure {
    assert!(!response.ok);
    serde_json::from_str(response.error.unwrap().get()).unwrap()
}

fn refused(engine: &mut Engine, request: Value, reason: &str) {
    let error = failure(send(engine, request));
    assert!(error.message.contains(reason), "{error:?}");
}

#[test]
fn empty_revision_has_a_specific_review_error() {
    let project = Project::new("empty-review");
    let mut engine = project
        .engine(None)
        .one_shot(std::env::current_exe().unwrap());
    // Normal recipe preparation already rejects empty outputs.
    let record = json!({"parts":{},"recipe":"ab".repeat(32),"inputs":{},"settings":{"units":"m"}});
    let bytes = serde_json::to_vec(&record).unwrap();
    let id = blake3::hash(&bytes).to_string();
    fs::write(project.0.join("revisions").join(&id), bytes).unwrap();
    refused(
        &mut engine,
        json!({"request":"review","revision":id}),
        "no parts to review",
    );
    refused(&mut engine, json!({"request":"review"}), "needs a revision");
    refused(
        &mut engine,
        json!({"request":"review","stop":true,"revision":id}),
        "takes no revision",
    );
}

#[test]
fn repeated_run_preserves_exact_digits_and_null_without_reading_meshes() {
    let project = Project::new("digits");
    let script =
        "a=sphere radius=1.23456789 segments=17 rings=9\nb=grid\npart ball=a\npart sheet=b";
    let mut run = json!({"request":"run","script":script});
    let first = send(&mut project.engine(None), run.clone());
    assert!(first.ok, "{first:?}");
    let bytes = serde_json::to_vec(&first).unwrap();
    let again = send(&mut project.engine(None), run.clone());
    assert_eq!(serde_json::to_vec(&again).unwrap(), bytes);

    let parts = &serde_json::from_str::<Value>(first.result.unwrap().get()).unwrap()["parts"];
    assert!(parts["ball"]["measurements"]["volume"].is_number());
    assert_eq!(
        parts["sheet"]["measurements"].get("volume"),
        Some(&Value::Null)
    );
    // A mesh read would now fail. Only run can answer from measurements alone.
    let id = parts["ball"]["id"].as_str().unwrap();
    fs::write(project.0.join("objects").join(id), b"undecodable").unwrap();
    run["stats"] = json!(true);
    let warm = success(&mut project.engine(None), run);
    assert_eq!(warm["parts"], *parts);
    let stats = &warm["stats"];
    assert_eq!(stats["computed"], 0);
    assert_eq!(stats["cache_hits"], 2);
    let visits = stats["operations"].as_array().unwrap();
    assert_eq!(visits.len(), 2);
    for (visit, name) in visits.iter().zip(["ball", "sheet"]) {
        assert_eq!(visit["node"], parts[name]["id"]);
        assert_eq!(visit["source"], "measurements");
    }
    let describe = json!({"request":"describe","revision":warm["revision"],"parts":["ball"]});
    assert!(!send(&mut project.engine(None), describe).ok);
}

#[test]
fn example_replies_match_after_reopening_and_remeasuring_stored_meshes() {
    let scripts = [
        include_str!("../../../examples/gauge.mw"),
        include_str!("../../../examples/bud.mw"),
        include_str!("../../../examples/echo.mw"),
        include_str!("../../../examples/lure.mw"),
    ];
    let recipes = [
        include_str!("../../../examples/box.recipe.json"),
        include_str!("../../../examples/lathe.recipe.json"),
        include_str!("../../../examples/recess.recipe.json"),
        include_str!("../../../examples/sail.recipe.json"),
    ];
    let runs =
        scripts
            .map(|s| json!({"request":"run","script":s}))
            .into_iter()
            .chain(recipes.map(
                |s| json!({"request":"run","recipe":serde_json::from_str::<Value>(s).unwrap()}),
            ));
    for (index, run) in runs.enumerate() {
        let project = Project::new(&format!("examples-{index}"));
        let reply = || {
            let result = send(&mut project.engine(None), run.clone());
            assert!(result.ok, "{result:?}");
            serde_json::to_vec(&result).unwrap()
        };
        let cold = reply();
        let records = project.0.join("measurements");
        assert!(fs::read_dir(&records).unwrap().next().is_some());
        assert_eq!(reply(), cold);
        fs::remove_dir_all(records).unwrap();
        assert_eq!(reply(), cold);
    }
}

#[test]
fn only_a_freshly_computed_output_starts_measurement_during_publication() {
    let project = Project::new("computed-output");
    let mut observed = Vec::new();
    for _ in 0..2 {
        let mut session =
            mw_core::Session::open(&project.0, mw_engine::registry().unwrap(), 4096).unwrap();
        let recipe = mw_lang::parse(
            "g=grid\ns=translate g offset=[0,0,7]\npart sheet=s",
            session.registry(),
        )
        .unwrap();
        let scene = session.prepare(recipe).unwrap();
        for _ in 0..2 {
            session
                .evaluate_with(&scene, "sheet", |mesh| {
                    observed.push(mesh.bounds().min[2]);
                })
                .unwrap();
        }
    }
    // Skip the input, the next memory hit and both hits after reopening.
    assert_eq!(observed, [7.]);
}

#[test]
fn large_output_matches_v1_bytes_and_requires_successful_publication() {
    let project = Project::new("large-output");
    let script =
        "g=grid x_divisions=256 y_divisions=128\ns=translate g offset=[1,2,3]\npart sheet=s";
    let run = json!({"request":"run","script":script});
    let id = "2b2af13b83ecfc7b7f1e077820801ac26da676b4bac8891ccb62a3c95797877e";
    let mesh = project.0.join("objects").join(id);
    fs::create_dir_all(&mesh).unwrap();
    let error = failure(send(&mut project.engine(None), run.clone()));
    assert_eq!(error.details["node"], id);
    assert!(!project.0.join("measurements").join(id).exists());
    assert!(
        fs::read_dir(project.0.join("revisions"))
            .unwrap()
            .next()
            .is_none()
    );
    fs::remove_dir(&mesh).unwrap();
    let fresh = send(&mut project.engine(None), run.clone());
    let bytes = serde_json::to_vec(&fresh).unwrap();
    let expected = br#"{"ok":true,"result":{"parts":{"sheet":{"id":"2b2af13b83ecfc7b7f1e077820801ac26da676b4bac8891ccb62a3c95797877e","measurements":{"bounds":{"max":[1.5,2.5,3.0],"min":[0.5,1.5,3.0]},"face_count":32768,"surface_area":1.0,"vertex_count":33153,"volume":null}}},"revision":"a82e425298505d7846aa2690c9d7329f2acc600c6526eb5eafdcb3fb3b50fa17","units":"m"}}"#;
    assert_eq!(bytes, expected);
    assert_eq!(
        blake3::hash(&fs::read(mesh).unwrap()).to_hex().as_str(),
        "1aaa661b120efc4dfe74c2fab0132e02398d6aed4fb43b06b9436f239814845b"
    );
    let warm = send(&mut project.engine(None), run.clone());
    assert_eq!(serde_json::to_vec(&warm).unwrap(), expected);
    answered_from_measurements(&project, run, expected);
}

// The reply equals the pinned one apart from `stats`, and nothing was computed.
fn answered_from_measurements(project: &Project, mut run: Value, expected: &[u8]) {
    run["stats"] = json!(true);
    let warm = success(&mut project.engine(None), run);
    let expected = &serde_json::from_slice::<Value>(expected).unwrap()["result"];
    for field in ["parts", "revision", "units"] {
        assert_eq!(warm[field], expected[field]);
    }
    assert_eq!(warm["stats"]["computed"], 0);
    let visits = warm["stats"]["operations"].as_array().unwrap();
    assert_eq!(visits.len(), 1);
    assert_eq!(visits[0]["source"], "measurements");
}

#[test]
fn large_closed_solid_matches_the_bytes_of_single_threaded_measurement() {
    // One closed shell of 98,304 faces, above `Mesh::PARALLEL_MEASURE_FACES`. The
    // engine before the worker threads, which measured on one thread, gave these bytes.
    let project = Project::new("large-solid");
    let script = "b=box size=[2,3,4]\ns=subdivide b levels=7\npart solid=s";
    let run = json!({"request":"run","script":script});
    let expected = br#"{"ok":true,"result":{"parts":{"solid":{"id":"12b2a3e866e60ed0a5cf816e5cc13ac6e3452bcfeb86ad6ab016fb30613acb9c","measurements":{"bounds":{"max":[0.839506172839506,1.2592592592592589,1.679012345679012],"min":[-0.839506172839506,-1.2592592592592589,-1.679012345679012]},"face_count":98304,"surface_area":20.379313442090282,"vertex_count":98306,"volume":7.8607793349538}}},"revision":"98e1f9eb024e3a1a210c1034c3d2ea886f59c7e94770a79758103aada2987c42","units":"m"}}"#;
    let reply = || serde_json::to_vec(&send(&mut project.engine(None), run.clone())).unwrap();
    // A fresh output is measured while the store writes it.
    assert_eq!(reply(), expected);
    // Without its record, the stored mesh is loaded and measured again.
    fs::remove_dir_all(project.0.join("measurements")).unwrap();
    assert_eq!(reply(), expected);
    answered_from_measurements(&project, run.clone(), expected);
}

#[test]
fn selective_parent_run_reuses_only_unchanged_outputs_and_matches_clean_build() {
    let project = Project::new("edit");
    let mut engine = project.engine(None);
    let script = "a=grid\nb=box\npart flap=a\npart pin=b";
    let first = success(&mut engine, json!({"request":"run","script":script}));
    let edit = script.replace("box", "sphere");
    let mut run = json!({"request":"run","parent":first["revision"],"script":edit,"stats":true});
    run["parts"] = json!(["flap"]);
    let subset = success(&mut engine, run.clone());
    assert_eq!(subset["parts"], json!({"flap":first["parts"]["flap"]}));
    let visits = subset["stats"]["operations"].as_array().unwrap();
    assert_eq!(visits.len(), 1);
    assert_eq!(visits[0]["source"], "measurements");
    run.as_object_mut().unwrap().remove("parts");
    let edited = success(&mut engine, run);
    assert_eq!(edited["revision"], subset["revision"]);
    let clean = success(
        &mut Project::new("clean").engine(None),
        json!({"request":"run","script":edit}),
    );
    assert_eq!(edited["parts"], clean["parts"]);
    let stats = &edited["stats"];
    assert_eq!(stats["computed"], 1);
    assert_eq!(stats["cache_hits"], 1);
    let visits = stats["operations"].as_array().unwrap();
    assert_eq!(visits.len(), 2);
    assert_eq!(visits[0]["source"], "measurements");
    assert_eq!(visits[0]["node"], first["parts"]["flap"]["id"]);
    assert_eq!(visits[1]["source"], "computed");
    assert_eq!(visits[1]["node"], edited["parts"]["pin"]["id"]);
}

#[test]
fn missing_mesh_is_restored_even_in_a_warm_session() {
    let project = Project::new("missing-mesh");
    let mut engine = project.engine(None);
    let run = json!({"request":"run","script":"a=box\npart pin=a","stats":true});
    let first = success(&mut engine, run.clone());
    let id = first["parts"]["pin"]["id"].as_str().unwrap();
    let mesh = project.0.join("objects").join(id);
    let original = fs::read(&mesh).unwrap();
    let mut fresh = project.engine(None);
    for (host, source) in [(&mut engine, "memory"), (&mut fresh, "computed")] {
        fs::remove_file(&mesh).unwrap();
        fs::remove_dir(mesh.parent().unwrap()).unwrap();
        let restored = success(host, run.clone());
        assert_eq!(restored["parts"], first["parts"]);
        assert_eq!(restored["stats"]["operations"][0]["source"], source);
        assert_eq!(fs::read(&mesh).unwrap(), original);
        let warm = success(host, run.clone());
        assert_eq!(warm["stats"]["operations"][0]["source"], "measurements");
    }

    // A directory blocking the required mesh file must still fail the run.
    fs::remove_file(&mesh).unwrap();
    fs::create_dir(&mesh).unwrap();
    let error = failure(send(&mut engine, run));
    assert_eq!(error.details["operation"], "box", "{error:?}");
    assert_eq!(error.details["name"], "a");
    assert_eq!(error.details["location"], "1:3");
    assert_eq!(error.details["node"], id);
    assert_eq!(error.details["parts"], json!(["pin"]));
}

#[test]
fn measurement_format_v1_matches_the_stored_box_record() {
    let digest =
        blake3::Hash::from_hex("d6e31bb066e670f08c65a9ccc364ca7e94da48e44bedecd724847138ebb6bfbc")
            .unwrap();
    let json = br#"{"bounds":{"max":[1.0,2.0,4.0],"min":[-1.0,-2.0,-4.0]},"face_count":6,"surface_area":112.0,"vertex_count":8,"volume":64.0}"#;
    let record = [digest.as_bytes().as_slice(), json].concat();
    let project = Project::new("box-record");
    let run = json!({"request":"run","script":"a=box size=[2,4,8]\npart box=a","stats":true});
    let first = success(&mut project.engine(None), run.clone());
    let id = first["parts"]["box"]["id"].as_str().unwrap();
    let path = project.0.join("measurements").join(id);
    assert_eq!(
        fs::read(&path).unwrap(),
        record,
        "Change the measurement format tag if the results or stored form changed"
    );
    fs::write(&path, record).unwrap();
    let warm = success(&mut project.engine(None), run);
    assert_eq!(warm["stats"]["operations"][0]["source"], "measurements");
    assert_eq!(warm["parts"], first["parts"]);
}

// Without a usable record, a run reads the mesh, rewrites the record and then hits it.
fn check_record_repair(project: &Project, run: &Value, first: &Value, path: &Path, record: &[u8]) {
    let repaired = success(&mut project.engine(None), run.clone());
    assert_eq!(repaired["stats"]["operations"][0]["source"], "disk");
    assert_eq!(repaired["parts"], first["parts"]);
    assert_eq!(repaired["revision"], first["revision"]);
    assert_eq!(fs::read(path).unwrap(), record);
    let warm = success(&mut project.engine(None), run.clone());
    assert_eq!(warm["stats"]["operations"][0]["source"], "measurements");
}

fn check_cube_record_repair(name: &str, damage: impl FnOnce(&str, &[u8]) -> Vec<u8>) {
    let project = Project::new(name);
    let run = json!({"request":"run","script":"a=box\npart cube=a","stats":true});
    let first = success(&mut project.engine(None), run.clone());
    let id = first["parts"]["cube"]["id"].as_str().unwrap();
    let path = project.0.join("measurements").join(id);
    let original = fs::read(&path).unwrap();
    let damaged = damage(id, &original);
    assert_ne!(damaged, original);
    fs::write(&path, damaged).unwrap();
    check_record_repair(&project, &run, &first, &path, &original);
}

fn check_invalid_volume(name: &str, replacement: &str) {
    check_cube_record_repair(name, |id, original| {
        let digest = |json: &[u8]| {
            blake3::Hasher::new()
                .update(b"mw measurements v1")
                .update(blake3::Hash::from_hex(id).unwrap().as_bytes())
                .update(json)
                .finalize()
        };
        let (stored, json) = original.split_at(blake3::OUT_LEN);
        assert_eq!(digest(json).as_bytes(), stored);
        let bad = std::str::from_utf8(json)
            .unwrap()
            .replace(r#""volume":1.0"#, replacement);
        [digest(bad.as_bytes()).as_bytes().as_slice(), bad.as_bytes()].concat()
    });
}

#[test]
fn a_valid_digest_does_not_excuse_an_object_in_place_of_a_number() {
    check_invalid_volume(
        "object-volume",
        r#""volume":{"$serde_json::private::RawValue":"99.0"}"#,
    );
}

#[test]
fn a_valid_digest_does_not_excuse_duplicate_keys() {
    check_invalid_volume("duplicate-volume", r#""volume":1.0,"volume":99.0"#);
}

#[test]
fn measurement_digest_detects_a_changed_digit() {
    check_cube_record_repair("changed-digit", |_, original| {
        let mut damaged = original.to_vec();
        let json = &mut damaged[blake3::OUT_LEN..];
        let digit = json.iter_mut().find(|b| **b == b'6').unwrap();
        *digit = b'7';
        assert_eq!(
            serde_json::from_slice::<Value>(json).unwrap()["face_count"],
            7
        );
        damaged
    });
}

#[test]
fn measurement_digest_rejects_a_record_from_another_node() {
    check_cube_record_repair("wrong-node", |_, _| {
        let donor = Project::new("donor");
        let run = json!({"request":"run","script":"a=grid\npart sheet=a"});
        let other = success(&mut donor.engine(None), run);
        let id = other["parts"]["sheet"]["id"].as_str().unwrap();
        fs::read(donor.0.join("measurements").join(id)).unwrap()
    });
}

#[test]
fn old_store_and_damaged_measurements_are_repaired_on_run() {
    let project = Project::new("repair");
    let run = json!({"request":"run","script":"a=box | rotate angle=37\npart pin=a","stats":true});
    let first = success(&mut project.engine(None), run.clone());
    let id = first["parts"]["pin"]["id"].as_str().unwrap();
    let path = project.0.join("measurements").join(id);
    let original = fs::read(&path).unwrap();
    let mut altered = original.clone();
    *altered.last_mut().unwrap() ^= 1;
    fs::remove_file(&path).unwrap();
    fs::remove_dir(path.parent().unwrap()).unwrap();
    for damage in [
        None,
        Some(&original[..original.len() / 2]),
        Some(b"{}"),
        Some(&altered),
    ] {
        if let Some(bytes) = damage {
            fs::write(&path, bytes).unwrap();
        }
        check_record_repair(&project, &run, &first, &path, &original);
    }
}

#[test]
fn a_valid_digest_does_not_excuse_a_missing_measurement() {
    let project = Project::new("malformed");
    let run = json!({"request":"run","script":"a=grid\npart sheet=a","stats":true});
    let first = success(&mut project.engine(None), run.clone());
    let part = &first["parts"]["sheet"];
    let id = serde_json::from_value(part["id"].clone()).unwrap();
    let store = mw_core::Store::open(&project.0).unwrap();
    let mesh = store.object::<mw_geom::Mesh>(id).unwrap().unwrap();
    let mut missing = part["measurements"].clone();
    missing.as_object_mut().unwrap().remove("volume");
    store.save_measurements(id, &mesh, &missing).unwrap();
    let repaired = success(&mut project.engine(None), run);
    assert_eq!(repaired["stats"]["operations"][0]["source"], "disk");
    assert_eq!(repaired["parts"], first["parts"]);
}

#[test]
fn unreadable_measurements_do_not_prevent_a_run() {
    let project = Project::new("unreadable");
    let run = json!({"request":"run","script":"a=box\npart pin=a","stats":true});
    let first = success(&mut project.engine(None), run.clone());
    let id = first["parts"]["pin"]["id"].as_str().unwrap();
    let path = project.0.join("measurements").join(id);
    fs::remove_file(&path).unwrap();
    // Even the owner cannot read a directory as a record or replace it with a file.
    fs::create_dir(&path).unwrap();
    let second = success(&mut project.engine(None), run);
    assert_eq!(second["parts"], first["parts"]);
    assert_eq!(second["stats"]["operations"][0]["source"], "disk");
    assert!(path.is_dir());
}

#[test]
fn reference_examples_and_measurement_kinds_match_the_protocol() {
    let project = Project::new("reference");
    let mut engine = project.engine(None);
    let reference = success(&mut engine, json!({"request":"reference"}));
    let text = reference["text"].as_str().unwrap();
    assert!(text.contains(mw_engine::USAGE));

    // Serde reports the accepted wire spellings from the actual Measure enum.
    let error = serde_json::from_str::<mw_inspect::Measure>(r#"{"kind":"?"}"#)
        .unwrap_err()
        .to_string();
    let (_, kinds) = error.split_once("expected one of ").unwrap();
    let kinds: Vec<_> = kinds.split('`').skip(1).step_by(2).collect();
    assert!(!kinds.is_empty());
    for kind in kinds {
        assert!(
            text.lines()
                .any(|line| line.split_whitespace().next() == Some(kind)),
            "{kind}"
        );
    }

    // Each example occupies one line, including the inline stored-array form.
    let mut exchange = Vec::new();
    let mut recipe = None;
    for line in text.lines().filter(|line| line.contains('{')) {
        let example = &line[line.find('{').unwrap()..=line.rfind('}').unwrap()];
        let value: Value = serde_json::from_str(example).unwrap();
        if value.get("nodes").is_some() {
            recipe = Some(value);
        } else if value.get("request").is_some() || value.get("ok").is_some() {
            exchange.push(value);
        } else if value.get("kind").is_some() {
            serde_json::from_value::<mw_inspect::Region>(value).unwrap();
        } else if value.get("size").is_some() {
            serde_json::from_value::<mw_preview::Options>(value).unwrap();
        } else {
            assert!(value["literal"].is_string());
        }
    }
    success(
        &mut engine,
        json!({"request":"run","recipe":recipe.unwrap()}),
    );
    assert_eq!(exchange.len(), 4);
    for ([request, expected], name) in exchange.as_chunks::<2>().0.iter().zip(["run", "check"]) {
        assert_eq!(request["request"], name);
        let reply = send(&mut engine, request.clone());
        assert_eq!(&serde_json::to_value(reply).unwrap(), expected);
    }
}

#[test]
fn mixed_units_are_refused_even_for_identical_nodes() {
    let project = Project::new("units");
    let mut engine = project.engine(None);
    let mut run = |units: &str| {
        success(
            &mut engine,
            json!({"request":"run","script":format!("units {units}\nx=box\npart cube=x")}),
        )
    };
    let old = run("m");
    let new = run("mm");
    assert_eq!(old["parts"], new["parts"]);
    for mut request in [
        json!({"request":"check","checks":[]}),
        json!({"request":"compare"}),
        json!({"request":"sheet","path":"mixed.png"}),
    ] {
        request["before"] = old["revision"].clone();
        request["revision"] = new["revision"].clone();
        let message = failure(send(&mut engine, request)).message;
        assert!(
            message.contains("'m'") && message.contains("'mm'"),
            "{message}"
        );
    }
}

#[test]
fn a_prefix_must_select_one_revision() {
    let project = Project::new("prefix");
    let mut engine = project.engine(None);
    let run = success(
        &mut engine,
        json!({"request":"run","script":"a=box\npart body=a"}),
    );
    let id = run["revision"].as_str().unwrap();
    let prefix = &id[..8];
    let show = |revision: &str| json!({"request":"show","revision":revision});
    assert_eq!(
        success(&mut engine, show(&prefix.to_ascii_uppercase()))["revision"],
        id
    );
    refused(&mut engine, show("abcdef"), "8 to 64");
    refused(&mut engine, show("12345678"), "unknown revision");
    // Only the directory entries matter for detecting an ambiguous abbreviation.
    fs::write(
        project
            .0
            .join("revisions")
            .join(format!("{prefix}{}", "0".repeat(56))),
        [],
    )
    .unwrap();
    refused(&mut engine, show(prefix), "ambiguous");
    assert_eq!(success(&mut engine, show(id))["revision"], id);
}

#[test]
fn script_layout_does_not_change_the_revision() {
    let project = Project::new("layout");
    let mut engine = project.engine(None);
    let mut run = |script: &str| success(&mut engine, json!({"request":"run","script":script}));
    let plain = run("a=box\npart cube=a");
    for script in ["# a note\n\na=box\npart cube=a", "a = box\npart cube=a"] {
        let changed = run(script);
        assert_eq!(changed["parts"], plain["parts"]);
        assert_eq!(changed["revision"], plain["revision"], "{script}");
    }
}

#[test]
fn replay_preserves_the_revision_with_the_same_recipe_and_parent() {
    let project = Project::new("replay");
    let mut engine = project.engine(None);
    let script = "a = box\npart cube=a";
    let root = success(&mut engine, json!({"request":"run","script":script}));
    let parent = &root["revision"];
    let mut edit = |text: &str, parent: &Value| {
        success(
            &mut engine,
            json!({"request":"run","script":text,"parent":parent}),
        )
    };
    let child = edit(script, parent);
    assert_ne!(&child["revision"], parent);
    let next = edit(script, &child["revision"]);
    assert_ne!(next["revision"], child["revision"]);
    for changed in [
        "a = box size=[2,1,1]\npart cube=a",
        "b = box\npart cube=b",
        "a = box\npart block=a",
    ] {
        assert_ne!(
            edit(changed, parent)["revision"],
            child["revision"],
            "{changed}"
        );
    }
    let shown = success(
        &mut engine,
        json!({"request":"show","revision":child["revision"]}),
    );
    let replay = success(
        &mut engine,
        json!({"request":"run","script":shown["script"],"parent":shown["parent"]}),
    );
    assert_eq!(replay["revision"], child["revision"]);
}

#[test]
fn json_locations_do_not_reach_the_store() {
    let project = Project::new("locations");
    let mut engine = project.engine(None);
    let mut request = json!({"request":"run","recipe":{
        "nodes":{"a":{"op":"box"}},"outputs":{"cube":"a"}
    }});
    let plain = success(&mut engine, request.clone());
    for location in ["model.py:7", "other.py:23"] {
        request["recipe"]["nodes"]["a"]["location"] = json!(location);
        let located = success(&mut engine, request.clone());
        assert_eq!(located["revision"], plain["revision"], "{location}");
    }
    let mut recipes = fs::read_dir(project.0.join("recipes")).unwrap();
    let path = recipes.next().unwrap().unwrap().path();
    assert!(recipes.next().is_none());
    let recipe: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert!(recipe["nodes"]["a"].get("location").is_none());
}

#[test]
fn legacy_recipe_verifies_and_evaluates_without_restoring_positions() {
    let project = Project::new("legacy");
    let mut session =
        mw_core::Session::open(&project.0, mw_engine::registry().unwrap(), 0).unwrap();
    // The two records the release before this change saved for "a=box\npart cube=a".
    let recipe = "46b28bb4e5ed65f9d4ea1e28494b1caa3c5bd0d0f3d5d4e21e39753b4bc65ecd";
    let revision = "2367cd13de155ad793c0df063a73c1aadd35fa7a2b37e33aba9182d4a651bcf1";
    fs::write(
        project.0.join("recipes").join(recipe),
        r#"{"nodes":{"a":{"op":"box","version":2,"inputs":[],"params":{"size":[1.0,1.0,1.0]},"location":"1:3"}},"outputs":{"cube":"a"},"settings":{"units":"m"},"inputs":{}}"#,
    )
    .unwrap();
    fs::write(
        project.0.join("revisions").join(revision),
        format!(
            r#"{{"parent":null,"recipe":"{recipe}","parts":{{"cube":"e6399fc3a478d604b0db2e8d7d4d51f13469070949dc02a41d0b81676d6812d0"}},"inputs":{{}},"settings":{{"units":"m"}}}}"#
        ),
    )
    .unwrap();
    let scene = session
        .reopen(revision.to_string().try_into().unwrap())
        .unwrap();
    let cube = session.evaluate(&scene, "cube").unwrap();
    assert_eq!(cube.face_count(), 6);
    assert_eq!(scene.node("a").unwrap().location, None);
}

#[test]
fn operation_locations_are_only_reported_during_run() {
    let project = Project::new("lazy");
    let mut engine = project.engine(None);
    let script = "a=grid\nb=box size=[0,1,1]\npart open=a\npart bad=b";
    let recipe = json!({
        "nodes":{"b":{"op":"box","params":{"size":[0,1,1]},"location":"model.py:7"}},
        "outputs":{"bad":"b"}
    });
    for (request, location) in [
        (json!({"request":"run","script":script}), "2:3"),
        (json!({"request":"run","recipe":recipe}), "model.py:7"),
    ] {
        let error = failure(send(&mut engine, request));
        assert!(error.details["node"].is_string());
        assert_eq!(error.details["location"], location);
        assert!(error.message.starts_with(location), "{error:?}");
    }

    // Selection skips evaluation of the invalid box but still saves it.
    let run = success(
        &mut engine,
        json!({"request":"run","parts":["open"],"script":script}),
    );
    assert_eq!(run["parts"].as_object().unwrap().len(), 1);
    let id = &run["revision"];
    let described = success(
        &mut engine,
        json!({"request":"describe","revision":id,"parts":["open"],"pair_budget":1000}),
    );
    assert_eq!(
        described["parts"]["open"]["self_intersection"]["status"],
        "checked"
    );
    let response = send(
        &mut engine,
        json!({"request":"describe","revision":id,"parts":["bad"]}),
    );
    let error = failure(response);
    assert!(error.message.contains("size"));
    assert_eq!(error.details["parts"], json!(["bad"]));
    assert_eq!(error.details["operation"], "box");
    assert_eq!(error.details["name"], "b");
    assert_eq!(error.details.get("location"), Some(&Value::Null));
    assert!(error.message.starts_with("box in node b"), "{error:?}");
    assert_eq!(error.details["node"].as_str().unwrap().len(), 64);
}

#[test]
fn invalid_requests_and_missing_evidence_are_distinct() {
    let project = Project::new("errors");
    let mut engine = project.engine(None);
    let run = success(
        &mut engine,
        json!({"request":"run","recipe":{
            "nodes":{"a":{"op":"box"}},"outputs":{"part":"a","before:part":"a"}
        }}),
    );
    let id = &run["revision"];
    let checks = success(
        &mut engine,
        json!({"request":"check","revision":id,"checks":[{
            "name":"crossing","measure":{"kind":"self_intersection","pair_budget":0},
            "part":"part","units":"","required":true,"target":{"min":0,"max":0}
        }]}),
    );
    assert_eq!(checks["checks"][0]["status"], "no_evidence");
    assert!(
        checks["checks"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("not checked")
    );
    let file = project.0.join("absent").join("out.glb");
    for (request, reason) in [
        (json!({"request":"run"}), "script or recipe"),
        (
            json!({"request":"describe","revision":id,"parts":["typo"]}),
            "unknown part typo",
        ),
        (
            json!({"request":"check","revision":id,"before":id,"checks":[]}),
            "before:part",
        ),
        (
            json!({"request":"compare","revision":id,"before":id,"samples":0}),
            "positive",
        ),
        (
            json!({"request":"sheet","revision":id,"path":"invalid.png","options":{"threads":0}}),
            "thread cap",
        ),
        (
            json!({"request":"export","revision":id,"path":file}),
            "out.glb",
        ),
        (json!({"request":"import","path":"model.obj"}), "units"),
    ] {
        refused(&mut engine, request, reason);
    }
    assert!(!file.exists());
}

#[test]
fn obj_keeps_the_declared_units_unknown_axis_and_input_digest() {
    let project = Project::new("obj");
    let mut engine = project.engine(None);
    let path = project.0.join("asymmetric.OBJ");
    let source = "o flap\nv 0 0 0\nv 1 0 0\nv 0 2 3\nf 1 2 3\n";
    fs::write(&path, source).unwrap();
    let import = success(
        &mut engine,
        json!({"request":"import","path":path,"units":"cm"}),
    );
    assert_eq!(import["units"], "cm");
    assert_eq!(import["up_axis"], "unknown");
    let show = success(
        &mut engine,
        json!({"request":"show","revision":import["revision"]}),
    );
    assert_eq!(show["units"], "cm");
    assert_eq!(
        show["inputs"]["source"],
        blake3::hash(source.as_bytes()).to_string()
    );
    let rerun = success(
        &mut engine,
        json!({"request":"run","script":show["script"]}),
    );
    assert_eq!(rerun["revision"], import["revision"]);
    assert_eq!(
        rerun["parts"]["flap"]["measurements"]["bounds"]["max"],
        json!([1., 2., 3.])
    );
}

#[test]
fn import_with_stored_arrays_replays_to_the_same_revision() {
    let project = Project::new("stored");
    let mut engine = project.engine(None);
    let path = project.0.join("fan.obj");
    // 200 points exceed the inline limit, so the shown script names stored arrays.
    let mut source = String::from("o fan\n");
    for i in 0..200 {
        source += &format!("v {i} {} 0\n", i * i);
    }
    for i in 2..200 {
        source += &format!("f 1 {i} {}\n", i + 1);
    }
    fs::write(&path, source).unwrap();
    let import = success(
        &mut engine,
        json!({"request":"import","path":path,"units":"mm"}),
    );
    let show = success(
        &mut engine,
        json!({"request":"show","revision":import["revision"]}),
    );
    assert!(show["script"].as_str().unwrap().contains("literal"));
    let rerun = success(
        &mut engine,
        json!({"request":"run","script":show["script"]}),
    );
    assert_eq!(rerun["revision"], import["revision"]);
    assert_eq!(rerun["parts"]["fan"]["measurements"]["face_count"], 198);
}

#[test]
fn added_and_removed_parts_are_never_evaluated_for_comparison() {
    let project = Project::new("diff");
    let mut engine = project.engine(None);
    let run = |part: &str| {
        json!({"request":"run","parts":["fixed"],
        "script":format!("a=grid\nb=box size=[0,1,1]\npart fixed=a\npart {part}=b")})
    };
    let old = success(&mut engine, run("old"));
    let new = success(&mut engine, run("new"));
    let diff = success(
        &mut engine,
        json!({"request":"compare","revision":new["revision"],"before":old["revision"]}),
    );
    assert_eq!(diff["added"], json!(["new"]));
    assert_eq!(diff["removed"], json!(["old"]));
    assert_eq!(diff["identical"]["fixed"], old["parts"]["fixed"]["id"]);
}

#[test]
fn helper_failure_is_local_to_one_request() {
    let project = Project::new("helper");
    let run = json!({"request":"run","id":42,"script":"x=grid\npart surface=x"});
    let saved = success(&mut project.engine(None), run.clone());
    // The test executable exits on the unrecognized --project option.
    for (helper, reason) in [
        (project.0.join("missing"), "cannot start helper"),
        (std::env::current_exe().unwrap(), "project"),
    ] {
        let mut engine = project.engine(Some(helper));
        let failed = send(&mut engine, run.clone());
        assert_eq!(failed.id.as_ref().unwrap().get(), "42");
        let message = failure(failed).message;
        assert!(
            message.contains(reason) && message.contains("exit") && message.contains("stderr"),
            "{message}"
        );
        success(
            &mut engine,
            json!({"request":"show","revision":saved["revision"]}),
        );
        let reference = success(&mut engine, json!({"request":"reference"}));
        let text = reference["text"].as_str().unwrap();
        for term in [
            "subdivide@",
            "difference@",
            "box@",
            "net@",
            "compare revision",
        ] {
            assert!(text.contains(term));
        }
    }
}

#[test]
fn net_closed_tubes_unite_with_a_box_and_pin_fixture_bytes() {
    let project = Project::new("net-union");
    let mut engine = project.engine(None);
    let ring = |r: f64, z: f64| -> Vec<[f64; 3]> {
        (0..6)
            .map(|c| {
                let (s, k) = (std::f64::consts::TAU * c as f64 / 6.).sin_cos();
                [r * k, r * s, z]
            })
            .collect()
    };
    let mut flat_pts = Vec::new();
    for z in [0., 1.5, 3.] {
        flat_pts.extend(ring(1.2, z));
    }
    let mut pole_pts = vec![[0., 0., -1.]];
    pole_pts.extend(flat_pts.iter().copied());
    pole_pts.push([0., 0., 4.]);

    let recipe = json!({
        "nodes": {
            "b": {"op": "box", "params": {"size": [2, 2, 2]}},
            "block": {"op": "translate", "inputs": ["b"], "params": {"offset": [1, 0, 1.5]}},
            "flat": {"op": "net", "params": {"points": flat_pts, "columns": 6, "closed": true, "start": "flat", "end": "flat"}},
            "pole": {"op": "net", "params": {"points": pole_pts, "columns": 6, "closed": true, "start": "point", "end": "point"}},
            "u_flat": {"op": "union", "inputs": ["flat", "block"]},
            "u_pole": {"op": "union", "inputs": ["pole", "block"]}
        },
        "outputs": {
            "block": "block",
            "flat": "flat",
            "pole": "pole",
            "u_flat": "u_flat",
            "u_pole": "u_pole"
        }
    });
    let ran = success(&mut engine, json!({"request": "run", "recipe": recipe}));
    let vol = |name: &str| {
        ran["parts"][name]["measurements"]["volume"]
            .as_f64()
            .unwrap()
    };
    let v_box = vol("block");
    let v_flat = vol("flat");
    let v_pole = vol("pole");
    let v_u_flat = vol("u_flat");
    let v_u_pole = vol("u_pole");
    assert!(v_flat > 0. && v_pole > v_flat);
    assert!(v_u_flat > v_flat && v_u_flat > v_box && v_u_flat < v_flat + v_box);
    assert!(v_u_pole > v_pole && v_u_pole > v_box && v_u_pole < v_pole + v_box);

    let fixture = include_str!("../../mw-lang/tests/scripts/net.mw");
    let pinned = success(&mut engine, json!({"request": "run", "script": fixture}));
    let id = pinned["parts"]["hull"]["id"].as_str().unwrap();
    let mesh_bytes = fs::read(project.0.join("objects").join(id)).unwrap();
    let mesh_digest = blake3::hash(&mesh_bytes).to_hex().to_string();
    assert_eq!(
        id,
        "a05a280463dc72786ea07281ee990e9bffa71717e70764c3e53f9d129c91e8b7"
    );
    assert_eq!(
        mesh_digest,
        "b8cb92897b8fecec92d3548b4465af9037e3bd5041de9974da04f800dc027b70"
    );

    // Check the multi-net lure example has clean geometry and intentional open/closed mix.
    let lure = success(
        &mut engine,
        json!({"request": "run", "script": include_str!("../../../examples/lure.mw")}),
    );
    let described = success(
        &mut engine,
        json!({"request": "describe", "revision": lure["revision"], "pair_budget": 100000}),
    );
    let parts = &described["parts"];
    for name in ["horn", "vane", "pod"] {
        let p = &parts[name];
        assert_eq!(p["non_manifold_edges"], json!([]), "{name}: {p}");
        assert_eq!(p["winding_conflicts"], json!([]), "{name}: {p}");
        assert_eq!(p["zero_area_faces"], json!([]), "{name}: {p}");
        assert_eq!(p["coincident_vertices"], json!([]), "{name}: {p}");
        assert_eq!(p["unused_vertices"], json!([]), "{name}: {p}");
        assert_eq!(p["self_intersection"]["status"], "checked", "{name}: {p}");
        assert!(
            p["self_intersection"]["first_pair"].is_null(),
            "{name}: {p}"
        );
    }
    assert_eq!(parts["horn"]["closed"], true);
    assert!(parts["horn"]["volume"].as_f64().unwrap() > 0.);
    assert_eq!(parts["pod"]["closed"], true);
    assert!(parts["pod"]["volume"].as_f64().unwrap() > 0.);
    assert_eq!(parts["vane"]["closed"], false);
    assert!(parts["vane"]["volume"].is_null());
}
