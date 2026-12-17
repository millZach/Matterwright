use mw_engine::{Engine, Options};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const MW: &str = env!("CARGO_BIN_EXE_mw");

struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = mw_view::stop(&self.0);
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn http(link: &str, route: &str, body: Option<&[u8]>, status: u16) -> Vec<u8> {
    let (host, key) = link
        .strip_prefix("http://")
        .unwrap()
        .split_once('/')
        .unwrap();
    let mut socket = TcpStream::connect(host).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let method = if body.is_some() { "POST" } else { "GET" };
    let bytes = body.unwrap_or_default();
    let len = if status == 413 {
        3_000_000
    } else {
        bytes.len()
    };
    write!(
        socket,
        "{method} /{key}{route} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {len}\r\n\r\n"
    )
    .unwrap();
    socket.write_all(bytes).unwrap();
    let mut response = vec![];
    socket.read_to_end(&mut response).unwrap();
    let index = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let headers = std::str::from_utf8(&response[..index]).unwrap();
    assert!(
        headers.starts_with(&format!("HTTP/1.1 {status} ")),
        "{headers}"
    );
    response.split_off(index + 4)
}

fn post_pin(url: &str, z: f64) {
    let data = json!({"part":"body","note":"Check top","point":[0,0,z],"normal":[0,0,1],
        "camera":{"eye":[0,-3,3],"target":[0,0,0],"up":[0,0,1],"vertical_fov_degrees":30,"size":[640,480]}});
    let mut body = format!("{data}\n").into_bytes();
    let mut encoder = png::Encoder::new(&mut body, 1, 1);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[1, 2, 3]).unwrap();
    writer.finish().unwrap();
    http(url, "pin", Some(&body), 200);
}

#[test]
fn review_is_scoped_durable_and_checked_from_meshes() {
    let root = Project(std::env::temp_dir().join(format!("mw review {}", std::process::id())));
    let mut engine = Engine::open(
        &root.0,
        Options {
            helper: Some(MW.into()),
        },
    )
    .unwrap();
    let mut send = |data: Value| {
        let result = engine.handle(serde_json::from_value(data).unwrap());
        assert!(result.ok, "{result:?}");
        serde_json::from_str::<Value>(result.result.unwrap().get()).unwrap()
    };
    let base = send(json!({"request":"run","script":"a=box\npart body=a"}));
    let id = &base["revision"];
    let first = send(json!({"request":"review","revision":id}));
    let link = first["url"].as_str().unwrap();
    assert!(link.starts_with("http://127.0.0.1:"));
    let page = String::from_utf8(http(link, "", None, 200)).unwrap();
    assert!(page.contains("What needs to change?"));
    assert!(http(link, "model", None, 200).starts_with(b"glTF"));
    let scene: Value = serde_json::from_slice(&http(link, "scene", None, 200)).unwrap();
    assert_eq!(scene["after"]["revision"], *id);
    assert_eq!(scene["after"]["parts"][0]["size"], json!([1., 1., 1.]));
    http(
        &format!("{}bad/", link.trim_end_matches('/')),
        "model",
        None,
        403,
    );
    http(link, "../server.json", None, 404);
    http(link, "pin", Some(b""), 413);
    http(link, "pin", Some(b"{}\n"), 400);
    http(link, "answer", Some(br#"{"pin":1,"answer":"fixed"}"#), 400);

    // Exercise the persistent JSON-lines path and a wait with no pins yet.
    let mut child = Command::new(MW)
        .arg("serve")
        .arg("--project")
        .arg(&root.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut exchange = |data: Value| {
        writeln!(stdin, "{data}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let result: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(result["ok"], true, "{result}");
        result["result"].clone()
    };
    let same = exchange(json!({"request":"review","revision":id}));
    assert_eq!(same["pid"], first["pid"]);
    let start = Instant::now();
    let pins = thread::scope(|s| {
        s.spawn(|| {
            thread::sleep(Duration::from_millis(500));
            post_pin(link, 0.5);
        });
        exchange(json!({"request":"pins","revision":id,"wait_seconds":6}))
    });
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(pins["pins"][0]["distance"], 0.);
    drop(stdin);
    assert!(child.wait().unwrap().success());
    post_pin(link, 1.5);
    let checked = send(json!({"request":"pins","revision":id}));
    let second = &checked["pins"][1];
    assert_eq!(second["number"], 2);
    assert_eq!(second["distance"], 1.);
    assert_eq!(second["nearest"], json!([0., 0., 0.5]));
    assert_eq!(
        http(link, "picture?pin=2", None, 200),
        fs::read(root.0.join(second["picture"].as_str().unwrap())).unwrap()
    );
    let plain = send(json!({"request":"run","script":"a=box\npart body=a","stats":true}));
    assert_eq!(plain["revision"], *id);
    assert_eq!(plain["stats"]["operations"][0]["source"], "measurements");
    let mut edits = Vec::new();
    for (script, missing) in [
        ("a=box | translate offset=[0,0,-1]\npart body=a", false),
        ("a=grid\npart fin=a", true),
    ] {
        let edit = send(json!({"request":"run","script":script,"parent":id}));
        let new = &edit["revision"];
        edits.push(new.clone());
        let both = send(json!({"request":"review","revision":new,"before":id}));
        let url = both["url"].as_str().unwrap();
        assert!(http(url, "before", None, 200).starts_with(b"glTF"));
        http(url, "answer", Some(br#"{"pin":1,"answer":"maybe"}"#), 400);
        http(url, "answer", Some(br#"{"pin":999,"answer":"fixed"}"#), 400);
        http(url, "answer", Some(br#"{"pin":1,"answer":"fixed"}"#), 200);
        http(
            url,
            "answer",
            Some(br#"{"pin":1,"answer":"still wrong"}"#),
            200,
        );
        let reply = send(json!({"request":"pins","revision":new}));
        assert_eq!(reply["pins"], json!([]));
        assert_eq!(
            reply["answers"],
            json!([{"revision":new,"before":id,"pin":1,"answer":"still wrong",
            "missing":missing,"distance":if missing {Value::Null}else{json!(1.)}}])
        );
        let isolated = send(json!({"request":"review","revision":new}));
        let other = isolated["url"].as_str().unwrap();
        http(other, "picture?pin=1", None, 400);
        http(other, "remove", Some(br#"{"pin":1}"#), 400);
    }
    assert_eq!(
        send(json!({"request":"review","stop":true}))["stopped"],
        true
    );
    let reopened = send(json!({"request":"review","revision":id}));
    let url = reopened["url"].as_str().unwrap();
    let list: Value = serde_json::from_slice(&http(url, "pins", None, 200)).unwrap();
    assert_eq!(list["pins"].as_array().unwrap().len(), 2);
    http(url, "remove", Some(br#"{"pin":2}"#), 200);
    assert!(!root.0.join(second["picture"].as_str().unwrap()).exists());
    let start = Instant::now();
    let after = send(json!({"request":"pins","revision":id,"wait_seconds":0.08}));
    assert!(start.elapsed() >= Duration::from_millis(80));
    assert_eq!(after["pins"], pins["pins"]);
    // Removing an answered pin removes its answers on every later revision.
    http(url, "remove", Some(br#"{"pin":1}"#), 200);
    assert_eq!(
        send(json!({"request":"pins","revision":id}))["pins"],
        json!([])
    );
    for new in edits {
        let reply = send(json!({"request":"pins","revision":new}));
        assert_eq!(reply["answers"], json!([]));
    }
    assert!(mw_view::stop(&root.0).unwrap());
    assert!(!mw_view::stop(&root.0).unwrap());
}

#[test]
fn a_scene_with_an_unfamiliar_unit_label_can_be_reviewed() {
    let root =
        Project(std::env::temp_dir().join(format!("mw review units {}", std::process::id())));
    let mut engine = Engine::open(
        &root.0,
        Options {
            helper: Some(MW.into()),
        },
    )
    .unwrap();
    let mut send = |data: Value| {
        let result = engine.handle(serde_json::from_value(data).unwrap());
        assert!(result.ok, "{result:?}");
        serde_json::from_str::<Value>(result.result.unwrap().get()).unwrap()
    };
    let script = "units furlong\na=box size=[2,3,4]\npart body=a";
    let base = send(json!({"request":"run","script":script}));
    let id = &base["revision"];
    let review = send(json!({"request":"review","revision":id}));
    assert_eq!(review["units"], "furlong");
    let link = review["url"].as_str().unwrap();
    let scene: Value = serde_json::from_slice(&http(link, "scene", None, 200)).unwrap();
    assert_eq!(scene["after"]["parts"][0]["size"], json!([2., 3., 4.]));
    // The file carries scene units one to one, and says so for the page to undo.
    let model = http(link, "model", None, 200);
    let length = u32::from_le_bytes(model[12..16].try_into().unwrap()) as usize;
    let document: Value = serde_json::from_slice(&model[20..20 + length]).unwrap();
    assert_eq!(document["asset"]["extras"]["meters_per_unit"], 1.);
    post_pin(link, 2.);
    let pins = send(json!({"request":"pins","revision":id}));
    assert_eq!(pins["units"], "furlong");
    assert_eq!(pins["pins"][0]["distance"], 0.);
    assert_eq!(pins["pins"][0]["nearest"], json!([0., 0., 2.]));
}
