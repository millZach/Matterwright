//! Matterwright command-line host.
use mw_core::{Recipe, Registry, Session};
use mw_geom::Mesh;
use serde_json::{Map, json};
use std::{
    env, error::Error, ffi::OsString, fs::File, io::BufReader, path::PathBuf, process::ExitCode,
};

const USAGE: &str = "usage: mw ops [--json] | mw run <recipe.json> [--project <folder>] [--stats]";

fn main() -> ExitCode {
    let mut registry = Registry::default();
    let result = mw_geom::register(&mut registry)
        .map_err(Into::into)
        .and_then(|()| execute(registry, env::args_os().skip(1)));
    match result {
        Ok(output) => {
            print!("{output}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("mw: {e}");
            ExitCode::FAILURE
        }
    }
}

fn execute(
    registry: Registry<Mesh>,
    mut args: impl Iterator<Item = OsString>,
) -> Result<String, Box<dyn Error>> {
    match args.next().as_deref().and_then(|s| s.to_str()) {
        Some("ops") => match args.next() {
            None => Ok(registry.reference()),
            Some(flag) if flag == "--json" && args.next().is_none() => {
                Ok(format!("{}\n", serde_json::to_string(&registry)?))
            }
            _ => Err(USAGE.into()),
        },
        Some("run") => {
            let path = PathBuf::from(args.next().ok_or(USAGE)?);
            let mut project = PathBuf::from(Session::<Mesh>::DEFAULT_PROJECT);
            let mut stats = false;
            while let Some(flag) = args.next() {
                match flag.to_str() {
                    Some("--project") => project = args.next().ok_or(USAGE)?.into(),
                    Some("--stats") => stats = true,
                    _ => return Err(USAGE.into()),
                }
            }
            let file = File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let recipe = Recipe::read_json(BufReader::new(file))?;
            let mut session = Session::open(project, registry, Session::<Mesh>::DEFAULT_BUDGET)?;
            let mut result = run(&mut session, recipe).inspect_err(|_| {
                if stats {
                    println!("{}", json!({"stats": session.stats()}));
                }
            })?;
            if stats {
                result["stats"] = json!(session.stats());
            }
            Ok(format!("{result}\n"))
        }
        _ => Err(USAGE.into()),
    }
}

fn run(session: &mut Session<Mesh>, recipe: Recipe) -> mw_core::Result<serde_json::Value> {
    let scene = session.prepare(recipe)?;
    let mut parts = Map::new();
    for (part, id) in scene.parts() {
        let mesh = session.evaluate(&scene, &part)?;
        parts.insert(part, json!({"id": id, "measurements": mesh.measure()}));
    }
    let revision = session.save_revision(&scene, None)?;
    Ok(json!({"revision":revision, "units":scene.settings().units, "parts":parts}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mw_core::{Kind, Operation, Parameter, Value};

    fn sample_many() -> Operation<Mesh> {
        let parameter = |name, kind, default| Parameter {
            name,
            kind,
            unit: "",
            default: Some(default),
        };
        Operation {
            name: "sample_many",
            version: 1,
            description: "Sample the first point of each input.",
            inputs: &["mesh"],
            repeat_last: true,
            output: "samples",
            params: vec![
                parameter("level", Kind::Integer, Value::Integer(2)),
                parameter("enabled", Kind::Boolean, Value::Boolean(true)),
                parameter("label", Kind::Text, Value::Text("aile".into())),
            ],
            evaluate: |mut params, inputs| {
                assert_eq!(params.take_integer("level")?, -3);
                assert!(!params.take_boolean("enabled")?);
                assert_eq!(params.take_text("label")?, "翼");
                Mesh::from_faces(inputs.iter().map(|m| m.positions()[0]).collect(), &[])
            },
        }
    }

    #[test]
    fn repeated_inputs_and_new_kinds_appear_in_both_references() {
        let registry = || {
            let mut reg = Registry::default();
            reg.register(sample_many()).unwrap();
            reg
        };
        let text = execute(registry(), ["ops".into()].into_iter()).unwrap();
        assert!(text.contains(
            r#"sample_many@1(mesh+, level Integer=2, enabled Boolean=true, label Text="aile")"#
        ));
        let data = execute(registry(), ["ops".into(), "--json".into()].into_iter()).unwrap();
        let ops: serde_json::Value = serde_json::from_str(&data).unwrap();
        let op = &ops["sample_many"];
        assert_eq!(op["inputs"], json!(["mesh"]));
        assert_eq!(op["repeat_last"], true);
        for (i, (kind, default)) in [
            ("integer", json!(2)),
            ("boolean", json!(true)),
            ("text", json!("aile")),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(op["params"][i]["kind"], kind);
            assert_eq!(op["params"][i]["default"], default);
        }
        let mut invalid = sample_many();
        invalid.inputs = &[];
        assert!(Registry::default().register(invalid).is_err());
    }

    #[test]
    fn repeated_inputs_are_required_checked_hashed_and_evaluated_in_order() {
        let mut registry = Registry::default();
        mw_geom::register(&mut registry).unwrap();
        registry.register(sample_many()).unwrap();
        let path = env::temp_dir().join(format!("mw-repeat-{}", std::process::id()));
        let mut session = Session::open(&path, registry, 0).unwrap();
        let recipe = |inputs: &[&str], params| {
            serde_json::from_value(json!({
                "nodes":{
                    "a":{"op":"box"},
                    "b":{"op":"box","params":{"size":[2,2,2]}},
                    "one":{"op":"sample_many","inputs":["a"]},
                    "x":{"op":"sample_many","inputs":inputs,"params":params}
                },
                "outputs":{"part":"x"}
            }))
            .unwrap()
        };
        let defaults = |inputs: &[&str]| recipe(inputs, json!({}));
        let empty = session.prepare(defaults(&[])).unwrap_err();
        assert!(empty.message.contains("at least 1 input"));
        let wrong_kind = session.prepare(defaults(&["a", "one"])).unwrap_err();
        assert!(wrong_kind.message.contains("one must be mesh"));
        let base = session.prepare(defaults(&["a", "b"])).unwrap();
        let id = base.parts()["part"];
        for inputs in [&["a"][..], &["a", "a"], &["a", "b", "b"], &["b", "a"]] {
            let changed = session.prepare(defaults(inputs)).unwrap();
            assert_ne!(changed.parts()["part"], id);
        }
        let explicit = session.prepare(base.recipe()).unwrap();
        assert_eq!(explicit.parts()["part"], id);
        for params in [
            json!({"level":-3}),
            json!({"enabled":false}),
            json!({"label":"翼"}),
        ] {
            let changed = session.prepare(recipe(&["a", "b"], params)).unwrap();
            assert_ne!(changed.parts()["part"], id);
        }
        for (key, value, reason) in [
            ("level", json!(2.0), "Integer"),
            ("level", json!(2.5), "Integer"),
            ("level", json!(u64::MAX), "Integer"),
            ("enabled", json!(1), "Boolean"),
            ("label", json!(true), "Text"),
            ("label", json!("a\u{85}b"), "control"),
            ("label", json!("x".repeat(257)), "256"),
        ] {
            let err = session
                .prepare(recipe(&["a"], json!({key: value})))
                .unwrap_err();
            assert!(
                err.message.contains(key) && err.message.contains(reason),
                "{err}"
            );
        }
        let params = json!({"level":-3,"enabled":false,"label":"翼"});
        let scene = session.prepare(recipe(&["b", "a", "a"], params)).unwrap();
        let mesh = session.evaluate(&scene, "part").unwrap();
        assert_eq!(mesh.positions(), &[[-1.; 3], [-0.5; 3], [-0.5; 3]]);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn one_registration_drives_ops_and_recipe_validation() {
        let registry = || {
            let mut reg = Registry::default();
            reg.register(Operation {
                name: "sample",
                version: 7,
                description: "Test operation.",
                params: vec![Parameter {
                    name: "depth",
                    unit: "scene",
                    kind: Kind::Float,
                    default: Some(Value::Float(2.)),
                }],
                inputs: &[],
                repeat_last: false,
                output: "mesh",
                evaluate: |_, _| unreachable!("validation must be lazy"),
            })
            .unwrap();
            reg
        };
        let text = execute(registry(), ["ops".into()].into_iter()).unwrap();
        assert!(text.contains("sample@7(depth Float=2.0 scene)"));
        let data = execute(registry(), ["ops".into(), "--json".into()].into_iter()).unwrap();
        let ops: serde_json::Value = serde_json::from_str(&data).unwrap();
        assert_eq!(ops["sample"]["params"][0]["name"], "depth");

        let path = env::temp_dir().join(format!("mw-register-{}", std::process::id()));
        let mut session = Session::open(&path, registry(), 0).unwrap();
        let call = session.registry().get("sample").unwrap().call();
        assert_eq!(call.version, Some(7));
        assert_eq!(call.params["depth"], 2.);
        let mut recipe = Recipe::default();
        recipe.nodes.insert("x".into(), call);
        recipe.outputs.insert("part".into(), "x".into());
        session.prepare(recipe.clone()).unwrap();
        recipe
            .nodes
            .get_mut("x")
            .unwrap()
            .params
            .insert("depth".into(), json!("bad"));
        assert!(
            session
                .prepare(recipe)
                .unwrap_err()
                .message
                .contains("depth")
        );
        std::fs::remove_dir_all(path).unwrap();
    }
}
