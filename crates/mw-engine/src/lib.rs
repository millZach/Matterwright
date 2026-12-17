//! Shared, sequential request interface for Matterwright hosts.
mod files;
mod helper;
mod inspect;
mod protocol;
mod reference;
mod review;
pub use reference::USAGE;

use mw_core::{Id, Recipe, Registry, Scene, Session};
use mw_geom::Mesh;
pub use protocol::{Action, Failure, RawJson, Request, Response};
use serde_json::{Map, Value as Json, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

type Outcome = Result<Json, Failure>;
/// Evaluated parts by name, in name order.
type Meshes = Vec<(String, Arc<Mesh>)>;

pub fn registry() -> Result<Registry<Mesh>, String> {
    let mut registry = Registry::default();
    mw_geom::register(&mut registry)?;
    mw_subdiv::register(&mut registry)?;
    mw_solid::register(&mut registry)?;
    Ok(registry)
}

#[derive(Default)]
pub struct Options {
    /// When set, only reference and show execute in this process.
    pub helper: Option<PathBuf>,
}

pub struct Engine {
    session: Session<Mesh>,
    options: Options,
    one_shot: Option<PathBuf>,
}

impl Engine {
    pub fn open(project: impl AsRef<Path>, options: Options) -> Result<Self, String> {
        let session = Session::open(project, registry()?, Session::<Mesh>::DEFAULT_BUDGET)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            session,
            options,
            one_shot: None,
        })
    }

    /// Only the single-request CLI process should retain review geometry.
    pub fn one_shot(mut self, executable: PathBuf) -> Self {
        self.one_shot = Some(executable);
        self
    }

    pub fn handle(&mut self, request: Request) -> Response {
        let review = matches!(request.action, Action::Review { .. } | Action::Pins { .. });
        let helper = self
            .options
            .helper
            .as_deref()
            .or_else(|| (review && self.one_shot.is_none()).then_some(Path::new("mw")));
        if let Some(helper) = helper
            && !matches!(request.action, Action::Reference {} | Action::Show { .. })
        {
            return match helper::send(helper, self.session.store().root(), &request) {
                Ok(response) => response,
                Err(message) => Response::new(request.id, Err(message.into())),
            };
        }
        Response::new(request.id, self.dispatch(request.action))
    }

    fn dispatch(&mut self, action: Action) -> Outcome {
        match action {
            Action::Reference {} => {
                let text = reference::text(self.session.registry());
                Ok(json!({"text":text}))
            }
            Action::Run {
                script,
                recipe,
                parent,
                parts,
                stats,
            } => {
                let recipe = match (script, recipe) {
                    (Some(text), None) => mw_lang::parse(&text, self.session.registry())?,
                    (None, Some(recipe)) => recipe,
                    _ => {
                        return Err(
                            String::from("run requires exactly one of script or recipe").into()
                        );
                    }
                };
                let parent = parent.as_deref().map(|s| self.resolve(s)).transpose()?;
                let mut outcome = self.run(recipe, parent, parts);
                if stats {
                    let data = match &mut outcome {
                        Ok(data) => data,
                        Err(error) => &mut error.details,
                    };
                    data["stats"] = json!(self.session.stats());
                }
                outcome
            }
            Action::Show { revision } => {
                let id = self.resolve(&revision)?;
                let record = self.session.store().revision(id)?;
                let scene = self.session.reopen(id)?;
                Ok(
                    json!({"revision":id,"parent":record.parent,"units":record.settings.units,
                    "parts":record.parts,"inputs":record.inputs,"script":mw_lang::print(&scene.recipe())}),
                )
            }
            Action::Describe {
                revision,
                parts,
                pair_budget,
            } => self.describe(&revision, parts, pair_budget),
            Action::Check {
                revision,
                checks,
                before,
            } => self.check(&revision, &checks, before.as_deref()),
            Action::Sheet {
                revision,
                path,
                before,
                options,
            } => self.sheet(&revision, &path, before.as_deref(), &options),
            Action::Review {
                revision,
                before,
                address,
                stop,
            } => self.review(revision.as_deref(), before.as_deref(), address, stop),
            Action::Pins {
                revision,
                wait_seconds,
            } => self.pins(&revision, wait_seconds.unwrap_or_default()),
            Action::Compare {
                revision,
                before,
                region,
                samples,
            } => self.compare(&revision, &before, region.as_ref(), samples.unwrap_or(1024)),
            Action::Export {
                revision,
                path,
                meters_per_unit,
                smooth_angle_degrees,
            } => self.export(
                &revision,
                &path,
                mw_io::ExportOptions {
                    meters_per_unit,
                    smooth_angle_degrees,
                },
            ),
            Action::Import {
                path,
                format,
                units,
            } => self.import(&path, format.as_deref(), units),
        }
    }

    fn resolve(&self, prefix: &str) -> Result<Id, String> {
        if !(8..=64).contains(&prefix.len()) || !prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!(
                "expected 8 to 64 hexadecimal digits for revision '{prefix}'"
            ));
        }
        let prefix = prefix.to_ascii_lowercase();
        let dir = self.session.store().root().join("revisions");
        let unknown = || format!("unknown revision '{prefix}'");
        if prefix.len() == 64 {
            if !dir.join(&prefix).try_exists().map_err(|e| e.to_string())? {
                return Err(unknown());
            }
            return Id::try_from(prefix).map_err(|e| e.to_string());
        }

        let mut found = None;
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with(&prefix)
                && let Ok(id) = Id::try_from(name)
                && entry.file_type().map_err(|e| e.to_string())?.is_file()
            {
                if found.is_some() {
                    return Err(format!("ambiguous revision '{prefix}', supply more digits"));
                }
                found = Some(id);
            }
        }
        found.ok_or_else(unknown)
    }

    fn run(&mut self, recipe: Recipe, parent: Option<Id>, parts: Option<Vec<String>>) -> Outcome {
        let scene = self.session.prepare(recipe)?;
        let ids = scene.parts();
        let mut results = Map::new();
        for name in selected(&scene, parts) {
            let cached = self
                .session
                .cached_measurements(&scene, &name, valid_measurements);
            let measurements = match cached {
                Some(stored) => stored,
                None => {
                    let (mesh, measured) = self.evaluate_measured(&scene, &name)?;
                    self.session
                        .save_measurements(&scene, &name, &mesh, &measured)?;
                    measured
                }
            };
            let id = ids[&name];
            results.insert(name, json!({"id":id,"measurements":measurements}));
        }
        let revision = self.session.save_revision(&scene, parent)?;
        Ok(json!({"revision":revision, "units":scene.settings().units, "parts":results}))
    }

    fn evaluate_measured(
        &mut self,
        scene: &Scene,
        part: &str,
    ) -> mw_core::Result<(Arc<Mesh>, Json)> {
        thread::scope(|scope| {
            let mut worker = None;
            let mesh = self.session.evaluate_with(scene, part, |mesh| {
                // Measurement can use two processors. Overlap it with encoding
                // and publication only when a third processor is available.
                if mesh.face_count() >= Mesh::PARALLEL_MEASURE_FACES
                    && thread::available_parallelism().is_ok_and(|n| n.get() >= 3)
                {
                    let mesh = Arc::clone(mesh);
                    worker = thread::Builder::new()
                        .spawn_scoped(scope, move || mesh.measure())
                        .ok();
                }
            })?;
            let measured = match worker {
                Some(handle) => handle.join().expect("measurement worker panicked"),
                None => mesh.measure(),
            };
            Ok((mesh, json!(measured)))
        })
    }

    fn scene(&mut self, revision: &str) -> Result<(Id, Scene), Failure> {
        let id = self.resolve(revision)?;
        Ok((id, self.session.reopen(id)?))
    }

    fn meshes(&mut self, scene: &Scene) -> mw_core::Result<Meshes> {
        scene
            .outputs()
            .keys()
            .map(|name| Ok((name.clone(), self.session.evaluate(scene, name)?)))
            .collect()
    }
}

fn selected(scene: &Scene, parts: Option<Vec<String>>) -> Vec<String> {
    parts.unwrap_or_else(|| scene.outputs().keys().cloned().collect())
}

// Validate the reply form before recording a hit. A missing field differs from an
// explicit null (unknown volume or a magnitude outside the JSON number range).
fn valid_measurements(value: &Json) -> bool {
    let (Some(fields), Some(bounds)) = (value.as_object(), value["bounds"].as_object()) else {
        return false;
    };
    fields.len() == 5
        && bounds.len() == 2
        && ["min", "max"].into_iter().all(|key| {
            bounds
                .get(key)
                .and_then(Json::as_array)
                .is_some_and(|xyz| xyz.len() == 3 && xyz.iter().all(Json::is_f64))
        })
        && value["vertex_count"].is_u64()
        && value["face_count"].is_u64()
        && ["surface_area", "volume"]
            .into_iter()
            .all(|key| fields.get(key).is_some_and(|n| n.is_null() || n.is_f64()))
}
