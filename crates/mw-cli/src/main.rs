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
    for (part, id) in scene.roots() {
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
