use super::*;
use serde_json::json;

struct Project(PathBuf);
impl Project {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("mw-view-{name}-{}", std::process::id()));
        fs::create_dir_all(root.join(FOLDER)).unwrap();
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
            single_shell: false,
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
fn remove_ignores_only_a_missing_picture() {
    let root = Project::new("remove");
    let model = model();
    let pair = Pair {
        before: Some(model.revision),
        revision: Id::try_from("b2".repeat(32)).unwrap(),
    };
    let mut list = Records::default();
    let png = b"\x89PNG\r\n\x1a\nIEND\xaeB\x60\x82";
    list.add(&root.0, &model, note(), png).unwrap();
    list.add(&root.0, &model, note(), png).unwrap();
    list.answer(&root.0, pair, 1, Verdict::Fixed).unwrap();

    fs::remove_file(root.0.join(picture(1))).unwrap();
    list.remove(&root.0, pair, 1).unwrap();
    let mut saved = Records::read(&root.0).unwrap();
    assert!(saved.answers.is_empty());
    assert_eq!(saved.pins.len(), 1);
    assert_eq!(saved.pins[0].number, 2);
    assert!(saved.remove(&root.0, pair, 1).is_err());

    // A directory in place of the second picture must still report an error.
    let path = root.0.join(picture(2));
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let err = saved.remove(&root.0, pair, 2).unwrap_err();
    assert_ne!(err.kind(), io::ErrorKind::NotFound);
    let mut retry = Records::read(&root.0).unwrap();
    assert_eq!(retry.pins.len(), 1);
    assert_eq!(retry.pins[0].number, 2);
    assert_eq!(saved, retry);
    fs::remove_dir(&path).unwrap();
    retry.remove(&root.0, pair, 2).unwrap();
    assert!(Records::read(&root.0).unwrap().pins.is_empty());
}

#[test]
fn short_idle_timeout_removes_endpoint_and_releases_lock() {
    let root = Project::new("idle");
    let idle = Duration::from_millis(80);
    let start = Instant::now();
    server::run(&root.0, LOCAL, idle, Duration::from_secs(1)).unwrap();
    assert!(start.elapsed() >= idle);
    assert!(!root.0.join(ENDPOINT).exists());
    assert!(!stop(&root.0).unwrap());
}

const LOCAL: std::net::SocketAddr =
    std::net::SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 0);

/// Run a server on its own thread and return its address.
fn serving(root: &Project, request_time: Duration) -> std::net::SocketAddr {
    let folder = root.0.clone();
    thread::spawn(move || server::run(&folder, LOCAL, Duration::from_secs(60), request_time));
    let endpoint = root.0.join(ENDPOINT);
    let start = Instant::now();
    loop {
        if let Ok(data) = fs::read(&endpoint) {
            let state: serde_json::Value = serde_json::from_slice(&data).unwrap();
            return state["address"].as_str().unwrap().parse().unwrap();
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "server did not start"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn status(mut socket: &std::net::TcpStream) -> String {
    use io::Read;
    let mut reply = String::new();
    socket.read_to_string(&mut reply).unwrap();
    reply.lines().next().unwrap_or_default().to_owned()
}

#[test]
fn connections_beyond_the_workers_wait_and_are_answered() {
    use io::Write;
    let root = Project::new("queue");
    let address = serving(&root, Duration::from_secs(5));
    // Nine silent clients hold every worker and leave one connection queued.
    let clients: Vec<_> = (0..9)
        .map(|_| std::net::TcpStream::connect(address).unwrap())
        .collect();
    thread::sleep(Duration::from_millis(300));
    for mut client in &clients {
        client.write_all(b"GET /none/ HTTP/1.1\r\n\r\n").unwrap();
    }
    for client in &clients {
        assert_eq!(status(client), "HTTP/1.1 403 Forbidden");
    }
    assert!(stop(&root.0).unwrap());
}

#[test]
fn a_client_that_sends_too_slowly_is_refused() {
    use io::Write;
    let root = Project::new("slow");
    let address = serving(&root, Duration::from_millis(300));
    let mut client = std::net::TcpStream::connect(address).unwrap();
    client.write_all(b"GET /none/ HTTP/1.1\r\n").unwrap();
    let start = Instant::now();
    assert_eq!(status(&client), "HTTP/1.1 408 Request Timeout");
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(stop(&root.0).unwrap());
}

#[test]
fn a_server_without_its_endpoint_still_drains_and_stops() {
    let root = Project::new("drain");
    let address = serving(&root, Duration::from_millis(600));
    // As after a stop that gave up waiting: the endpoint is gone and a silent
    // client still holds a worker.
    let silent = std::net::TcpStream::connect(address).unwrap();
    thread::sleep(Duration::from_millis(200));
    fs::remove_file(root.0.join(ENDPOINT)).unwrap();
    let start = Instant::now();
    assert!(stop(&root.0).unwrap());
    assert!(start.elapsed() >= Duration::from_millis(100));
    assert_eq!(status(&silent), "HTTP/1.1 408 Request Timeout");
    assert!(!stop(&root.0).unwrap());
}

#[test]
fn a_path_that_ends_in_a_backslash_stays_one_argument() {
    assert_eq!(server::quoted(r"C:\a b"), r#""C:\a b""#);
    assert_eq!(server::quoted(r"Z:\"), r#""Z:\\""#);
    assert_eq!(server::quoted(r"\\?\Z:\"), r#""\\?\Z:\\""#);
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
