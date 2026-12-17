//! Matterwright command-line host.
use mw_core::{Recipe, Registry, Session};
use mw_engine::{Action, Engine, Options, Request, Response, USAGE};
use mw_geom::Mesh;
use serde_json::{Value as Json, json};
use std::{
    env,
    error::Error,
    ffi::OsString,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = if args.first().is_some_and(|s| s == "ops") {
        mw_engine::registry()
            .map_err(Into::into)
            .and_then(|reg| execute(reg, args.into_iter()))
            .map(|text| print!("{text}"))
    } else {
        command(args)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mw: {e}");
            ExitCode::FAILURE
        }
    }
}

fn execute(registry: Registry<Mesh>, mut args: impl Iterator<Item = OsString>) -> Result<String> {
    match (args.next(), args.next(), args.next()) {
        (Some(cmd), None, None) if cmd == "ops" => Ok(registry.reference()),
        (Some(cmd), Some(flag), None) if cmd == "ops" && flag == "--json" => {
            Ok(format!("{}\n", serde_json::to_string(&registry)?))
        }
        _ => Err(USAGE.into()),
    }
}

fn command(args: Vec<OsString>) -> Result<()> {
    if let [cmd, root, address] = args.as_slice()
        && cmd == "review-server"
    {
        let address = address.to_str().ok_or(USAGE)?.parse()?;
        return mw_view::serve(Path::new(root), address).map_err(Into::into);
    }
    let mut args = args.into_iter();
    let command = args.next().ok_or(USAGE)?;
    let name = command.to_str().ok_or(USAGE)?;
    let mut project = PathBuf::from(Session::<Mesh>::DEFAULT_PROJECT);
    let mut inputs = Vec::new();
    if name == "run" {
        inputs.push(args.next().ok_or(USAGE)?);
    }
    let mut fields = json!({"request":name});
    let mut parent = None;
    let mut parts = Vec::new();
    let mut stats = false;
    while let Some(arg) = args.next() {
        match (name, arg.to_str()) {
            (_, Some("--project")) => project = args.next().ok_or(USAGE)?.into(),
            ("run", Some("--stats")) => stats = true,
            ("run" | "describe", Some("--part")) => parts.push(word(args.next())?),
            ("run", Some("--parent")) => parent = Some(word(args.next())?),
            ("review", Some("--stop")) => fields["stop"] = true.into(),
            ("review", Some("--address")) => fields["address"] = word(args.next())?.into(),
            ("pins", Some("--wait")) => fields["wait_seconds"] = number(args.next())?,
            ("check" | "sheet" | "compare" | "review", Some("--before")) => {
                fields["before"] = word(args.next())?.into()
            }
            ("sheet" | "export", Some("--to")) => fields["path"] = word(args.next())?.into(),
            ("export", Some("--meters-per-unit")) => {
                fields["meters_per_unit"] = number(args.next())?
            }
            ("export", Some("--smooth-angle")) => {
                fields["smooth_angle_degrees"] = number(args.next())?
            }
            ("sheet", Some("--options")) => {
                fields["options"] = read_json(&PathBuf::from(args.next().ok_or(USAGE)?))?
            }
            ("compare", Some("--region")) => {
                fields["region"] = read_json(&PathBuf::from(args.next().ok_or(USAGE)?))?
            }
            ("compare", Some("--samples")) => fields["samples"] = count(args.next())?,
            ("describe", Some("--pair-budget")) => fields["pair_budget"] = count(args.next())?,
            ("import", Some("--format")) => fields["format"] = word(args.next())?.into(),
            ("import", Some("--units")) => fields["units"] = word(args.next())?.into(),
            (_, Some(s)) if s.starts_with('-') => return Err(USAGE.into()),
            _ => inputs.push(arg),
        }
    }
    match (name, inputs.as_slice()) {
        ("serve", []) => {
            return serve(Engine::open(
                project,
                Options {
                    helper: Some(env::current_exe()?),
                },
            )?);
        }
        ("request", [] | [_]) => {
            let mut bytes = Vec::new();
            if let Some(file) = inputs.first() {
                bytes = fs::read(file)?;
            } else {
                io::stdin().read_to_end(&mut bytes)?;
            }
            // A host reading one reply per request gets one even when the project cannot open.
            return match Engine::open(project, Options::default()) {
                Ok(engine) => {
                    let mut engine = engine.one_shot(env::current_exe()?);
                    respond(&bytes, |request| engine.handle(request))
                }
                Err(e) => respond(&bytes, |request| Response::new(request.id, Err(e.into()))),
            };
        }
        ("reference", []) => {}
        ("run", [file]) => {
            let path = Path::new(file);
            let open = || File::open(path).map_err(|e| format!("{}: {e}", path.display()));
            let (script, recipe) = if file.as_encoded_bytes().ends_with(b".json") {
                (None, Some(Recipe::read_json(BufReader::new(open()?))?))
            } else {
                let mut text = String::new();
                open()?.read_to_string(&mut text)?;
                (Some(text), None)
            };
            let action = Action::Run {
                script,
                recipe,
                stats,
                parent,
                parts: (!parts.is_empty()).then_some(parts),
            };
            return print_result(
                name,
                Engine::open(project, Options::default())?.handle(action.into()),
            );
        }
        ("import", [path]) => fields["path"] = path.to_str().ok_or(USAGE)?.into(),
        ("check", [revision, checks]) => {
            fields["revision"] = revision.to_str().ok_or(USAGE)?.into();
            fields["checks"] = read_json(Path::new(checks))?;
        }
        ("review", []) if fields["stop"] == true => {}
        ("describe" | "show" | "sheet" | "compare" | "export" | "pins" | "review", [revision]) => {
            fields["revision"] = revision.to_str().ok_or(USAGE)?.into();
        }
        _ => return Err(USAGE.into()),
    }
    if !parts.is_empty() {
        fields["parts"] = json!(parts);
    }
    let request = serde_json::from_value(fields).map_err(|e| format!("{e}\n{USAGE}"))?;
    print_result(
        name,
        Engine::open(project, Options::default())?
            .one_shot(env::current_exe()?)
            .handle(request),
    )
}

fn word(arg: Option<OsString>) -> Result<String> {
    arg.ok_or(USAGE)?.into_string().map_err(|_| USAGE.into())
}

fn count(arg: Option<OsString>) -> Result<Json> {
    Ok(json!(word(arg)?.parse::<usize>().map_err(|_| USAGE)?))
}

fn number(arg: Option<OsString>) -> Result<Json> {
    let value = word(arg)?.parse::<f64>().map_err(|_| USAGE)?;
    Ok(serde_json::Number::from_f64(value)
        .ok_or("expected a finite number")?
        .into())
}

fn read_json(path: &Path) -> Result<Json> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn print_result(name: &str, response: Response) -> Result<()> {
    if let Some(error) = response.error {
        let error: mw_engine::Failure = serde_json::from_str(error.get())?;
        if let Some(stats) = error.details.get("stats") {
            println!("{}", json!({"stats":stats}));
        }
        return Err(error.message.into());
    }
    let result = response.result.ok_or("missing result")?;
    if name == "reference" {
        let data: Json = serde_json::from_str(result.get())?;
        print!("{}", data["text"].as_str().ok_or("missing reference text")?);
    } else {
        println!("{}", result.get());
    }
    Ok(())
}

fn respond(input: &[u8], handle: impl FnOnce(Request) -> Response) -> Result<()> {
    let response = match serde_json::from_slice::<Request>(input) {
        Ok(request) => handle(request),
        Err(e) => Response::invalid(input, e),
    };
    let encoded = serde_json::to_vec(&response);
    write_response(io::stdout().lock(), response.id, encoded)
}

fn write_response(
    mut out: impl Write,
    id: Option<mw_engine::RawJson>,
    encoded: serde_json::Result<Vec<u8>>,
) -> Result<()> {
    let mut line = encoded.or_else(|e| {
        let failure = Response::new(id, Err(format!("cannot encode response: {e}").into()));
        serde_json::to_vec(&failure)
    })?;
    line.push(b'\n');
    out.write_all(&line)?;
    out.flush()?;
    Ok(())
}

fn serve(mut engine: Engine) -> Result<()> {
    for line in io::stdin().lock().split(b'\n') {
        respond(&line?, |request| engine.handle(request))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mw_core::{Kind, Operation, Parameter, Value};

    #[test]
    fn encoding_failure_leaves_two_complete_replies() {
        let failure = mw_engine::Failure {
            message: "x".into(),
            details: json!(123), // This cannot be flattened into the error object.
        };
        let id = serde_json::from_str("7").unwrap();
        let mut out = Vec::new();
        write_response(&mut out, Some(id), serde_json::to_vec(&failure)).unwrap();
        let next = Response::new(None, Ok(json!({})));
        write_response(&mut out, None, serde_json::to_vec(&next)).unwrap();
        let replies: Vec<Json> = out
            .as_slice()
            .lines()
            .map(|s| serde_json::from_str(&s.unwrap()).unwrap())
            .collect();
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0]["id"], 7);
        assert_eq!(replies[0]["ok"], false);
        assert!(
            replies[0]["error"]["message"]
                .as_str()
                .unwrap()
                .contains("encode")
        );
        assert_eq!(replies[1], json!({"ok":true,"result":{}}));
    }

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
