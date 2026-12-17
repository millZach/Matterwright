use mw_core::{Kind, Operation, Parameter, Registry, Session, Value};
use mw_geom::Mesh;

// Keep this test in its own process because the peak covers the process lifetime.
#[test]
fn reference_does_not_build_a_json_tree_for_array_defaults() {
    const POINTS: usize = 131_072;
    let mut registry = Registry::<Mesh>::default();
    registry
        .register(Operation {
            name: "cloud",
            version: 1,
            description: "",
            inputs: &[],
            repeat_last: false,
            output: "mesh",
            params: vec![Parameter {
                name: "vertices",
                kind: Kind::Points,
                unit: "",
                default: Some(Value::Points(vec![[1., 2., 3.]; POINTS])),
            }],
            evaluate: |_, _| unreachable!(),
        })
        .unwrap();
    let path = format!("target/lang-reference-{}", std::process::id());
    let mut host = Session::open(&path, registry, 0).unwrap();
    let before = host.stats().peak_memory_bytes;
    let page = mw_lang::reference(host.registry());
    let after = host.stats().peak_memory_bytes;
    std::fs::remove_dir_all(path).unwrap();

    assert_eq!(page.matches("[1.0,2.0,3.0]").count(), POINTS);
    if let (Some(before), Some(after)) = (before, after) {
        // A second tree would need at least one JSON value per coordinate.
        let coordinates = POINTS * size_of::<[serde_json::Value; 3]>();
        let growth = after - before;
        eprintln!("Peak memory grew by {growth} bytes for {POINTS} points.");
        assert!(growth < coordinates as u64);
    }
}
