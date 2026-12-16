//! Registry-driven, lazy recipes and project storage. Hosts supply an artifact type.
mod recipe;
mod registry;
mod revision;
mod session;
mod stats;
mod store;
mod value;

pub use recipe::{Call, Node, Recipe, Scene, Settings};
pub use registry::{Evaluate, Operation, Parameter, Registry};
pub use revision::Revision;
pub use session::Session;
pub use stats::{CacheSource, OperationStats, RunStats};
pub use store::{Artifact, Store};
pub use value::{Kind, Params, Value};

use serde::{Deserialize, Serialize};
use std::fmt;

/// A BLAKE3 digest. Only validated, fixed-length hex names can reach the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Id(blake3::Hash);

impl TryFrom<String> for Id {
    type Error = blake3::HexError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        blake3::Hash::from_hex(s).map(Self)
    }
}

impl From<Id> for String {
    fn from(id: Id) -> Self {
        id.to_string()
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Before validation succeeds a node has a local name but may have no content identity.
#[derive(Debug)]
pub struct Error {
    pub operation: String,
    pub node: Option<Id>,
    pub name: String,
    pub parts: Vec<String>,
    pub location: Option<String>,
    pub message: String,
}

pub type Result<T, E = Box<Error>> = std::result::Result<T, E>;

impl Error {
    pub fn new(message: impl ToString) -> Box<Self> {
        Box::new(Self {
            operation: String::new(),
            name: String::new(),
            node: None,
            parts: Vec::new(),
            location: None,
            message: message.to_string(),
        })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(location) = &self.location {
            write!(f, "{location}: ")?;
        }
        if !self.operation.is_empty() {
            write!(f, "{} in node {}", self.operation, self.name)?;
        } else if !self.name.is_empty() {
            write!(f, "node {}", self.name)?;
        }
        if let Some(id) = self.node {
            write!(f, " ({id})")?;
        }
        if !self.parts.is_empty() {
            write!(f, " for {}", self.parts.join(", "))?;
        }
        if !self.operation.is_empty() || !self.name.is_empty() {
            write!(f, ": ")?;
        }
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

fn field(hash: &mut blake3::Hasher, bytes: &[u8]) {
    hash.update(&(bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}
