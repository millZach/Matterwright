use crate::{Call, Kind, Params, Store, Value};
use serde::Serialize;
use std::{collections::BTreeMap, fmt::Write, sync::Arc};

#[derive(Serialize)]
pub struct Parameter {
    pub name: &'static str,
    pub kind: Kind,
    pub unit: &'static str,
    /// None means required.
    pub default: Option<Value>,
}

/// Own the resolved arguments so a large literal can move into the result.
pub type Evaluate<T> = fn(Params, &[Arc<T>]) -> Result<T, String>;

/// A versioned declaration and the function that implements it.
#[derive(Serialize)]
#[serde(bound = "")]
pub struct Operation<T> {
    pub name: &'static str,
    pub description: &'static str,
    pub version: u32,
    pub params: Vec<Parameter>,
    pub inputs: &'static [&'static str],
    /// Require all declared inputs and allow more of the last kind.
    pub repeat_last: bool,
    pub output: &'static str,
    #[serde(skip)]
    pub evaluate: Evaluate<T>,
}

impl<T> Operation<T> {
    /// Generate a recipe call with this version and the declared defaults.
    pub fn call(&self) -> Call {
        Call {
            op: self.name.into(),
            version: Some(self.version),
            params: self
                .params
                .iter()
                .filter_map(|p| {
                    p.default
                        .as_ref()
                        .map(|d| (p.name.into(), serde_json::json!(d)))
                })
                .collect(),
            inputs: Vec::new(),
            location: None,
        }
    }

    pub(crate) fn bind(
        &self,
        call: &mut Call,
        store: &Store,
    ) -> Result<BTreeMap<String, Value>, String> {
        if call.version.is_some_and(|v| v != self.version) {
            return Err(format!("expected version {}", self.version));
        }
        let required = self.inputs.len();
        let actual = call.inputs.len();
        if actual < required || (actual > required && !self.repeat_last) {
            let qualifier = if self.repeat_last { "at least " } else { "" };
            let unit = if required == 1 { "input" } else { "inputs" };
            return Err(format!("expected {qualifier}{required} {unit}"));
        }
        let mut bound = BTreeMap::new();
        for p in &self.params {
            let value = match call.params.remove(p.name) {
                Some(json) => p
                    .kind
                    .bind(json, store)
                    .map_err(|e| format!("{}: {e}", p.name))?,
                None => p
                    .default
                    .clone()
                    .ok_or_else(|| format!("missing {}", p.name))?,
            };
            let value = value
                .store_large_literal(store)
                .map_err(|e| format!("{}: {e}", p.name))?;
            bound.insert(p.name.into(), value);
        }
        if let Some(key) = call.params.keys().next() {
            return Err(format!("unknown parameter {key}"));
        }
        Ok(bound)
    }
}

#[derive(Serialize)]
#[serde(transparent, bound = "")]
pub struct Registry<T>(BTreeMap<&'static str, Operation<T>>);

impl<T> Default for Registry<T> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<T> Registry<T> {
    pub fn register(&mut self, op: Operation<T>) -> Result<(), String> {
        if op.name.is_empty() || self.0.contains_key(op.name) {
            return Err(format!("empty or duplicate operation name '{}'", op.name));
        }
        if op.repeat_last && op.inputs.is_empty() {
            return Err(format!("{}: no input to repeat", op.name));
        }
        for (i, p) in op.params.iter().enumerate() {
            if p.name.is_empty() || op.params[..i].iter().any(|prev| prev.name == p.name) {
                return Err(format!("invalid parameter name '{}'", p.name));
            }
            if let Some(value) = &p.default {
                p.kind
                    .validate(value)
                    .map_err(|e| format!("{}: {e}", p.name))?;
            }
        }
        self.0.insert(op.name, op);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Result<&Operation<T>, String> {
        self.0
            .get(name)
            .ok_or_else(|| format!("unknown operation {name}"))
    }

    pub fn operations(&self) -> impl Iterator<Item = &Operation<T>> {
        self.0.values()
    }

    pub fn reference(&self) -> String {
        let mut out = String::new();
        for op in self.operations() {
            let mut fields: Vec<String> = op.inputs.iter().map(|s| s.to_string()).collect();
            if op.repeat_last
                && let Some(last) = fields.last_mut()
            {
                last.push('+');
            }
            for p in &op.params {
                let mut text = format!("{} {:?}", p.name, p.kind);
                if let Some(d) = &p.default {
                    write!(text, "={}", serde_json::json!(d)).unwrap();
                }
                if !p.unit.is_empty() {
                    write!(text, " {}", p.unit).unwrap();
                }
                fields.push(text);
            }
            writeln!(
                out,
                "{}@{}({}) -> {}  {}",
                op.name,
                op.version,
                fields.join(", "),
                op.output,
                op.description
            )
            .unwrap();
        }
        out
    }
}
