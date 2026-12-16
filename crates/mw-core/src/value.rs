use crate::{Id, Store, field};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::BTreeMap;

/// Resolved evaluator arguments. Take each argument once, moving arrays without copying.
#[derive(Debug)]
pub struct Params(pub(crate) BTreeMap<String, Value>);

macro_rules! accessor {
    ($method:ident, $kind:ident, $ty:ty) => {
        pub fn $method(&mut self, name: &str) -> Result<$ty, String> {
            match self.0.remove(name) {
                Some(Value::$kind(value)) => Ok(value),
                Some(_) => Err(format!("{name}: expected {}", stringify!($kind))),
                None => Err(format!("missing {name}")),
            }
        }
    };
}

impl Params {
    accessor!(take_float, Float, f64);
    accessor!(take_integer, Integer, i64);
    accessor!(take_boolean, Boolean, bool);
    accessor!(take_text, Text, String);
    accessor!(take_vec3, Vec3, [f64; 3]);
    accessor!(take_points, Points, Vec<[f64; 3]>);
    accessor!(take_faces, Faces, Vec<Vec<u32>>);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Float,
    Integer,
    Boolean,
    Text,
    Vec3,
    Points,
    Faces,
}

/// Typed operation arguments. The evaluator resolves stored arrays before calling the operation.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum Value {
    Float(f64),
    Integer(i64),
    Boolean(bool),
    Text(String),
    Vec3([f64; 3]),
    Points(Vec<[f64; 3]>),
    Faces(Vec<Vec<u32>>),
    Literal { literal: Id },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    literal: Id,
}

impl Kind {
    fn parse(self, json: Json) -> Result<Value, String> {
        match self {
            Self::Float => serde_json::from_value(json).map(Value::Float),
            Self::Integer => serde_json::from_value(json).map(Value::Integer),
            Self::Boolean => serde_json::from_value(json).map(Value::Boolean),
            Self::Text => serde_json::from_value(json).map(Value::Text),
            Self::Vec3 => serde_json::from_value(json).map(Value::Vec3),
            Self::Points => serde_json::from_value(json).map(Value::Points),
            Self::Faces => serde_json::from_value(json).map(Value::Faces),
        }
        .map_err(|e| format!("expected {self:?}, {e}"))
    }

    pub(crate) fn validate(self, value: &Value) -> Result<(), String> {
        let finite = match (self, value) {
            (Self::Float, Value::Float(x)) => x.is_finite(),
            (Self::Vec3, Value::Vec3(v)) => v.iter().all(|x| x.is_finite()),
            (Self::Points, Value::Points(v)) => v.iter().flatten().all(|x| x.is_finite()),
            (Self::Integer, Value::Integer(_))
            | (Self::Boolean, Value::Boolean(_))
            | (Self::Faces, Value::Faces(_)) => return Ok(()),
            (Self::Text, Value::Text(text)) => {
                if text.len() > 256 {
                    return Err("text exceeds 256 UTF-8 bytes".into());
                }
                if text.chars().any(char::is_control) {
                    return Err("text contains a control character".into());
                }
                return Ok(());
            }
            _ => return Err(format!("expected {self:?}")),
        };
        finite
            .then_some(())
            .ok_or_else(|| "expected finite numbers".into())
    }

    pub(crate) fn bind(self, json: Json, store: &Store) -> Result<Value, String> {
        if matches!(self, Self::Points | Self::Faces) && json.is_object() {
            let Reference { literal } = serde_json::from_value(json).map_err(|e| e.to_string())?;
            // Check the reference here. Only a cache miss needs the array itself.
            store.literal(literal)?;
            return Ok(Value::Literal { literal });
        }
        let value = self.parse(json)?;
        self.validate(&value)?;
        Ok(value)
    }

    pub(crate) fn load(self, literal: Id, store: &Store) -> Result<Value, String> {
        let reader = std::io::BufReader::new(store.literal(literal)?);
        let value = match self {
            Self::Points => serde_json::from_reader(reader).map(Value::Points),
            Self::Faces => serde_json::from_reader(reader).map(Value::Faces),
            _ => return Err("expected an array parameter".into()),
        }
        .map_err(|e| e.to_string())?;
        self.validate(&value)?;
        if value.digest() != literal {
            return Err(format!("literal {literal} failed its integrity check"));
        }
        Ok(value)
    }
}

impl Value {
    pub(crate) fn store_large_literal(self, store: &Store) -> Result<Self, String> {
        let bytes = match &self {
            Self::Points(v) => v.len() * 24,
            Self::Faces(v) => v.iter().map(|f| (f.len() + 1) * 4).sum(),
            _ => 0,
        };
        if bytes >= 4096 {
            let literal = self.digest();
            store.write_json("literals", literal, &self)?;
            return Ok(Self::Literal { literal });
        }
        Ok(self)
    }

    // Domain tags and face lengths distinguish types and polygon boundaries.
    pub(crate) fn digest(&self) -> Id {
        let mut h = blake3::Hasher::new();
        let floats = |h: &mut blake3::Hasher, v: &[f64]| {
            for x in v {
                h.update(&x.to_bits().to_le_bytes());
            }
        };
        match self {
            Self::Float(x) => floats(h.update(b"f"), &[*x]),
            Self::Integer(n) => {
                h.update(b"n").update(&n.to_le_bytes());
            }
            Self::Boolean(b) => {
                h.update(&[b'b', u8::from(*b)]);
            }
            Self::Text(s) => field(h.update(b"t"), s.as_bytes()),
            Self::Vec3(v) => floats(h.update(b"v"), v),
            Self::Points(v) => {
                h.update(b"p");
                for p in v {
                    floats(&mut h, p);
                }
            }
            Self::Faces(v) => {
                h.update(b"i");
                for f in v {
                    h.update(&(f.len() as u64).to_le_bytes());
                    for i in f {
                        h.update(&i.to_le_bytes());
                    }
                }
            }
            Self::Literal { literal } => return *literal,
        }
        Id(h.finalize())
    }
}

#[test]
fn value_kinds_separate_otherwise_identical_payloads() {
    // Each payload below consists of eight zero bytes before tagging.
    let values = [
        Value::Integer(0),
        Value::Float(0.0),
        Value::Text(String::new()),
        Value::Faces(vec![vec![]]),
    ];
    let digests: std::collections::HashSet<_> = values.iter().map(Value::digest).collect();
    assert_eq!(digests.len(), values.len());
}
