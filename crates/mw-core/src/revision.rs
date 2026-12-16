use crate::{Artifact, Error, Id, Result, Scene, Session, Settings, Store};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize, Deserialize)]
pub struct Revision {
    pub parent: Option<Id>,
    pub recipe: Id,
    pub roots: BTreeMap<String, Id>,
    pub inputs: BTreeMap<String, Id>,
    pub settings: Settings,
}

impl Revision {
    /// Include added, removed and changed parts, sorted by name.
    pub fn diff(&self, other: &Self) -> BTreeSet<String> {
        self.roots
            .keys()
            .chain(other.roots.keys())
            .filter(|key| self.roots.get(*key) != other.roots.get(*key))
            .cloned()
            .collect()
    }
}

impl Store {
    fn save(&self, dir: &str, value: &impl Serialize) -> Result<Id> {
        let bytes = serde_json::to_vec(value).map_err(Error::new)?;
        let id = Id(blake3::hash(&bytes));
        self.write(dir, id, |w| w.write_all(&bytes))
            .map_err(Error::new)?;
        Ok(id)
    }

    fn load<T: serde::de::DeserializeOwned>(&self, dir: &str, id: Id) -> Result<T> {
        let bytes = self.read(dir, id).map_err(Error::new)?;
        if blake3::hash(&bytes) != id.0 {
            return Err(Error::new(format!("{dir}/{id} failed its integrity check")));
        }
        serde_json::from_slice(&bytes).map_err(Error::new)
    }

    pub fn revision(&self, id: Id) -> Result<Revision> {
        self.load("revisions", id)
    }
}

impl<T: Artifact> Session<T> {
    pub fn save_revision(&self, scene: &Scene, parent: Option<Id>) -> Result<Id> {
        self.check_scene(scene)?;
        let store = self.store();
        if let Some(id) = parent {
            store.revision(id)?;
        }
        let revision = Revision {
            parent,
            recipe: store.save("recipes", &scene.recipe())?,
            roots: scene.roots(),
            inputs: scene.inputs.clone(),
            settings: scene.settings.clone(),
        };
        store.save("revisions", &revision)
    }

    pub fn reopen(&mut self, id: Id) -> Result<Scene> {
        let revision = self.store().revision(id)?;
        let recipe = self.store().load("recipes", revision.recipe)?;
        let scene = self.prepare(recipe)?;
        if scene.roots() != revision.roots {
            return Err(Error::new("revision roots do not match the stored recipe"));
        }
        Ok(scene)
    }
}
