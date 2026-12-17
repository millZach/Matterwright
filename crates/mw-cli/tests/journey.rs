use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Cursor, Write},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Output, Stdio},
};

const MW: &str = env!("CARGO_BIN_EXE_mw");

#[test]
fn server_reuses_measurements_across_helpers() {
    let mut p = Project::new("measurements", true);
    let server = p.server.as_mut().unwrap();
    let script = "a=sphere radius=0.73\nb=grid\npart bead=a\npart web=b";
    let mut run = json!({"request":"run","script":script});
    let first = server.exchange(&run.to_string());
    assert_eq!(server.exchange(&run.to_string()), first);
    let first: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(first["ok"], true);
    run["stats"] = json!(true);
    run["parent"] = first["result"]["revision"].clone();
    run["parts"] = json!(["bead"]);
    let warm = server.send(&run.to_string());
    let result = &warm["result"];
    assert_eq!(
        result["parts"],
        json!({"bead":first["result"]["parts"]["bead"]})
    );
    assert_eq!(result["stats"]["computed"], 0);
    assert_eq!(result["stats"]["cache_hits"], 1);
    let visits = result["stats"]["operations"].as_array().unwrap();
    assert_eq!(visits.len(), 1);
    assert_eq!(visits[0]["source"], "measurements");
    assert_eq!(visits[0]["node"], result["parts"]["bead"]["id"]);
}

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
    for (line, reason, id) in [
        (r#"{"request":"mystery","id":5}"#, "mystery", Some(json!(5))),
        (
            r#"{"request":"reference","extra":true,"id":5}"#,
            "extra",
            Some(json!(5)),
        ),
        ("{", "invalid request", None),
        (r#"{"id":123,"request":}"#, "invalid request", None),
    ] {
        let error = server.send(line);
        assert_eq!(error["ok"], false);
        assert!(error["error"]["message"].as_str().unwrap().contains(reason));
        assert_eq!(error.get("id"), id.as_ref());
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
fn reference_command_prints_the_request_text_verbatim() {
    let mut p = Project::new("reference", true);
    let output = p.output(&["reference"]);
    assert!(output.status.success());
    let response = p
        .server
        .as_mut()
        .unwrap()
        .send(r#"{"request":"reference"}"#);
    let text = response["result"]["text"].as_str().unwrap();
    assert!(text.contains("\nCommands\n") && text.contains("\nJSON requests\n"));
    assert_eq!(output.stdout, text.as_bytes());
}

#[test]
fn ids_and_user_keys_survive_both_json_hosts() {
    let mut p = Project::new("raw", true);
    for id in [
        "123456789012345678901",
        "123456789012345678902",
        r#"{"$serde_json::private::RawValue":"1"}"#,
        r#"[null, 1.2500, "\u0061"]"#,
        "null",
    ] {
        for (action, ok) in [
            (
                r#""request":"run","script":"a=box\npart \"$serde_json::private::RawValue\"=a""#,
                true,
            ),
            (r#""request":"run","script":"a=boz""#, false),
            (r#""request":"unknown""#, false),
        ] {
            let request = format!(r#"{{{action},"id":{id}}}"#);
            p.write("request.json", &request);
            let once = p.output(&["request", "request.json"]);
            assert!(once.status.success(), "{once:?}");
            let line = p.server.as_mut().unwrap().exchange(&request);
            assert_eq!(line.as_bytes(), once.stdout);
            let response: mw_engine::Response = serde_json::from_str(&line).unwrap();
            assert_eq!(response.id.unwrap().get(), id);
            assert_eq!(response.ok, ok, "{line}");
            if ok {
                assert!(line.contains(r#""$serde_json::private::RawValue":{"id":"#));
            }
        }
    }
    let response = p.server.as_mut().unwrap().send(r#"{"request":"run"}"#);
    assert!(response.get("id").is_none());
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
    for name in ["-f.json", ".json"] {
        p.write(
            name,
            r#"{"nodes":{"a":{"op":"box"}},"outputs":{"cube":"a"}}"#,
        );
        let output = p.output(&["run", name, "--stats", "--project", "store"]);
        assert!(output.status.success(), "{output:?}");
        let run: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(run["parts"]["cube"]["measurements"]["vertex_count"], 8);
        assert!(run["stats"].is_object());
        assert!(!p.output(&["run", name, "--typo"]).status.success());
    }
}

#[test]
fn destinations_cannot_replace_project_files() {
    let mut p = Project::new("destinations", false);
    p.write("cube.mw", "a=box\npart cube=a");
    let run = p.step(&["run", "cube.mw", "--project", "store"], Value::Null);
    let id = run["revision"].as_str().unwrap();
    let record = format!("store/revisions/{id}");
    let original = fs::read(p.dir.join(&record)).unwrap();
    let mut paths = vec![record.as_str(), "store/objects/../new.png"];
    if cfg!(windows) {
        paths.push("StOrE/new.glb");
    }
    for path in paths {
        for command in ["sheet", "export"] {
            let output = p.output(&[command, id, "--to", path, "--project", "store"]);
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains("outside the project folder"));
        }
    }
    assert_eq!(fs::read(p.dir.join(record)).unwrap(), original);
    p.write("model.glb", "old");
    p.step(
        &[
            "export",
            id,
            "--to",
            "store/../model.glb",
            "--project",
            "store",
        ],
        Value::Null,
    );
    assert!(
        fs::read(p.dir.join("model.glb"))
            .unwrap()
            .starts_with(b"glTF")
    );
}

#[test]
fn output_paths_must_name_files() {
    let mut p = Project::new("file-names", false);
    p.write("cube.mw", "a=box\npart cube=a");
    let run = p.step(&["run", "cube.mw", "--project", "store"], Value::Null);
    let id = run["revision"].as_str().unwrap();
    p.write("keep", "previous work");
    for command in ["export", "sheet"] {
        let write = |path| p.output(&[command, id, "--to", path, "--project", "store"]);
        let directory = write("store");
        assert!(!directory.status.success());
        assert!(String::from_utf8_lossy(&directory.stderr).contains("is a directory"));
        assert!(p.dir.join("store").is_dir());
        for path in [
            "",
            ".",
            "keep/",
            "keep//",
            #[cfg(windows)]
            "keep\\",
        ] {
            let output = write(path);
            assert!(!output.status.success(), "{command} {path:?}");
            assert!(String::from_utf8_lossy(&output.stderr).contains("file name"));
            assert_eq!(fs::read(p.dir.join("keep")).unwrap(), b"previous work");
        }
        #[cfg(unix)]
        {
            assert!(write("keep\\").status.success());
            assert!(p.dir.join("keep\\").is_file());
            assert_eq!(fs::read(p.dir.join("keep")).unwrap(), b"previous work");
        }
    }
}

#[test]
fn destinations_cannot_replace_recorded_inputs() {
    let mut p = Project::new("inputs", false);
    p.write("cube.mw", "units m\na=box\npart cube=a");
    let run = p.step(&["run", "cube.mw", "--project", "store"], Value::Null);
    let cube = run["revision"].as_str().unwrap();
    let source = ["--to", "model.glb", "--project", "store"];
    p.step(&[&["export", cube], &source[..]].concat(), Value::Null);
    let original = fs::read(p.dir.join("model.glb")).unwrap();
    let import = p.step(&["import", "model.glb", "--project", "store"], Value::Null);
    let imported = import["revision"].as_str().unwrap();
    for request in [
        &["export", imported][..],
        &["sheet", imported],
        &["sheet", cube, "--before", imported],
    ] {
        let output = p.output(&[request, &source[..]].concat());
        assert!(!output.status.success(), "{request:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("holds input 'source'"));
        assert_eq!(fs::read(p.dir.join("model.glb")).unwrap(), original);
    }
    // Other files remain replaceable by a revision with inputs.
    for _ in 0..2 {
        let copy = ["export", imported, "--to", "copy.glb", "--project", "store"];
        p.step(&copy, Value::Null);
    }
}

#[test]
fn request_replies_when_the_project_cannot_open() {
    let p = Project::new("blocked", false);
    p.write("blocked", "a file where the project folder belongs");
    p.write("request.json", r#"{"request":"reference","id":[7]}"#);
    let output = p.output(&["request", "request.json", "--project", "blocked"]);
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(reply["id"], json!([7]));
    assert_eq!(reply["ok"], false);
    assert!(!reply["error"]["message"].as_str().unwrap().is_empty());
}

#[test]
fn export_options_apply_to_custom_units_and_disk_verification() {
    let mut p = Project::new("scale", true);
    let script = "units spans\na=box\npart cube=a";
    p.write("cube.mw", script);
    let run = p.step(
        &["run", "cube.mw"],
        json!({"request":"run","script":script}),
    );
    let id = run["revision"].as_str().unwrap();
    let args = ["export", id, "--to", "custom.glb"];
    let error = p.output(&args);
    assert!(String::from_utf8_lossy(&error.stderr).contains("meters_per_unit"));
    let mut args = args.to_vec();
    args.extend(["--meters-per-unit", "0.25"]);
    let flat = p.step(
        &args,
        json!({"request":"export","revision":id,"path":"custom.glb","meters_per_unit":0.25}),
    );
    args.extend(["--smooth-angle", "120"]);
    let smooth = p.step(&args, json!({"request":"export","revision":id,"path":"custom.glb","meters_per_unit":0.25,"smooth_angle_degrees":120}));
    assert_ne!(smooth["file"]["digest"], flat["file"]["digest"]);
    assert_eq!(smooth["export"], smooth["verification"]);
    assert_eq!(smooth["verification"]["meters_per_unit"], 0.25);
    assert_eq!(smooth["verification"]["matches"], true);
}

#[test]
fn scene_parts_follow_name_order_in_run_sheet_and_glb() {
    let mut p = Project::new("order", false);
    p.write("reverse.mw", "a=grid\nb=box\npart Zebra=a\npart Alpha=b");
    let output = p.output(&["run", "reverse.mw"]);
    assert!(output.status.success());
    // Inspect the wire order before a JSON map can sort the keys.
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.find("\"Alpha\"").unwrap() < text.find("\"Zebra\"").unwrap());
    let run: Value = serde_json::from_str(&text).unwrap();
    let id = run["revision"].as_str().unwrap();
    p.sheet(id, None, &["Alpha", "Zebra"]);
    p.step(&["export", id, "--to", "order.glb"], Value::Null);
    let bytes = fs::read(p.dir.join("order.glb")).unwrap();
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let gltf: Value = serde_json::from_slice(&bytes[20..20 + len]).unwrap();
    let names: Vec<_> = gltf["scenes"][0]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            gltf["nodes"][i.as_u64().unwrap() as usize]["name"]
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(names, ["Alpha", "Zebra"]);
}

struct Server {
    child: Child,
    reader: BufReader<ChildStdout>,
}

impl Server {
    fn send(&mut self, line: &str) -> Value {
        serde_json::from_str(&self.exchange(line)).unwrap()
    }

    fn exchange(&mut self, line: &str) -> String {
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").unwrap();
        let mut response = String::new();
        self.reader.read_line(&mut response).unwrap();
        response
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
            .all(|op| op["source"] == "measurements")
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
