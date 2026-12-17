use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Cursor, Write},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Output, Stdio},
};

const MW: &str = env!("CARGO_BIN_EXE_mw");

#[test]
fn server_recovers_and_preserves_diagnostics_and_ids() {
    let mut p = Project::new("protocol", true);
    let typo = "units m\nx=boz\npart p=x";
    p.write("typo.mw", typo);
    let failed = p.output(&["run", "typo.mw"]);
    assert_eq!(failed.status.code(), Some(1));
    let diagnostic = String::from_utf8(failed.stderr).unwrap();
    assert!(diagnostic.contains("2:3") && diagnostic.contains("Did you mean box?"));
    let good = json!({"request":"run","id":"ok","script":"a=box\npart test=a"});
    p.write("request.json", &good.to_string());
    let once = p.output(&["request", "request.json"]);
    assert!(once.status.success());
    let expected: Value = serde_json::from_slice(&once.stdout).unwrap();
    assert_eq!(expected["id"], "ok");
    let server = p.server.as_mut().unwrap();
    for (line, reason) in [
        (r#"{"request":"mystery","id":5}"#, "mystery"),
        (r#"{"request":"reference","extra":true,"id":5}"#, "extra"),
        ("{", "invalid request"),
    ] {
        let error = server.send(line);
        assert_eq!(error["ok"], false);
        assert!(error["error"]["message"].as_str().unwrap().contains(reason));
        if line != "{" {
            assert_eq!(error["id"], 5);
        }
        assert_eq!(server.send(&good.to_string()), expected);
    }
    let failed = server.send(&json!({"id":null,"request":"run","script":typo}).to_string());
    assert_eq!(failed.get("id"), Some(&Value::Null));
    let error = &failed["error"];
    assert_eq!(error["line"], 2);
    assert_eq!(error["column"], 3);
    assert_eq!(error["suggestion"], "box");
    assert_eq!(error["found"], "boz");
    assert!(error["expected"].as_str().unwrap().contains("operation"));
    assert!(diagnostic.contains(error["message"].as_str().unwrap()));
    assert_eq!(server.send(&good.to_string()), expected);
}

#[test]
fn usage_and_legacy_recipes() {
    let p = Project::new("legacy", false);
    for args in [&[][..], &["unknown"], &["show", "--typo"]] {
        let output = p.output(args);
        assert_eq!(output.status.code(), Some(1));
        let usage = String::from_utf8(output.stderr).unwrap();
        for command in [
            "ops",
            "reference",
            "run",
            "show",
            "describe",
            "check",
            "sheet",
            "compare",
            "export",
            "import",
            "request",
            "serve",
        ] {
            assert!(usage.contains(&format!("mw {command}")));
        }
    }
    for name in ["box", "sail", "lathe", "recess"] {
        let file = format!(
            "{}/../../examples/{name}.recipe.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let output = p.output(&["run", &file]);
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(result["revision"].is_string());
        assert!(result.get("ok").is_none() && result.get("stats").is_none());
    }
}

struct Server {
    child: Child,
    reader: BufReader<ChildStdout>,
}

impl Server {
    fn send(&mut self, line: &str) -> Value {
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").unwrap();
        let mut response = String::new();
        self.reader.read_line(&mut response).unwrap();
        serde_json::from_str(&response).unwrap()
    }
}

struct Project {
    dir: PathBuf,
    server: Option<Server>,
}

impl Project {
    fn new(name: &str, serve: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("mw-loop-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let server = serve.then(|| {
            let mut child = Command::new(MW)
                .current_dir(&dir)
                .args(["serve", "--project", "other store"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let reader = BufReader::new(child.stdout.take().unwrap());
            Server { child, reader }
        });
        Self { dir, server }
    }

    fn output(&self, args: &[&str]) -> Output {
        Command::new(MW)
            .current_dir(&self.dir)
            .args(args)
            .output()
            .unwrap()
    }

    fn step(&mut self, args: &[&str], request: Value) -> Value {
        let output = self.output(args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        if let Some(server) = &mut self.server {
            let response = server.send(&request.to_string());
            assert_eq!(response["ok"], true, "{response}");
            assert_eq!(stable(&response["result"]), stable(&result), "{args:?}");
        }
        result
    }

    fn write(&self, name: &str, data: &str) {
        fs::write(self.dir.join(name), data).unwrap();
    }

    fn sheet(&mut self, id: &str, before: Option<&str>, names: &[&str]) {
        let mut args = vec![
            "sheet",
            id,
            "--to",
            "sheet.png",
            "--options",
            "options.json",
        ];
        if let Some(old) = before {
            args.extend(["--before", old]);
        }
        let options = json!({"size":if before.is_some() {[640,672]} else {[448,384]},"threads":1});
        self.write("options.json", &options.to_string());
        let sheet = self.step(&args,json!({"request":"sheet","revision":id,"path":"sheet.png","options":options,"before":before}));
        let bytes = fs::read(self.dir.join("sheet.png")).unwrap();
        assert_eq!(sheet["file"]["bytes"], bytes.len());
        let mut decoder = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
        let mut buffer = vec![0; decoder.output_buffer_size().unwrap()];
        let info = decoder.next_frame(&mut buffer).unwrap();
        assert_eq!(json!([info.width, info.height]), options["size"]);
        let desc = &sheet["description"];
        assert_eq!(desc["parts"], json!(names));
        assert_eq!(
            desc["panels"].as_array().unwrap().len(),
            if before.is_some() { 12 } else { 4 }
        );
        if before.is_some() {
            assert!(
                desc["panels"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|panel| panel["changed_fraction"].as_f64().is_some_and(|n| n > 0.))
            );
        }
    }
}

fn stable(data: &Value) -> Value {
    let mut value = data.clone();
    value.as_object_mut().unwrap().remove("stats");
    if let Some(desc) = value.get_mut("description") {
        desc.as_object_mut().unwrap().remove("elapsed_ms");
    }
    value
}

impl Drop for Project {
    fn drop(&mut self) {
        if let Some(mut server) = self.server.take() {
            drop(server.child.stdin.take());
            let status = server.child.wait().unwrap();
            assert!(status.success());
        }
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

#[test]
fn plug_gauge() {
    journey(
        "gauge",
        include_str!("../../../examples/gauge.mw"),
        "grip",
        "[8,6,12]",
        "[11,6,12]",
        json!({"part":"plug","measure":{"kind":"clearance","other":"frame"},
               "target":{"value":0.2,"tolerance":0.01},"units":"mm"}),
    );
}

#[test]
fn leaning_bud() {
    journey(
        "bud",
        include_str!("../../../examples/bud.mw"),
        "petals",
        "1.4,-0.5",
        "2.1,-0.5",
        json!({"part":"petals","measure":{"kind":"face_count"},"target":{"min":640,"max":640},"units":""}),
    );
}

#[test]
fn floating_echo_in_both_hosts() {
    journey(
        "echo",
        include_str!("../../../examples/echo.mw"),
        "echo",
        "[0,0,3]",
        "[1,0,3]",
        json!({"part":"membrane","measure":{"kind":"boundary_count"},"target":{"min":1,"max":1},"units":""}),
    );
}

fn journey(name: &str, script: &str, changed: &str, old: &str, edit: &str, mut pass: Value) {
    let mut p = Project::new(name, name == "echo");
    p.write("original.mw", script);
    let run = json!({"request":"run","script":script,"stats":true});
    let first = p.step(&["run", "original.mw", "--stats"], run.clone());
    let warm = p.step(&["run", "original.mw", "--stats"], run);
    assert_eq!(warm["revision"], first["revision"]);
    assert_eq!(warm["stats"]["computed"], 0);
    let parts = first["parts"].as_object().unwrap();
    let names: Vec<_> = parts.keys().map(String::as_str).collect();
    assert_eq!(warm["stats"]["cache_hits"], parts.len());
    assert!(
        warm["stats"]["operations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|op| op["source"] == "disk")
    );

    let before = first["revision"].as_str().unwrap();
    let described = p.step(
        &["describe", before],
        json!({"request":"describe","revision":before}),
    );
    for part in &names {
        let desc = &described["parts"][part];
        assert_eq!(desc["self_intersection"]["status"], "not checked");
        assert_eq!(
            desc["face_count"],
            parts[*part]["measurements"]["face_count"]
        );
    }
    match name {
        "gauge" => assert_eq!(described["parts"]["frame"]["volume"], 7368.),
        "bud" => {
            let bounds = &described["parts"]["petals"]["bounds"];
            assert!(bounds["max"][0].as_f64().unwrap() > -bounds["min"][0].as_f64().unwrap());
        }
        "echo" => {
            assert_eq!(described["parts"]["membrane"]["closed"], false);
            assert!(
                described["parts"]["echo"]["bounds"]["min"][2]
                    .as_f64()
                    .unwrap()
                    > described["parts"]["membrane"]["bounds"]["max"][2]
                        .as_f64()
                        .unwrap()
            );
        }
        _ => unreachable!(),
    }

    pass["name"] = json!("intended shape");
    pass["required"] = json!(true);
    let checks = json!([pass,
        {"name":"impossible count","part":changed,"required":true,"measure":{"kind":"vertex_count"},"target":{"min":0,"max":0},"units":""},
        {"name":"closure advisory","part":changed,"required":false,"measure":{"kind":"closed"},"target":{"min":1,"max":1},"units":""}
    ]);
    p.write("checks.json", &checks.to_string());
    let checked = p.step(
        &["check", before, "checks.json"],
        json!({"request":"check","revision":before,"checks":checks}),
    );
    assert_eq!(checked["checks"][0]["status"], "pass", "{checked}");
    assert_eq!(checked["checks"][1]["status"], "fail");
    assert_eq!(checked["checks"][2]["required"], false);
    assert_eq!(checked["checks"][2]["status"], "pass");

    p.sheet(before, None, &names);
    let exported = p.step(
        &["export", before, "--to", "model.glb"],
        json!({"request":"export","revision":before,"path":"model.glb"}),
    );
    assert_eq!(exported["verification"]["matches"], true);
    assert_eq!(exported["export"], exported["verification"]);
    let glb = fs::read(p.dir.join("model.glb")).unwrap();
    assert_eq!(&glb[..4], b"glTF");
    assert_eq!(exported["file"]["bytes"], glb.len());

    let edited = script.replace(old, edit);
    p.write("edited.mw", &edited);
    let second = p.step(
        &["run", "edited.mw", "--parent", &before[..8]],
        json!({"request":"run","script":edited,"parent":&before[..8]}),
    );
    let after = second["revision"].as_str().unwrap();
    let diff = p.step(
        &["compare", after, "--before", before, "--samples", "64"],
        json!({"request":"compare","revision":after,"before":before,"samples":64}),
    );
    assert_eq!(diff["changed"].as_object().unwrap().len(), 1);
    assert_eq!(diff["changed"][changed]["unchanged"], false);
    assert_eq!(
        diff["identical"].as_object().unwrap().len(),
        parts.len() - 1
    );
    for part in &names {
        if *part != changed {
            assert_eq!(diff["identical"][part], parts[*part]["id"]);
        }
    }
    let changes = json!([{"name":"moved","part":changed,"measure":{"kind":"change_maximum","other":format!("before:{changed}"),"samples":64},
        "target":{"min":0.001,"max":4},"units":first["units"],"required":true}]);
    p.write("changes.json", &changes.to_string());
    let check = p.step(
        &["check", after, "changes.json", "--before", before],
        json!({"request":"check","revision":after,"checks":changes,"before":before}),
    );
    assert_eq!(check["checks"][0]["status"], "pass", "{check}");
    p.sheet(after, Some(before), &names);
    let shown = p.step(&["show", after], json!({"request":"show","revision":after}));
    assert_eq!(shown["parent"], before);
    p.write("saved.mw", shown["script"].as_str().unwrap());
    let replay = p.step(
        &["run", "saved.mw"],
        json!({"request":"run","script":shown["script"]}),
    );
    assert_eq!(replay["parts"], second["parts"]);
    let imported = p.step(
        &["import", "model.glb"],
        json!({"request":"import","path":"model.glb"}),
    );
    assert_eq!(imported["units"], "m");
    assert_eq!(imported["file"], exported["file"]);
    assert!(!imported["report"]["dropped"].as_array().unwrap().is_empty());
    let summaries = imported["report"]["parts"].as_array().unwrap();
    assert_eq!(summaries.len(), parts.len());
    for (summary, expected) in summaries
        .iter()
        .zip(exported["verification"]["parts"].as_array().unwrap())
    {
        assert_eq!(summary["name"], expected["name"]);
        assert_eq!(summary["faces"], expected["triangles"]);
    }
    let id = imported["revision"].as_str().unwrap();
    let source = p.step(&["show", id], json!({"request":"show","revision":id}));
    assert_eq!(source["inputs"]["source"], exported["file"]["digest"]);
    assert_eq!(source["script"], imported["script"]);
}
