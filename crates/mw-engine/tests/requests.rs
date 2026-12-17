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
    response.result.unwrap()
}

fn refused(engine: &mut Engine, request: Value, reason: &str) {
    let response = send(engine, request);
    assert!(!response.ok);
    let error = response.error.unwrap();
    assert!(error.message.contains(reason), "{error:?}");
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
fn selection_saves_the_whole_recipe_and_errors_retain_context() {
    let project = Project::new("lazy");
    let mut engine = project.engine(None);
    let run = success(
        &mut engine,
        json!({"request":"run","parts":["open"],
        "script":"a=grid\nb=box size=[0,1,1]\npart open=a\npart bad=b"}),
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
    let error = response.error.unwrap();
    assert!(error.message.contains("size"));
    assert_eq!(error.details["parts"], json!(["bad"]));
    assert_eq!(error.details["operation"], "box");
    assert_eq!(error.details["name"], "b");
    assert_eq!(error.details["location"], "2:3");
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
            json!({"request":"sheet","revision":id,"path":file,"options":{"threads":0}}),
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
    assert_eq!(
        rerun["parts"]["flap"]["measurements"]["bounds"]["max"],
        json!([1., 2., 3.])
    );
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
        assert_eq!(failed.id, Some(json!(42)));
        let message = failed.error.unwrap().message;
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
