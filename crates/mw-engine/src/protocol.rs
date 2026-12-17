use mw_core::Recipe;
use mw_inspect::{Check, Region};
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, fmt, path::PathBuf};

/// One JSON value, preserving number spelling and arbitrary object keys.
// serde_json's RawValue rejects objects whose first key is its own marker, even
// nested inside a result. Use its raw token protocol but validate as ordinary
// JSON instead. Keep construction private so only validated JSON can be emitted.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename = "$serde_json::private::RawValue")]
pub struct RawJson {
    #[serde(rename = "$serde_json::private::RawValue")]
    json: String,
}

impl RawJson {
    pub fn get(&self) -> &str {
        &self.json
    }
}

impl<'de> Deserialize<'de> for RawJson {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        const TOKEN: &str = "$serde_json::private::RawValue";
        struct Raw;
        impl<'de> de::Visitor<'de> for Raw {
            type Value = RawJson;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a raw JSON value")
            }

            fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                if map.next_key::<&str>()? != Some(TOKEN) {
                    return Err(de::Error::custom("missing raw JSON token"));
                }
                let mut json: String = map.next_value()?;
                serde_json::from_str::<de::IgnoredAny>(&json).map_err(de::Error::custom)?;
                // A pretty-printed one-shot request still gets a single-line reply.
                if json.contains(['\n', '\r']) {
                    json.retain(|c| c != '\n' && c != '\r');
                }
                Ok(RawJson { json })
            }
        }
        d.deserialize_newtype_struct(TOKEN, Raw)
    }
}

// Distinguish explicit null from an absent field, including in the reply envelope.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<RawJson>, D::Error> {
    RawJson::deserialize(d).map(Some)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub id: Option<RawJson>,
    #[serde(flatten)]
    pub action: Action,
}

impl From<Action> for Request {
    fn from(action: Action) -> Self {
        Self { id: None, action }
    }
}

// Required fields go in braces. Fields in brackets can be omitted on the wire.
macro_rules! requests {
    ($($name:ident { $($field:ident: $ty:ty),* } $([ $($opt:ident: $opt_ty:ty),* $(,)? ])?
        => $help:literal),+ $(,)?) => {
        #[derive(Debug, Serialize, Deserialize)]
        #[serde(tag = "request", rename_all = "lowercase", deny_unknown_fields)]
        pub enum Action {
            $($name { $($field: $ty,)* $($(#[serde(default)] $opt: $opt_ty,)*)? }),+
        }

        pub(crate) fn request_index() -> String {
            let mut text = String::new();
            $(
                let fields: &[&str] = &[$(stringify!($field),)* $($(concat!(stringify!($opt), "?"),)*)?];
                text.push_str(&format!("{} {}  {}\n", stringify!($name).to_lowercase(), fields.join(", "), $help));
            )+
            text
        }
    };
}

requests! {
    Reference {} => "Read script syntax, operations and requests in result.text.",
    Run {} [
        script: Option<String>, recipe: Option<Recipe>, parent: Option<String>,
        parts: Option<Vec<String>>, stats: bool,
    ] => "Use either script or recipe. Save a revision and return measurements.",
    Show { revision: String } => "Read the prepared script and provenance.",
    Describe { revision: String } [parts: Option<Vec<String>>, pair_budget: Option<usize>]
        => "Measure parts. Only a budget enables intersection tests.",
    Check { revision: String, checks: Vec<Check> } [before: Option<String>]
        => "Test named requirements. Use before:<part> for earlier parts.",
    Sheet { revision: String, path: PathBuf } [before: Option<String>, options: mw_preview::Options]
        => "Write a PNG review or comparison sheet.",
    Review {} [revision: Option<String>, before: Option<String>, address: Option<std::net::SocketAddr>, stop: bool]
        => "Open revision for review (url). Local by default. stop ends the server.",
    Pins { revision: String } [wait_seconds: Option<f64>]
        => "Read checked pins and answers, waiting for a change if asked.",
    Compare { revision: String, before: String } [region: Option<Region>, samples: Option<usize>]
        => "Compare node IDs and changed surfaces.",
    Export { revision: String, path: PathBuf } [meters_per_unit: Option<f64>, smooth_angle_degrees: Option<f64>]
        => "Write and reopen a GLB.",
    Import { path: PathBuf } [format: Option<String>, units: Option<String>]
        => "Save meshes. GLB uses meters. OBJ, STL and PLY require units.",
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub id: Option<RawJson>,
    pub ok: bool,
    /// Keep user-defined map keys opaque when forwarding a helper's reply.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub result: Option<RawJson>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub error: Option<RawJson>,
}

impl Response {
    pub fn new(id: Option<RawJson>, outcome: Result<Json, Failure>) -> Self {
        match outcome {
            Ok(result) => Self {
                id,
                ok: true,
                result: Some(RawJson {
                    json: result.to_string(),
                }),
                error: None,
            },
            Err(error) => Self {
                id,
                ok: false,
                result: None,
                error: Some(RawJson {
                    json: serde_json::to_string(&error).unwrap_or_else(|e| {
                        json!({"message": format!("cannot encode failure: {e}")}).to_string()
                    }),
                }),
            },
        }
    }

    pub fn invalid(input: &[u8], reason: impl std::fmt::Display) -> Self {
        let id = serde_json::from_slice::<BTreeMap<String, RawJson>>(input)
            .ok()
            .and_then(|mut fields| fields.remove("id"));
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
