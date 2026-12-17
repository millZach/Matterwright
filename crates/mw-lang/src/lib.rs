//! Compact scripts for a host's operation registry. No evaluation or store access.
mod parse;
mod tokens;
mod values;

pub use parse::parse;

use mw_core::{Recipe, Registry, Settings};
use serde_json::Value as Json;
use std::fmt::{self, Write};

/// The first error. Lines and Unicode scalar columns start at one.
#[derive(Debug, PartialEq, Eq)]
pub struct Error {
    pub line: usize,
    pub column: usize,
    /// Source spelling, including quotes if present. Empty at end of input.
    pub found: String,
    pub expected: String,
    pub suggestion: Option<String>,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: expected {}, found ",
            self.line, self.column, self.expected
        )?;
        match self.found.as_str() {
            "" => f.write_str("end of input")?,
            token if tokens::is_line_break(token) => f.write_str("end of line")?,
            token => write!(f, "{token:?}")?,
        }
        if let Some(name) = &self.suggestion {
            write!(f, ". Did you mean {}?", spell(name))?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {}

fn spell(name: &str) -> String {
    if name.is_empty() || name.chars().any(tokens::delimiter) {
        Json::from(name).to_string()
    } else {
        name.to_owned()
    }
}

fn spell_kind(kind: &str) -> String {
    if kind.ends_with('+') {
        serde_json::to_string(kind).unwrap()
    } else {
        spell(kind)
    }
}

/// Canonical text for a valid recipe. Preserve labels, optional pins and
/// explicitly supplied values. Parsing establishes new locations in this text.
pub fn print(recipe: &Recipe) -> String {
    let mut out = String::new();
    if recipe.settings != Settings::default() {
        writeln!(out, "units {}", spell(&recipe.settings.units)).unwrap();
    }
    for (name, id) in &recipe.inputs {
        writeln!(out, "input {}={id}", spell(name)).unwrap();
    }
    for (label, call) in &recipe.nodes {
        write!(out, "{}={}", spell(label), spell(&call.op)).unwrap();
        if let Some(version) = call.version {
            write!(out, "@{version}").unwrap();
        }
        for input in &call.inputs {
            write!(out, " {}", spell(input)).unwrap();
        }
        for (name, value) in &call.params {
            write!(out, " {}={value}", spell(name)).unwrap();
        }
        out.push('\n');
    }
    for (part, label) in &recipe.outputs {
        writeln!(out, "part {}={}", spell(part), spell(label)).unwrap();
    }
    out
}

/// A self-contained tool prompt. Every signature comes from the host registry.
pub fn reference<T>(registry: &Registry<T>) -> String {
    let mut out = String::from(
        "result=op inputNames... key=value... [| op ...]  # pipe feeds first input\n\
         part name=result (required)   units mm (default m)   input name=64hex (provenance)\n\
         One statement/line. # comments. Unique results, forward references OK. JSON-quote unusual names.\n\
         JSON values: Vec3=[x,y,z], Points=[Vec3,...], Faces=[[i,j,k,...],...], stored array={\"literal\":\"64hex\"}.\n\
         op@version (pin optional) ordered input kinds (+ means one or more) key:Kind(unit)=default -> output. Only defaulted keys are optional.\n",
    );
    for op in registry.operations() {
        write!(out, "{}@{}", spell(op.name), op.version).unwrap();
        for kind in op.inputs {
            write!(out, " {}", spell_kind(kind)).unwrap();
        }
        if op.repeat_last {
            out.push('+');
        }
        for p in &op.params {
            write!(out, " {}:{:?}", spell(p.name), p.kind).unwrap();
            if !p.unit.is_empty() {
                write!(out, "({})", spell(p.unit)).unwrap();
            }
            if let Some(default) = &p.default {
                write!(out, "={}", serde_json::to_string(default).unwrap()).unwrap();
            }
        }
        writeln!(
            out,
            " -> {}  {}",
            spell_kind(op.output),
            op.description.replace(['\r', '\n'], " ")
        )
        .unwrap();
    }
    out
}
