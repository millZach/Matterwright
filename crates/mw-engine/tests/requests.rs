use mw_engine::{Engine, Options, Response};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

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
        for term in ["subdivide@", "difference@", "box@", "compare revision"] {
            assert!(text.contains(term));
        }
    }
}
