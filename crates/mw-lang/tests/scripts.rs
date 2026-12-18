use mw_core::{Kind, Operation, Parameter, Recipe, Registry, Scene, Session, Value};
use mw_geom::Mesh;
use mw_lang::{parse, print, reference};
use serde_json::json;
use std::{
    fmt::Write,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const BOX: &str = include_str!("scripts/box.mw");
const SAIL: &str = include_str!("scripts/sail.mw");
const HARP: &str = include_str!("scripts/harp.mw");
const NET: &str = include_str!("scripts/net.mw");
const AWKWARD: &str = r##"# Both outputs refer forward to the same node.
part "Wing #1"=part
part mirror=part
part=translate box offset=[-0.0,2e-12,-3E+2] | collect 32 box serial=-7 locked=false label="雪 \"#1\" | λ"
box=scale 32
32=box
_1=box size=[4,5,6] # reserved by the author
"λ | 42"=box
""=box
"##;

fn geometry() -> Registry<Mesh> {
    let mut registry = Registry::default();
    mw_geom::register(&mut registry).unwrap();
    registry
}

fn registry() -> Registry<Mesh> {
    let mut registry = geometry();
    let required = |name, kind| Parameter {
        name,
        kind,
        unit: "",
        default: None,
    };
    registry
        .register(Operation {
            name: "collect",
            version: 3,
            description: "Group ordered meshes.",
            inputs: &["mesh"],
            repeat_last: true,
            output: "assembly",
            params: vec![
                required("serial", Kind::Integer),
                required("locked", Kind::Boolean),
                required("label", Kind::Text),
            ],
            evaluate: |_, _| panic!("parsing and preparation must never call the evaluator"),
        })
        .unwrap();
    registry
}

// Only the host tests use a store. Each session has its own project.
struct Project(PathBuf);

impl Project {
    fn open() -> (Self, Session<Mesh>) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = PathBuf::from("target").join(format!(
            "lang-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let session = Session::open(&path, registry(), 0).unwrap();
        (Self(path), session)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

// Check every node, including unused ones. A new text necessarily has its own
// locations. Reprinting must reproduce exactly that text.
fn round_trip<T>(registry: &Registry<T>, recipe: &Recipe) -> Recipe {
    let canonical = print(recipe);
    let parsed = parse(&canonical, registry).unwrap();
    assert_eq!(print(&parsed), canonical);
    assert_eq!(recipe.nodes.len(), parsed.nodes.len());
    for (name, call) in &recipe.nodes {
        let new = &parsed.nodes[name];
        assert_eq!(call.op, new.op);
        assert_eq!(call.version, new.version);
        assert_eq!(call.inputs, new.inputs);
        assert_eq!(call.params, new.params);
        assert!(new.location.is_some());
    }
    assert_eq!(recipe.outputs, parsed.outputs);
    assert_eq!(recipe.inputs, parsed.inputs);
    assert_eq!(recipe.settings, parsed.settings);
    parsed
}

fn check_recipe(host: &mut Session<Mesh>, recipe: Recipe) -> Scene {
    let parsed = round_trip(host.registry(), &recipe);
    let labels: Vec<_> = recipe.nodes.keys().cloned().collect();
    let original = host.prepare(recipe).unwrap();
    let round_trip = host.prepare(parsed).unwrap();
    assert_eq!(original.parts(), round_trip.parts());
    for label in &labels {
        assert_eq!(
            original.node(label).unwrap().id,
            round_trip.node(label).unwrap().id
        );
    }
    original
}

fn script(host: &mut Session<Mesh>, source: &str) -> Scene {
    let recipe = parse(source, host.registry()).unwrap();
    assert!(recipe.nodes.values().all(|call| call.location.is_some()));
    let scene = check_recipe(host, recipe);
    check_recipe(host, scene.recipe());
    scene
}

#[test]
fn examples_match_json_and_preserve_the_open_asymmetric_sail() {
    let (_project, mut host) = Project::open();
    for (source, recipe) in [
        (BOX, include_str!("../../../examples/box.recipe.json")),
        (SAIL, include_str!("../../../examples/sail.recipe.json")),
        (HARP, include_str!("scripts/harp.recipe.json")),
    ] {
        let scene = script(&mut host, source);
        let expected = check_recipe(&mut host, serde_json::from_str(recipe).unwrap());
        assert_eq!(expected.parts(), scene.parts());
        assert_eq!(expected.settings(), scene.settings());
        match source {
            BOX => {
                let mesh = host.evaluate(&scene, "body").unwrap();
                assert_eq!(mesh.measure().volume, Some(48.));
                assert_eq!(mesh.bounds().min, [-1., -2., 0.]);
                assert_eq!(mesh.bounds().max, [1., 2., 6.]);
            }
            SAIL => {
                let mesh = host.evaluate(&scene, "wind_sail").unwrap();
                assert_eq!(mesh.measure().volume, None);
                assert_eq!(mesh.indices(), [0, 1, 2, 3, 3, 2, 4]);
                let [x, y, z] = mesh.positions()[4];
                assert_eq!((x, z), (-4., 1.));
                assert!((y - 1.).abs() < 1e-12);
            }
            _ => {
                let node = scene.node("mobile").unwrap();
                assert_eq!(scene.recipe().nodes.len(), 12);
                assert_eq!(node.inputs, ["foot", "post", "arm", "left", "right", "tip"]);
                assert_eq!(
                    json!(node.params),
                    json!({"serial":7,"locked":true,"label":"Wind harp"})
                );
            }
        }
    }
}

#[test]
fn forward_names_quotes_pipes_order_repeated_inputs_and_defaults() {
    let (_project, mut host) = Project::open();
    let scene = script(&mut host, AWKWARD);
    let call = scene.node("part").unwrap();
    assert_eq!(call.inputs, ["_2", "32", "box"]);
    assert_eq!(json!(call.params["label"]), "雪 \"#1\" | λ");
    assert_eq!(scene.parts()["Wing #1"], scene.parts()["mirror"]);
    assert_eq!(
        json!(scene.node("32").unwrap().params["size"]),
        json!([1., 1., 1.])
    );
    let shifted = scene.node("_2").unwrap();
    let Value::Vec3(offset) = shifted.params["offset"] else {
        panic!()
    };
    assert_eq!(
        offset.map(f64::to_bits),
        [-0.0_f64, 2e-12, -300.].map(f64::to_bits)
    );
    assert_ne!(scene.node("_1").unwrap().id, shifted.id);
    let revised = script(
        &mut host,
        &AWKWARD.replace("32 box serial", "32 32 box serial"),
    );
    assert_ne!(scene.parts(), revised.parts());
    assert_eq!(
        revised.node("part").unwrap().inputs,
        ["_2", "32", "32", "box"]
    );
}

#[test]
fn large_inline_and_stored_arrays_share_ids_and_keep_provenance() {
    let (_project, mut host) = Project::open();
    let points = (0..512)
        .map(|x| format!("[{x},0,0]"))
        .collect::<Vec<_>>()
        .join(",\n");
    let faces = vec!["[0,1,2]"; 512].join(",");
    let source = format!(
        "units \"survey feet\"\ninput \"plan #1\"={}\nx=mesh@1 vertices=[\n{points}] faces=[{faces}]\npart sheet=x",
        "ef".repeat(32)
    );
    let scene = script(&mut host, &source);
    let normalized = scene.recipe();
    assert_eq!(normalized.inputs["plan #1"].to_string(), "ef".repeat(32));
    assert_eq!(normalized.settings.units, "survey feet");
    for field in ["vertices", "faces"] {
        assert!(normalized.nodes["x"].params[field]["literal"].is_string());
    }
    assert!(print(&normalized).len() < 400);
    script(
        &mut host,
        "x=mesh vertices=[] faces=[[],[0,4294967295]]\npart sheet=x",
    );
    script(
        &mut host,
        "x=mesh vertices=[ # tip\n [0,1,\n 2]] faces=[]\npart sheet=x",
    );
}

#[test]
fn core_failure_points_to_the_operation_inside_the_chain() {
    let (_project, mut host) = Project::open();
    let scene = script(
        &mut host,
        "# bad axis\r\n  λ=box | rotate axis=[0,0,0]\r\npart wing=λ",
    );
    assert_eq!(scene.node("_1").unwrap().location.as_deref(), Some("2:5"));
    let err = host.evaluate(&scene, "wing").unwrap_err();
    assert_eq!(err.location.as_deref(), Some("2:11"));
    assert!(err.to_string().contains("nonzero length"));
}

#[test]
fn reference_comes_from_the_supplied_registry() {
    let base = reference(&geometry());
    print!("{base}");
    assert!(base.contains("rotate@2 mesh axis:Vec3=[0.0,0.0,1.0] angle:Float(deg)=0.0"));
    assert!(!base.contains("collect"));
    let extended = reference(&registry());
    assert_eq!(extended.lines().count(), base.lines().count() + 1);
    assert!(
        extended.contains("collect@3 mesh+ serial:Integer locked:Boolean label:Text -> assembly")
    );
    assert!(base.contains(
        r#"net@1 points:Points(scene) columns:Integer closed:Boolean=false start:Text="open" end:Text="open" rows:Integer=0 faces:Faces=[] -> mesh  "#
    ));
}

#[test]
fn net_fixture_pins_identity_and_matches_mesh() {
    let (_project, mut host) = Project::open();
    let scene = script(&mut host, NET);
    assert_eq!(
        scene.parts()["hull"].to_string(),
        "a05a280463dc72786ea07281ee990e9bffa71717e70764c3e53f9d129c91e8b7"
    );
    let net_mesh = host.evaluate(&scene, "hull").unwrap();
    let mesh_source = "units mm\n\
shell=mesh vertices=[[0,0,-2],[2,0,0],[0,2,0],[-2,0,0],[0,-2,0],[1.5,0.25,3],[-0.25,1.5,3],[-1.5,-0.25,3],[0.25,-1.5,3],[0.5,0,5],[3,1,1.5]] \
faces=[[1,2,6,5],[2,3,7,6],[3,4,8,7],[4,1,5,8],[0,2,1],[0,3,2],[0,4,3],[0,1,4],[9,5,6],[9,6,7],[9,7,8],[9,8,5],[1,5,10]]\n\
part hull=shell\n";
    let expected_scene = script(&mut host, mesh_source);
    let expected_mesh = host.evaluate(&expected_scene, "hull").unwrap();
    assert_eq!(net_mesh, expected_mesh);
}

#[test]
fn unusual_names_and_mixed_input_kinds_work_without_a_mesh_registry() {
    let mut registry = Registry::<()>::default();
    for (name, inputs, output) in [
        ("floor #1", &[][..], "base+"),
        ("tile", &[][..], "panel+"),
        ("fit@home", &["base+", "panel+"][..], "wall"),
    ] {
        registry
            .register(Operation {
                name,
                version: 4,
                description: "first line\nsecond line",
                inputs,
                repeat_last: !inputs.is_empty(),
                output,
                params: vec![Parameter {
                    name: "A=B",
                    kind: Kind::Integer,
                    unit: "",
                    default: Some(Value::Integer(8)),
                }],
                evaluate: |_, _| Ok(()),
            })
            .unwrap();
    }
    let source =
        "w=\"floor #1\" | \"fit@home\"@4 t t \"A=B\"=-9223372036854775808\nt=tile\npart wall=w";
    let recipe = parse(source, &registry).unwrap();
    assert_eq!(recipe.nodes["w"].inputs, ["_1", "t", "t"]);
    assert_eq!(recipe.nodes["w"].params["A=B"], i64::MIN);
    round_trip(&registry, &recipe);
    let page = reference(&registry);
    assert!(page.contains(r#"-> "panel+"  first line second line"#));
    assert!(page.contains(
        r#""fit@home"@4 "base+" "panel+"+ "A=B":Integer=8 -> wall  first line second line"#
    ));
    for (bad, column, expected) in [
        ("w=\"fit@home\" t t\nt=tile", 14, "base"),
        ("w=\"floor #1\" | \"fit@home\"", 26, "panel"),
    ] {
        let err = parse(bad, &registry).unwrap_err();
        assert_eq!((err.line, err.column), (1, column));
        assert!(err.expected.contains(expected));
    }
}

#[test]
fn deep_dependencies_and_malformed_nesting_do_not_use_the_rust_call_stack() {
    let (_project, mut host) = Project::open();
    let mut text = String::new();
    for i in 0..4096 {
        writeln!(text, "{i}=scale {}", i + 1).unwrap();
    }
    text.push_str("4096=box\npart deep=0");
    script(&mut host, &text);
    let bad = format!("x=mesh vertices={}", "[".repeat(65536));
    let err = parse(&bad, host.registry()).unwrap_err();
    assert_eq!((err.line, err.column), (1, 19));
}

#[test]
fn every_single_character_deletion_duplication_and_neighbor_swap() {
    let (_project, mut host) = Project::open();
    for source in [BOX, SAIL, HARP, AWKWARD] {
        let chars: Vec<_> = source.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            for action in 0..3 {
                let mut changed = chars.clone();
                match action {
                    0 => {
                        changed.remove(i);
                    }
                    1 => changed.insert(i, c),
                    _ => changed.swap(i, (i + 1) % chars.len()),
                }
                let source: String = changed.iter().collect();
                if let Ok(recipe) = parse(&source, host.registry()) {
                    check_recipe(&mut host, recipe);
                }
            }
        }
    }
}

#[test]
fn line_break_errors_preserve_the_source_spelling() {
    let registry = geometry();
    for newline in ["\n", "\r", "\r\n"] {
        let source = format!("a=box{newline}x=box@{newline}part x=x");
        let err = parse(&source, &registry).unwrap_err();
        assert_eq!((err.line, err.column), (2, 7));
        assert_eq!(err.found, newline);
        assert!(err.to_string().ends_with("found end of line"));
    }
}

#[test]
fn diagnostics_point_at_the_bad_token_or_missing_position() {
    let registry = registry();
    // The caret marks the expected position, including newline and EOF errors.
    for (marked, found, expected) in [
        ("^=box", "=", "result name"),
        ("x ^box", "box", "'='"),
        ("x=box | ^", "", "operation name"),
        ("x=collect@^2", "2", "version 3"),
        ("x=box\n^x=box", "x", "unique result"),
        ("x=box\n^", "", "part name=result"),
        ("part ^\" \"=x", "\" \"", "nonblank part"),
        ("part wing=^missing", "missing", "defined result"),
        ("part a=x\npart ^a=y", "a", "unique part"),
        ("units ^\"\"", "\"\"", "nonblank unit"),
        ("units mm\n^units m", "units", "only one units"),
        ("units mm ^extra", "extra", "end of line"),
        ("input source=^123", "123", "hex input ID"),
        ("x=box size=[1,1,1] ^size=[2,2,2]", "size", "only once"),
        ("x=scale ^axis=2", "axis", "parameter of scale"),
        ("x=mesh vertices=[]^\n", "\n", "faces=Faces"),
        ("x=rotate^", "", "input 1 of kind mesh"),
        ("x=rotate ^angle=3", "angle", "before parameters"),
        ("x=box ^y", "y", "at most 0"),
        ("x=scale ^missing", "missing", "defined input"),
        ("x=box | ^box", "box", "first input"),
        ("a=scale b\nb=rotate ^a", "a", "cycle"),
        ("a=scale ^a", "a", "cycle"),
        ("x=box | translate\npart x=^_1", "_1", "defined result"),
        ("x=mesh vertices=[\n [1,2,^bad]]", "bad", "finite"),
        ("x=mesh vertices=^1", "1", "'['"),
        ("x=box size=[1,2^]", "]", "','"),
        ("x=box size=[1,2,3^,4]", ",", "']'"),
        ("x=box size=[1,^1e309,0]", "1e309", "finite"),
        ("x=box size=[1,^NaN,0]", "NaN", "finite"),
        ("x=mesh faces=[[0,1,^-1]]", "-1", "32-bit index"),
        ("x=mesh faces=[[^4294967296]]", "4294967296", "32-bit index"),
        ("x=mesh faces={^\"other\":\"x\"}", "\"other\"", "literal"),
        (
            "x=mesh faces={\"literal\":^\"x\"}",
            "\"x\"",
            "hex literal ID",
        ),
        ("x=collect t serial=^2.0", "2.0", "integer"),
        (
            "x=collect t serial=^9223372036854775808",
            "9223372036854775808",
            "integer",
        ),
        ("x=collect t locked=^yes", "yes", "true or false"),
        ("x=collect t label=^\"bad\\n\"", "\"bad\\n\"", "control"),
        ("x=collect t label=^\"bad\\q\"", "\"bad\\q\"", "JSON string"),
        ("x=collect t label=^\"bad", "\"bad", "JSON string"),
        ("x=collect t label=\"雪\" ^t", "t", "inputs must precede"),
        ("x=collect t label=^bad", "bad", "JSON string"),
    ] {
        let (before, after) = marked.split_once('^').unwrap();
        let line = before.split('\n').count();
        let column = before.rsplit('\n').next().unwrap().chars().count() + 1;
        let err = parse(&format!("{before}{after}"), &registry).unwrap_err();
        assert_eq!(
            (err.line, err.column, err.found.as_str()),
            (line, column, found),
            "{marked}: {err}"
        );
        assert!(err.expected.contains(expected), "{marked}: {err}");
    }
    let long = format!("x=collect t label=\"{}\"", "雪".repeat(86));
    let err = parse(&long, &registry).unwrap_err();
    assert_eq!((err.line, err.column), (1, 19));
    assert!(err.expected.contains("256"));
}

#[test]
fn suggestions_use_the_closest_registered_name_and_unicode_columns() {
    for (source, column, found, suggestion) in [
        ("# comment\r\n  名=box | rotat", 11, "rotat", "rotate"),
        ("# comment\n  名=box siez=[1,1,1]", 9, "siez", "size"),
        (
            "x=box\ny=collect x label=\"λ\" lockd=true",
            23,
            "lockd",
            "locked",
        ),
    ] {
        let err = parse(source, &registry()).unwrap_err();
        assert_eq!(
            (err.line, err.column, err.found.as_str()),
            (2, column, found)
        );
        assert_eq!(err.suggestion.as_deref(), Some(suggestion));
        assert!(
            err.to_string()
                .contains(&format!("Did you mean {suggestion}?"))
        );
    }
}
