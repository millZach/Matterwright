use crate::{Engine, Outcome, selected};
use mw_geom::Mesh;
use mw_inspect::{Check, Region};
use serde_json::{Map, json};
use std::{path::Path, sync::Arc};

fn borrowed(parts: &[(String, Arc<Mesh>)]) -> Vec<(&str, &Mesh)> {
    parts
        .iter()
        .map(|(name, mesh)| (name.as_str(), mesh.as_ref()))
        .collect()
}

impl Engine {
    pub(crate) fn describe(
        &mut self,
        revision: &str,
        parts: Option<Vec<String>>,
        budget: Option<usize>,
    ) -> Outcome {
        let (id, scene) = self.scene(revision)?;
        let mut results = Map::new();
        for name in selected(&scene, parts) {
            let mesh = self.session.evaluate(&scene, &name)?;
            let report =
                mw_inspect::describe(&mesh, budget).map_err(|e| format!("part {name}: {e}"))?;
            results.insert(name, json!(report));
        }
        Ok(json!({"revision":id,"units":scene.settings().units,"parts":results}))
    }

    pub(crate) fn check(
        &mut self,
        revision: &str,
        checks: &[Check],
        before: Option<&str>,
    ) -> Outcome {
        let (id, scene) = self.scene(revision)?;
        let mut parts = self.meshes(&scene)?;
        let mut previous = None;
        if let Some(before) = before {
            if let Some(name) = scene.outputs().keys().find(|s| s.starts_with("before:")) {
                return Err(format!("part '{name}' conflicts with reserved before: names").into());
            }
            let (old, earlier) = self.scene(before)?;
            previous = Some(old);
            for name in earlier.outputs().keys() {
                parts.push((
                    format!("before:{name}"),
                    self.session.evaluate(&earlier, name)?,
                ));
            }
        }
        let results = mw_inspect::run_checks(borrowed(&parts), &scene.settings().units, checks);
        Ok(json!({"revision":id,"before":previous,"checks":results}))
    }

    pub(crate) fn compare(
        &mut self,
        revision: &str,
        before: &str,
        region: Option<&Region>,
        samples: usize,
    ) -> Outcome {
        if samples == 0 {
            return Err(String::from("samples must be positive").into());
        }
        let (old_id, earlier) = self.scene(before)?;
        let (id, scene) = self.scene(revision)?;
        let old = self.session.store().revision(old_id)?;
        let new = self.session.store().revision(id)?;
        let diff = new.diff(&old);
        let identical: Map<_, _> = new
            .parts
            .iter()
            .filter(|(name, _)| !diff.contains(*name))
            .map(|(name, node)| (name.clone(), json!(node)))
            .collect();
        let mut added = Vec::new();
        let mut removed = Vec::new();
        let mut changed = Map::new();
        for name in diff {
            if !old.parts.contains_key(&name) {
                added.push(name);
            } else if !new.parts.contains_key(&name) {
                removed.push(name);
            } else {
                let a = self.session.evaluate(&earlier, &name)?;
                let b = self.session.evaluate(&scene, &name)?;
                let report = mw_inspect::compare(&a, &b, region, samples)
                    .map_err(|e| format!("part {name}: {e}"))?;
                changed.insert(name, json!(report));
            }
        }
        Ok(
            json!({"revision":id,"before":old_id,"added":added,"removed":removed,
            "changed":changed,"identical":identical}),
        )
    }

    pub(crate) fn sheet(
        &mut self,
        revision: &str,
        path: &Path,
        before: Option<&str>,
        options: &mw_preview::Options,
    ) -> Outcome {
        let (id, scene) = self.scene(revision)?;
        let parts = self.meshes(&scene)?;
        let mut previous = None;
        let sheet = if let Some(before) = before {
            let (old, earlier) = self.scene(before)?;
            previous = Some(old);
            let original = self.meshes(&earlier)?;
            mw_preview::compare(&borrowed(&original), &borrowed(&parts), options)?
        } else {
            mw_preview::render(&borrowed(&parts), options)?
        };
        drop(sheet.samples);
        let (file, ()) = crate::files::publish(path, sheet.png, |_| Ok(()))?;
        Ok(json!({"revision":id,"before":previous,"file":file,"description":sheet.description}))
    }
}
