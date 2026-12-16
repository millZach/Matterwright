use serde_json::{Value, json};
use std::{fs, process::Command};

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
            ("box", "disk")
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
