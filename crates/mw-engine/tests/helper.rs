use mw_engine::{Engine, Options};
use std::{env, fs, io};

const ERROR: &str = r#"{"id":7,"ok":false,"error":{"message":"x","$serde_json::private::RawValue":"123","nested":{"$serde_json::private::RawValue":"1"}}}"#;
const SUCCESS: &str = r#"{"id":7,"ok":true,"result":{}}"#;

fn main() {
    if env::args_os().nth(2).is_some_and(|arg| arg == "--project") {
        let request: serde_json::Value = serde_json::from_reader(io::stdin()).unwrap();
        eprintln!("helper diagnostic");
        println!("{}", request["script"].as_str().unwrap());
        return;
    }

    let project = env::temp_dir().join(format!("mw-helper-reply-{}", std::process::id()));
    fs::create_dir(&project).unwrap();
    let mut engine = Engine::open(
        &project,
        Options {
            helper: Some(env::current_exe().unwrap()),
        },
    )
    .unwrap();
    let mut send = |reply: &str| {
        let request = serde_json::json!({"request":"run","id":7,"script":reply});
        let response = engine.handle(serde_json::from_value(request).unwrap());
        serde_json::to_string(&response).unwrap()
    };
    assert_eq!(send(ERROR), ERROR);
    for reply in [
        r#"[7,true,{}]"#,
        r#"{"id":7,"ok":false,"error":{"message":42}}"#,
        r#"{"id":7,"ok":false,"error":{}}"#,
        r#"{"id":7,"ok":false,"error":{"message":"x"},"result":null}"#,
        r#"{"id":8,"ok":false,"error":{"message":"x"}}"#,
    ] {
        let failure: serde_json::Value = serde_json::from_str(&send(reply)).unwrap();
        assert_eq!(failure["id"], 7);
        assert_eq!(failure["ok"], false);
        let message = failure["error"]["message"].as_str().unwrap();
        assert!(
            message.contains("exit") && message.ends_with("helper diagnostic"),
            "{message}"
        );
        assert_eq!(send(SUCCESS), SUCCESS);
    }
    fs::remove_dir_all(project).unwrap();
}
