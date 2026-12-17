use crate::{Error, Id, Registry, Result, Store, Value, field};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, value::RawValue};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek};
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub op: String,
    #[serde(default)]
    pub version: Option<u32>,
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default)]
    pub params: BTreeMap<String, Json>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub units: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { units: "m".into() }
    }
}

/// The editable JSON form. Node labels can be referenced in any order.
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub nodes: BTreeMap<String, Call>,
    pub outputs: BTreeMap<String, String>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub inputs: BTreeMap<String, Id>,
}

#[derive(Debug)]
pub struct Node {
    pub id: Id,
    pub op: String,
    pub version: u32,
    pub params: BTreeMap<String, Value>,
    pub inputs: Vec<String>,
    pub location: Option<String>,
    pub output: &'static str,
}

/// Validated, immutable nodes and named parts. Geometry is evaluated separately.
#[derive(Debug)]
pub struct Scene {
    pub(crate) session: Arc<()>,
    pub(crate) nodes: BTreeMap<String, Node>,
    pub(crate) outputs: BTreeMap<String, String>,
    pub(crate) settings: Settings,
    pub(crate) inputs: BTreeMap<String, Id>,
}

impl Scene {
    pub fn node(&self, name: &str) -> Option<&Node> {
        self.nodes.get(name)
    }

    pub fn outputs(&self) -> &BTreeMap<String, String> {
        &self.outputs
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn parts(&self) -> BTreeMap<String, Id> {
        self.outputs
            .iter()
            .map(|(part, name)| (part.clone(), self.nodes[name].id))
            .collect()
    }

    /// Re-emit the recipe with pinned versions, normalized parameters and literal references.
    pub fn recipe(&self) -> Recipe {
        let nodes = self
            .nodes
            .iter()
            .map(|(name, node)| {
                let call = Call {
                    op: node.op.clone(),
                    version: Some(node.version),
                    inputs: node.inputs.clone(),
                    params: node
                        .params
                        .iter()
                        .map(|(k, v)| (k.clone(), serde_json::json!(v)))
                        .collect(),
                    location: node.location.clone(),
                };
                (name.clone(), call)
            })
            .collect();
        Recipe {
            nodes,
            outputs: self.outputs.clone(),
            settings: self.settings.clone(),
            inputs: self.inputs.clone(),
        }
    }

    pub(crate) fn error(&self, name: &str, message: String) -> Box<Error> {
        let node = &self.nodes[name];
        Box::new(Error {
            name: name.into(),
            operation: node.op.clone(),
            node: Some(node.id),
            location: node.location.clone(),
            parts: parts(&self.outputs, name, |n| {
                self.nodes.get(n).map(|n| n.inputs.as_slice())
            }),
            message,
        })
    }
}

// Compute affected part names on failure only. Even an invalid graph may have cycles.
fn parts<'a>(
    outputs: &'a BTreeMap<String, String>,
    target: &str,
    inputs: impl Fn(&str) -> Option<&'a [String]>,
) -> Vec<String> {
    let mut names = Vec::new();
    for (part, label) in outputs {
        let mut pending = vec![label];
        let mut seen = BTreeSet::new();
        while let Some(name) = pending.pop() {
            if name == target {
                names.push(part.clone());
                break;
            }
            if seen.insert(name)
                && let Some(children) = inputs(name)
            {
                pending.extend(children);
            }
        }
    }
    names
}

impl Recipe {
    /// Decode a recipe file, recovering call context only if typed decoding failed.
    pub fn read_json(mut reader: impl Read + Seek) -> Result<Self> {
        let original = match serde_json::from_reader(&mut reader) {
            Ok(recipe) => return Ok(recipe),
            Err(e) if e.is_io() || e.is_eof() => return Err(Error::new(e)),
            Err(e) => e,
        };

        #[derive(Deserialize)]
        struct Raw {
            nodes: BTreeMap<String, Box<RawValue>>,
            outputs: BTreeMap<String, String>,
        }
        reader.rewind().map_err(Error::new)?;
        let Ok(raw) = serde_json::from_reader::<_, Raw>(reader) else {
            return Err(Error::new(original));
        };
        let mut recipe = Self {
            outputs: raw.outputs,
            ..Self::default()
        };
        let mut invalid = Vec::new();
        for (name, value) in raw.nodes {
            let call = serde_json::from_str(value.get()).unwrap_or_else(|e| {
                invalid.push((name.clone(), e));
                // Even a valid JSON number can be too large to decode into a Value.
                let fields = serde_json::from_str::<BTreeMap<String, &RawValue>>(value.get())
                    .unwrap_or_default();
                let field = |key: &str| fields.get(key).map_or("null", |v| v.get());
                Call {
                    op: serde_json::from_str(field("op")).unwrap_or_default(),
                    location: serde_json::from_str(field("location")).unwrap_or_default(),
                    inputs: serde_json::from_str(field("inputs")).unwrap_or_default(),
                    version: None,
                    params: BTreeMap::new(),
                }
            });
            recipe.nodes.insert(name, call);
        }
        match invalid.as_slice() {
            [] => Err(Error::new(original)),
            // Retain file coordinates when the failing call is unambiguous.
            [(name, _)] => Err(recipe.error(name, original)),
            [(name, error), ..] => Err(recipe.error(name, format!("within call: {error}"))),
        }
    }

    fn error(&self, name: &str, message: impl ToString) -> Box<Error> {
        let call = &self.nodes[name];
        Box::new(Error {
            name: name.into(),
            operation: call.op.clone(),
            node: None,
            location: call.location.clone(),
            parts: parts(&self.outputs, name, |n| {
                self.nodes.get(n).map(|n| n.inputs.as_slice())
            }),
            message: message.to_string(),
        })
    }

    // Iterative postorder keeps deep scripts off the host's call stack.
    fn order(&self) -> Result<Vec<String>> {
        let mut order = Vec::new();
        let mut visited = BTreeMap::new();
        for start in self.nodes.keys() {
            let mut stack = vec![(start, false)];
            while let Some((name, exit)) = stack.pop() {
                if exit {
                    visited.insert(name, true);
                    order.push(name.clone());
                    continue;
                }
                match visited.get(name) {
                    Some(true) => continue,
                    Some(false) => return Err(self.error(name, "cycle in recipe")),
                    None => {}
                }
                visited.insert(name, false);
                stack.push((name, true));
                for input in &self.nodes[name].inputs {
                    if !self.nodes.contains_key(input) {
                        return Err(self.error(name, format!("unknown input {input}")));
                    }
                    stack.push((input, false));
                }
            }
        }
        Ok(order)
    }

    pub(crate) fn prepare<T>(
        mut self,
        registry: &Registry<T>,
        store: &Store,
        session: Arc<()>,
    ) -> Result<Scene> {
        if self.outputs.is_empty() || self.settings.units.trim().is_empty() {
            return Err(Error::new("expected named outputs and units"));
        }
        for (part, name) in &self.outputs {
            if part.trim().is_empty() || !self.nodes.contains_key(name) {
                return Err(Error::new(format!(
                    "invalid output '{part}' referring to '{name}'"
                )));
            }
        }
        let mut nodes = BTreeMap::<String, Node>::new();
        for name in self.order()? {
            let op = registry
                .get(&self.nodes[&name].op)
                .map_err(|e| self.error(&name, e))?;
            let params = op
                .bind(self.nodes.get_mut(&name).unwrap(), store)
                .map_err(|e| self.error(&name, e))?;
            let call = &self.nodes[&name];
            let mut h = blake3::Hasher::new();
            field(&mut h, op.name.as_bytes());
            h.update(&op.version.to_le_bytes());
            h.update(&(params.len() as u64).to_le_bytes());
            for (key, value) in &params {
                field(&mut h, key.as_bytes());
                h.update(value.digest().0.as_bytes());
            }
            for (i, input) in call.inputs.iter().enumerate() {
                // Binding checked arity. Only the last kind can repeat.
                let kind = op.inputs[i.min(op.inputs.len() - 1)];
                let node = &nodes[input];
                if node.output != kind {
                    return Err(self.error(&name, format!("input {input} must be {kind}")));
                }
                h.update(node.id.0.as_bytes());
            }
            nodes.insert(
                name,
                Node {
                    id: Id(h.finalize()),
                    op: call.op.clone(),
                    version: op.version,
                    params,
                    inputs: call.inputs.clone(),
                    location: call.location.clone(),
                    output: op.output,
                },
            );
        }
        Ok(Scene {
            session,
            nodes,
            outputs: self.outputs,
            settings: self.settings,
            inputs: self.inputs,
        })
    }
}
