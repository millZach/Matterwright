use serde_json::Value;
use std::{env, fs, path::PathBuf, process::Command};

fn trial(label: &str, blender: bool, args: &[&str]) -> (String, Value) {
    let path = env::temp_dir().join(format!("mw-bench-{label}-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let bench = PathBuf::from(env!("CARGO_BIN_EXE_mw-bench"));
    let engine = bench.with_file_name(format!("mw{}", env::consts::EXE_SUFFIX));
    // Cargo only provides CARGO_BIN_EXE_* for the package being tested.
    // In workspace CI mw-cli's integration tests already build this sibling.
    if !engine.is_file() {
        let mut build = Command::new(env!("CARGO"));
        build.args(["build", "--locked", "-p", "mw-cli"]);
        if !cfg!(debug_assertions) {
            build.arg("--release");
        }
        assert!(build.status().unwrap().success());
    }
    let mut command = Command::new(&bench);
    if !blender {
        command.env_remove("BLENDER");
    }
    let run = command
        .args(["run", "--scale", "0.05", "--repeats", "1", "--out"])
        .arg(&path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let json = path.join("result.json");
    let results = serde_json::from_slice(&fs::read(&json).unwrap()).unwrap();
    let table = fs::read_to_string(path.join("table.md")).unwrap();
    assert_eq!(run.stdout, table.as_bytes());
    let replay = Command::new(bench)
        .arg("report")
        .arg(json)
        .output()
        .unwrap();
    assert!(replay.status.success());
    assert_eq!(replay.stdout, table.as_bytes());
    assert_eq!(fs::read_dir(&path).unwrap().count(), 2);
    fs::remove_dir_all(path).unwrap();
    (table, results)
}

#[test]
fn real_engine_every_workload_without_blender() {
    let (table, results) = trial("mw", false, &[]);
    assert!(table.contains("engine only"));
    assert_eq!(results["scale"], 0.05);
    let rows = results["series"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    for (i, row) in rows.iter().enumerate() {
        let sample = &row["samples"][0];
        assert!(sample["data"].is_null());
        assert!(sample["serve"]["resident_bytes"].as_u64().unwrap() > 0);
        if i == 0 {
            assert!(sample["run"].is_null());
            continue;
        }
        for mode in ["serve", "run"] {
            let t = &sample[mode];
            assert!(t["peak_bytes"].as_u64().unwrap() > 0);
            assert!(t["build_ms"].as_f64().unwrap() > 0.);
            assert_eq!(t["edits_ms"].as_array().unwrap().len(), 1);
        }
        assert_eq!(sample["serve"]["requests"].as_array().unwrap().len(), 2);
    }
}

#[test]
fn real_blender_if_configured() {
    if env::var_os("BLENDER").is_none_or(|s| s.is_empty()) {
        return;
    }
    let (table, results) = trial("both", true, &["--only", "one", "--only", "small"]);
    assert!(!table.contains("not comparable"));
    assert_eq!(results["series"].as_array().unwrap().len(), 2);
    for path in ["data", "copy"] {
        let check = &results["series"][0]["samples"][0][path]["checks"][0];
        assert_eq!(check["blender_counts"], serde_json::json!([2018, 2016]));
        assert_eq!(check["mw_counts"], check["blender_counts"]);
        assert!(check["fraction"].as_f64().unwrap() <= 5e-7);
    }
}
