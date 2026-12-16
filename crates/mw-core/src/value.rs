use crate::{Id, Store};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::BTreeMap;

pub type Params = BTreeMap<String, Value>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Float,
    Vec3,
    Points,
    Faces,
}

/// Typed operation arguments. The evaluator resolves stored arrays before calling the operation.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum Value {
    Float(f64),
    Vec3([f64; 3]),
    Points(Vec<[f64; 3]>),
    Faces(Vec<Vec<u32>>),
    Blob { blob: Id },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    blob: Id,
}

impl Kind {
    fn parse(self, json: Json) -> Result<Value, String> {
        match self {
            Self::Float => serde_json::from_value(json).map(Value::Float),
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
            (Self::Faces, Value::Faces(_)) => true,
            _ => return Err(format!("expected {self:?}")),
        };
        finite
            .then_some(())
            .ok_or_else(|| "expected finite numbers".into())
    }

    pub(crate) fn bind(self, json: Json, store: &Store) -> Result<Value, String> {
        if matches!(self, Self::Points | Self::Faces) && json.is_object() {
            let Reference { blob } = serde_json::from_value(json).map_err(|e| e.to_string())?;
            // Check the reference here. Only a cache miss needs the array itself.
            store.literal(blob)?;
            return Ok(Value::Blob { blob });
        }
        let value = self.parse(json)?;
        self.validate(&value)?;
        Ok(value)
    }

    pub(crate) fn load(self, blob: Id, store: &Store) -> Result<Value, String> {
        let reader = std::io::BufReader::new(store.literal(blob)?);
        let value = match self {
            Self::Points => serde_json::from_reader(reader).map(Value::Points),
            Self::Faces => serde_json::from_reader(reader).map(Value::Faces),
            _ => return Err("expected an array parameter".into()),
        }
        .map_err(|e| e.to_string())?;
        self.validate(&value)?;
        if value.digest() != blob {
            return Err(format!("literal {blob} failed its integrity check"));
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
            let blob = self.digest();
            store.write_json("literals", blob, &self)?;
            return Ok(Self::Blob { blob });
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
            Self::Blob { blob } => return *blob,
        }
        Id(h.finalize())
    }
}
