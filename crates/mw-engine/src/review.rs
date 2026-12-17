use crate::{Engine, Failure, Outcome, files};
use mw_core::{Id, Scene};
use mw_inspect::RayScene;
use mw_view::{Description, Pair};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, net::SocketAddr, time::Duration};

impl Engine {
    pub(crate) fn review(
        &mut self,
        revision: Option<&str>,
        before: Option<&str>,
        address: Option<SocketAddr>,
        stop: bool,
    ) -> Outcome {
        let root = self.session.store().root().to_owned();
        if stop {
            if revision.is_some() || before.is_some() || address.is_some() {
                return Err("review stop takes no revision, before or address"
                    .to_owned()
                    .into());
            }
            return Ok(json!({"stopped":mw_view::stop(&root).map_err(|e|e.to_string())?}));
        }
        let revision =
            self.resolve(revision.ok_or_else(|| "review needs a revision or stop".to_owned())?)?;
        if self.session.store().revision(revision)?.parts.is_empty() {
            return Err(mw_view::EMPTY.to_owned().into());
        }
        let scene = self.session.reopen(revision)?;
        let earlier = before.map(|s| self.earlier_scene(s, &scene)).transpose()?;
        let before = earlier.as_ref().map(|(id, _)| *id);
        if Some(revision) == before {
            return Err("before must be a different revision".to_owned().into());
        }
        fs::create_dir_all(root.join("review")).map_err(|e| e.to_string())?;
        self.review_model(revision, &scene)?;
        if let Some((id, other)) = earlier {
            self.review_model(id, &other)?;
        }
        let executable = self
            .one_shot
            .as_deref()
            .expect("review dispatched to one-shot helper");
        let (url, pid) = mw_view::start(
            &root,
            executable,
            address.unwrap_or_else(|| ([127, 0, 0, 1], 0).into()),
            Pair { revision, before },
        )
        .map_err(|e| format!("starting review server: {e}"))?;
        Ok(
            json!({"revision":revision,"before":before,"url":url,"pid":pid,"units":scene.settings().units}),
        )
    }

    fn review_model(&mut self, id: Id, scene: &Scene) -> Result<(), Failure> {
        let meshes = self.meshes(scene)?;
        let nodes = scene.parts();
        let parts: Vec<_> = meshes
            .iter()
            .map(|(name, mesh)| mw_io::Part {
                name,
                node: nodes[name],
                mesh,
            })
            .collect();
        let options = mw_io::ExportOptions::default();
        let export = mw_io::export_glb(&parts, scene.settings(), id, options)?;
        let root = self.session.store().root();
        files::save_glb(
            &mw_view::model_path(root, id),
            export,
            &parts,
            scene.settings(),
            options,
        )?;
        let model = Description {
            revision: id,
            units: scene.settings().units.clone(),
            parts: parts
                .iter()
                .map(|part| {
                    let mw_geom::Bounds { min, max } = part.mesh.bounds();
                    mw_view::Part {
                        name: part.name.to_owned(),
                        bounds: mw_view::Bounds { min, max },
                        size: std::array::from_fn(|i| max[i] - min[i]),
                    }
                })
                .collect(),
        };
        mw_view::describe(root, &model).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(crate) fn pins(&mut self, revision: &str, wait: f64) -> Outcome {
        let wait = Duration::try_from_secs_f64(wait)
            .map_err(|_| "wait must be finite nonnegative seconds".to_owned())?;
        let (revision, scene) = self.scene(revision)?;
        let records = mw_view::records(self.session.store().root(), revision, wait)
            .map_err(|e| e.to_string())?;
        // Keep one surface index at a time. Use the original pin location even
        // if the part has moved or disappeared in the revision being reviewed.
        let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for pin in &records.pins {
            groups.entry(&pin.spot.part).or_default().push(pin);
        }
        let mut checked = BTreeMap::new();
        for (name, pins) in groups {
            if !scene.outputs().contains_key(name) {
                continue;
            }
            let mesh = self.session.evaluate(&scene, name)?;
            let surface = RayScene::build([(name.as_str(), mesh.as_ref())])?;
            for pin in pins {
                let hit = surface
                    .closest_point(pin.spot.point)?
                    .ok_or_else(|| format!("no surface on part '{name}'"))?;
                checked.insert(pin.number, (hit.point, hit.distance));
            }
        }
        let mut pins = Vec::new();
        let mut answers = Vec::new();
        for pin in &records.pins {
            if pin.revision == revision {
                let (nearest, distance) = checked
                    .get(&pin.number)
                    .ok_or_else(|| format!("missing part '{}'", pin.spot.part))?;
                let mut data = json!(pin);
                data["nearest"] = json!(nearest);
                data["distance"] = json!(distance);
                pins.push(data);
            }
        }
        for answer in records.answers {
            let mut data = json!(answer);
            data["distance"] = checked
                .get(&answer.pin)
                .map_or(Value::Null, |(_, d)| json!(d));
            data["missing"] = json!(!checked.contains_key(&answer.pin));
            answers.push(data);
        }
        Ok(
            json!({"revision":revision,"units":scene.settings().units,"pins":pins,"answers":answers}),
        )
    }
}
