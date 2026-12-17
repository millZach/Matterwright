use mw_core::Recipe;
use mw_inspect::{Check, Region};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value as Json, json};
use std::path::PathBuf;

// Keep an explicit null id distinct from an absent one.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Json>, D::Error> {
    Json::deserialize(d).map(Some)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub id: Option<Json>,
    #[serde(flatten)]
    pub action: Action,
}

impl From<Action> for Request {
    fn from(action: Action) -> Self {
        Self { id: None, action }
    }
}

// The dispatch enum and the agent's index must enumerate exactly the same requests.
macro_rules! requests {
    ($($name:ident { $($fields:tt)* } => $help:literal),+ $(,)?) => {
        #[derive(Debug, Serialize, Deserialize)]
        #[serde(tag = "request", rename_all = "lowercase", deny_unknown_fields)]
        pub enum Action {
            $($name { $($fields)* }),+
        }

        pub(crate) fn reference() -> String {
            let mut text = String::from("\nJSON requests (optional id echoed, ? marks optional fields)\n");
            $(text.push_str(&format!("{} {}\n", stringify!($name).to_lowercase(), $help));)+
            text
        }
    };
}

requests! {
    Reference {} => "Show script syntax, operations and requests.",
    Run {
        script: Option<String>, recipe: Option<Recipe>, parent: Option<String>,
        parts: Option<Vec<String>>, #[serde(default)] stats: bool,
    } => "script OR recipe, parent?, parts?, stats?  Evaluate and save a revision.",
    Show { revision: String } => "revision  Read the prepared script and provenance.",
    Describe { revision: String, parts: Option<Vec<String>>, pair_budget: Option<usize> }
        => "revision, parts?, pair_budget?  Measure parts. Only a budget enables intersection tests.",
    Check { revision: String, checks: Vec<Check>, before: Option<String> }
        => "revision, checks, before?  Test named requirements. Use before:<part> for earlier parts.",
    Sheet {
        revision: String, path: PathBuf, before: Option<String>, #[serde(default)] options: mw_preview::Options,
    } => "revision, path, before?, options?  Write a PNG review or comparison sheet.",
    Compare { revision: String, before: String, region: Option<Region>, samples: Option<usize> }
        => "revision, before, region?, samples?  Compare node IDs and changed surfaces.",
    Export { revision: String, path: PathBuf }
        => "revision, path  Write and reopen a GLB.",
    Import { path: PathBuf, format: Option<String>, units: Option<String> }
        => "path, format?, units?  Save meshes. GLB uses meters. OBJ, STL and PLY require units.",
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub id: Option<Json>,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Json>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Failure>,
}

impl Response {
    pub fn new(id: Option<Json>, outcome: Result<Json, Failure>) -> Self {
        match outcome {
            Ok(result) => Self {
                id,
                ok: true,
                result: Some(result),
                error: None,
            },
            Err(error) => Self {
                id,
                ok: false,
                result: None,
                error: Some(error),
            },
        }
    }

    pub fn invalid(input: &[u8], reason: impl std::fmt::Display) -> Self {
        let id = serde_json::from_slice::<Json>(input)
            .ok()
            .and_then(|mut v| v.get_mut("id").map(Json::take));
        Self::new(id, Err(format!("invalid request: {reason}").into()))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Failure {
    pub message: String,
    #[serde(flatten)]
    pub details: Json,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self {
            message,
            details: json!({}),
        }
    }
}

impl From<Box<mw_core::Error>> for Failure {
    fn from(e: Box<mw_core::Error>) -> Self {
        Self {
            message: e.to_string(),
            details: json!({"operation":e.operation, "name":e.name, "node":e.node, "parts":e.parts, "location":e.location}),
        }
    }
}

impl From<mw_lang::Error> for Failure {
    fn from(e: mw_lang::Error) -> Self {
        Self {
            message: e.to_string(),
            details: json!({"line":e.line,"column":e.column,"found":e.found,"expected":e.expected,"suggestion":e.suggestion}),
        }
    }
}
