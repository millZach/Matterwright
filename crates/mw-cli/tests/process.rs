use serde_json::{Value, json};
use std::{fs, process::Command};

#[test]
fn invalid_calls_retain_context_and_failed_operations_report_stats() {
    let path = std::env::temp_dir().join(format!("mw-errors-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let fail = |call: Value| {
        let recipe = json!({
            "nodes":{"b":call,"r":{"op":"rotate","inputs":["b"],"params":{"axis":[0,0,0]}}},
            "outputs":{"thing":"r"}
        });
        fs::write(path.join("input.json"), recipe.to_string()).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_mw"))
            .current_dir(&path)
            .args(["run", "input.json", "--stats"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        (String::from_utf8(output.stderr).unwrap(), output.stdout)
    };
    for mut call in [
        json!({"params":[1,2,3]}),
        json!({"version":"1"}),
        json!({"prams":{}}),
    ] {
        call["op"] = json!("box");
        call["location"] = json!("model:10");
        let (error, _) = fail(call);
        assert!(
            error.contains("model:10: box in node b for thing:"),
            "{error}"
        );
    }
    let (error, stdout) = fail(json!({"op":"box","params":{"size":[1,2]}}));
    assert!(error.contains("size"));
    let result: Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(result["stats"]["operations"], json!([]));
    let (error, stdout) = fail(json!({"op":"box"}));
    assert!(error.contains("rotate in node r") && error.contains("axis"));
    let result: Value = serde_json::from_slice(&stdout).unwrap();
    let stats = &result["stats"];
    assert_eq!(stats["computed"], 1);
    assert_eq!(stats["cache_hits"], 0);
    assert_eq!(stats["operations"][0]["source"], "computed");
    let failed = &stats["operations"][1];
    assert_eq!(failed["operation"], "rotate");
    assert_eq!(failed["source"], "failed");
    assert!(failed["elapsed_ns"].is_u64());
    assert!(
        fs::read_dir(path.join(".matterwright/revisions"))
            .unwrap()
            .next()
            .is_none()
    );
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn failed_revision_save_retains_completed_visits() {
    let path = std::env::temp_dir().join(format!("mw-save-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let recipe = r#"{"nodes":{"b":{"op":"box"}},"outputs":{"body":"b"}}"#;
    fs::write(path.join("input.json"), recipe).unwrap();
    let run = |project: &str| {
        Command::new(env!("CARGO_BIN_EXE_mw"))
            .current_dir(&path)
            .args(["run", "input.json", "--project", project, "--stats"])
            .output()
            .unwrap()
    };
    let first: Value = serde_json::from_slice(&run("good").stdout).unwrap();
    let id = first["revision"].as_str().unwrap();
    fs::create_dir_all(path.join("bad/revisions").join(id)).unwrap();
    let failed = run("bad");
    assert_eq!(failed.status.code(), Some(1));
    assert!(!failed.stderr.is_empty());
    let result: Value = serde_json::from_slice(&failed.stdout).unwrap();
    assert_eq!(result["stats"]["computed"], 1);
    assert_eq!(result["stats"]["operations"][0]["operation"], "box");
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn edited_branch_reuses_unchanged_disk_objects_across_processes() {
    let path = std::env::temp_dir().join(format!("mw-process-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let mut recipe = json!({
        "nodes": {
            "base": {"op":"box","params":{"size":[2,4,6]}},
            "moved":{"op":"translate","inputs":["base"],"params":{"offset":[0,0,3]}},
            "turned":{"op":"rotate","inputs":["moved"],"params":{"angle":90}},
            "fixed":{"op":"box","params":{"size":[1,1,2]}},
            "unused":{"op":"scale","inputs":["fixed"]}
        },
        "outputs":{"body":"turned","pin":"fixed"}
    });
    let run = |input: &Value| {
        fs::write(path.join("input.json"), input.to_string()).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_mw"))
            .current_dir(&path)
            .args(["run", "input.json", "--project", "project", "--stats"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let first = run(&recipe);
    assert_eq!(first["stats"]["computed"], 4);
    assert_eq!(first["stats"]["cache_hits"], 0);
    #[cfg(any(windows, target_os = "linux"))]
    assert!(first["stats"]["peak_memory_bytes"].as_u64().unwrap() > 0);
    let warm = run(&recipe);
    assert_eq!(first["parts"], warm["parts"]);
    assert_eq!(first["revision"], warm["revision"]);
    assert_eq!(warm["stats"]["computed"], 0);
    assert_eq!(warm["stats"]["cache_hits"], 2);

    recipe["nodes"]["moved"]["params"]["offset"][2] = json!(5);
    let edited = run(&recipe);
    assert_eq!(edited["parts"]["pin"], first["parts"]["pin"]);
    assert_ne!(edited["parts"]["body"]["id"], first["parts"]["body"]["id"]);
    assert_eq!(
        edited["parts"]["body"]["measurements"]["bounds"]["max"][2],
        8.
    );
    let stats = &edited["stats"];
    assert_eq!(stats["computed"], 2);
    assert_eq!(stats["cache_hits"], 2);
    let events = stats["operations"].as_array().unwrap();
    let trace: Vec<_> = events
        .iter()
        .map(|op| {
            (
                op["operation"].as_str().unwrap(),
                op["source"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        trace,
        [
            ("box", "disk"),
            ("translate", "computed"),
            ("rotate", "computed"),
            ("box", "measurements")
        ]
    );
    for (i, event) in events.iter().enumerate() {
        assert_eq!(
            event["node"] == first["stats"]["operations"][i]["node"],
            i == 0 || i == 3
        );
        assert!(event["elapsed_ns"].is_u64());
    }
    assert_eq!(
        fs::read_dir(path.join("project/objects")).unwrap().count(),
        6
    );
    fs::remove_dir_all(path).unwrap();
}
