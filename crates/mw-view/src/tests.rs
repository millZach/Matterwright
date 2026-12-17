use super::*;
use serde_json::json;

struct Project(PathBuf);
impl Project {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("mw-view-{name}-{}", std::process::id()));
        fs::create_dir_all(root.join("review")).unwrap();
        Self(root)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn model() -> Description {
    Description {
        revision: Id::try_from("a1".repeat(32)).unwrap(),
        units: "mm".into(),
        parts: vec![Part {
            name: "wing".into(),
            size: [2., 2., 0.],
            bounds: Bounds {
                min: [0.; 3],
                max: [2., 2., 0.],
            },
        }],
    }
}

fn note() -> Note {
    Note {
        part: "wing".into(),
        note: "Keep this edge.".into(),
        point: [1., 1., 0.],
        normal: [0., 0., 1.],
        camera: Camera {
            eye: [0., -1., 0.],
            target: [0.; 3],
            up: [0., 0., 1.],
            vertical_fov_degrees: 35.,
            size: [640, 480],
        },
    }
}

#[test]
fn invalid_notes_do_not_change_evidence() {
    let root = Project::new("invalid");
    let model = model();
    let mut n = note();
    for (field, value, reason) in [
        ("part", json!("missing"), "unknown part"),
        ("note", json!("  "), "contain text"),
        ("note", json!("a".repeat(4001)), "4000"),
        ("point", json!([0, 0, 1e80]), "range"),
        ("normal", json!([0, 0, 0]), "unit vector"),
        ("normal", json!([0, 0, 2]), "unit vector"),
        ("size", json!([0, 1]), "image size"),
        ("eye", json!([0, 0, 0]), "distinct"),
        ("up", json!([0, 1, 0]), "camera up"),
        ("vertical_fov_degrees", json!(180), "field of view"),
        ("vertical_fov_degrees", json!(0), "field of view"),
    ] {
        let mut body = json!(n);
        if body.get(field).is_some() {
            body[field] = value;
        } else {
            body["camera"][field] = value;
        }
        let invalid: Note = serde_json::from_value(body).unwrap();
        let msg = invalid.check(&model).unwrap_err().to_string();
        assert!(msg.contains(reason), "{msg}");
    }
    n.note = "🙂".repeat(4000);
    n.check(&model).unwrap();
    n.point[0] = f64::INFINITY;
    assert!(n.check(&model).unwrap_err().to_string().contains("finite"));
    let mut list = Records::default();
    for (pic, reason) in [(vec![1; PICTURE_LIMIT + 1], "2 MiB"), (vec![1], "PNG")] {
        assert!(
            list.add(&root.0, &model, note(), &pic)
                .unwrap_err()
                .to_string()
                .contains(reason)
        );
    }
    assert_eq!(Records::read(&root.0).unwrap(), Records::default());
}

#[test]
fn short_idle_timeout_removes_endpoint_and_releases_lock() {
    let root = Project::new("idle");
    let idle = Duration::from_millis(80);
    let start = Instant::now();
    server::run(&root.0, ([127, 0, 0, 1], 0).into(), idle).unwrap();
    assert!(start.elapsed() >= idle);
    assert!(!root.0.join("review/server.json").exists());
    assert!(!stop(&root.0).unwrap());
}

#[test]
fn empty_description_has_a_page_diagnostic() {
    let root = Project::new("empty");
    let mut empty = model();
    empty.parts.clear();
    describe(&root.0, &empty).unwrap();
    assert!(
        description(&root.0, empty.revision)
            .unwrap()
            .parts
            .is_empty()
    );
    assert!(include_str!("viewer.html").contains(EMPTY));
}
