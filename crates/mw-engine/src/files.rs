use crate::{Engine, Failure, Meshes, Outcome};
use mw_core::{Id, Recipe, Scene, Settings};
use mw_io::{Export, ExportOptions, Format, Part};
use serde_json::{Value as Json, json};
use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    path::Path,
};

// Verify the closed file on the same filesystem before it can replace a good deliverable.
pub(crate) fn publish<T>(
    path: &Path,
    bytes: Vec<u8>,
    verify: impl FnOnce(&Path) -> Result<T, Failure>,
) -> Result<(Json, T), Failure> {
    let name = path
        .to_str()
        .ok_or_else(|| String::from("expected a UTF-8 output path"))?;
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut suffix = 0u64;
    let (temp, mut file) = loop {
        suffix += 1;
        let temp = path.with_file_name(format!(".mw-{}-{suffix}.tmp", std::process::id()));
        if temp == path {
            continue;
        }
        match File::create_new(&temp) {
            Ok(file) => break (temp, file),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(failed(e).into()),
        }
    };
    let result = (|| {
        let written = file.write_all(&bytes).and_then(|_| file.flush());
        drop(file);
        written.map_err(failed)?;
        let metadata =
            json!({"path":name,"bytes":bytes.len(),"digest":blake3::hash(&bytes).to_string()});
        drop(bytes);
        let report = verify(&temp)?;
        fs::rename(&temp, path).map_err(failed)?;
        Ok((metadata, report))
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub(crate) fn save_glb(
    path: &Path,
    export: Export,
    parts: &[Part<'_>],
    settings: &Settings,
    options: ExportOptions,
) -> Outcome {
    let (file, verified) = publish(path, export.bytes, |temp| {
        let bytes = fs::read(temp).map_err(|e| format!("reopening {}: {e}", path.display()))?;
        let report = mw_io::verify_glb(&bytes, parts, settings, options)?;
        if !report.matches {
            let different: Vec<_> = report
                .parts
                .iter()
                .filter(|p| !p.matches)
                .map(|p| &p.name)
                .collect();
            return Err(Failure {
                message: format!(
                    "GLB verification failed, missing or different parts {different:?}, unexpected {:?}",
                    report.unexpected
                ),
                details: json!({"export":export.report,"verification":report}),
            });
        }
        Ok(report)
    })?;
    Ok(json!({"file":file,"export":export.report,"verification":verified}))
}

impl Engine {
    /// Refuse a destination that would replace project files or an input that `revisions` record.
    pub(crate) fn check_destination(&self, path: &Path, revisions: &[Id]) -> Result<(), Failure> {
        self.check_location(path)?;
        // An input is recorded by digest alone, so compare contents instead of paths.
        let mut recorded = Vec::new();
        for &revision in revisions {
            let inputs = self.session.store().revision(revision)?.inputs;
            recorded.extend(
                inputs
                    .into_iter()
                    .map(|(name, id)| (id.to_string(), name, revision)),
            );
        }
        if recorded.is_empty() || !path.is_file() {
            return Ok(());
        }
        let failed = |e: std::io::Error| format!("{}: {e}", path.display());
        let mut hasher = blake3::Hasher::new();
        hasher
            .update_reader(File::open(path).map_err(failed)?)
            .map_err(failed)?;
        let held = hasher.finalize().to_string();
        match recorded.iter().find(|(digest, ..)| *digest == held) {
            Some((_, name, revision)) => Err(format!(
                "destination '{}' holds input '{name}' of revision {revision}. Choose another path.",
                path.display()
            )
            .into()),
            None => Ok(()),
        }
    }

    fn check_location(&self, path: &Path) -> Result<(), String> {
        // Path::file_name ignores trailing separators, which a rename may also strip.
        let spelling = path.to_str().ok_or("expected a UTF-8 output path")?;
        if path.file_name().is_none() || spelling.ends_with(std::path::is_separator) {
            return Err(format!(
                "destination '{}' needs a file name",
                path.display()
            ));
        }
        if path.is_dir() {
            return Err(format!("destination '{}' is a directory", path.display()));
        }
        // The file may be new. Resolve the directory that will receive the rename.
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let parent = parent.canonicalize().map_err(|e| {
            format!(
                "{}: {e}. Choose an existing directory outside the project folder.",
                path.display()
            )
        })?;
        let root = self.session.store().root(); // Canonical since Store::open.
        if parent.starts_with(root)
            || (cfg!(windows)
                && parent
                    .ancestors()
                    .any(|p| p.as_os_str().eq_ignore_ascii_case(root.as_os_str())))
        {
            return Err(format!(
                "output '{}' must be outside the project folder",
                path.display()
            ));
        }
        Ok(())
    }

    pub(crate) fn export(
        &mut self,
        revision: &str,
        path: &Path,
        options: ExportOptions,
    ) -> Outcome {
        let (id, scene) = self.scene(revision)?;
        self.check_destination(path, &[id])?;
        let (mut result, _) = self.write_glb(id, &scene, path, options)?;
        result["revision"] = json!(id);
        Ok(result)
    }

    /// Write every part of a revision to a verified GLB. Returns the file
    /// report and the named meshes that were written.
    pub(crate) fn write_glb(
        &mut self,
        id: Id,
        scene: &Scene,
        path: &Path,
        options: ExportOptions,
    ) -> Result<(Json, Meshes), Failure> {
        let meshes = self.meshes(scene)?;
        let nodes = scene.parts();
        let parts: Vec<_> = meshes
            .iter()
            .map(|(name, mesh)| Part {
                name,
                node: nodes[name],
                mesh,
            })
            .collect();
        let export = mw_io::export_glb(&parts, scene.settings(), id, options)?;
        let report = save_glb(path, export, &parts, scene.settings(), options)?;
        Ok((report, meshes))
    }

    pub(crate) fn import(
        &mut self,
        path: &Path,
        format: Option<&str>,
        units: Option<String>,
    ) -> Outcome {
        let format = format
            .or_else(|| path.extension()?.to_str())
            .unwrap_or_default();
        let format = match format.to_ascii_lowercase().as_str() {
            "glb" => Format::Glb,
            "obj" => Format::Obj,
            "stl" => Format::Stl,
            "ply" => Format::Ply,
            _ => {
                return Err(format!("expected glb, obj, stl or ply format, got '{format}'").into());
            }
        };
        let units = match (format, units) {
            (Format::Glb, Some(label)) if label != "m" => {
                return Err(String::from("GLB coordinates use meters (m)").into());
            }
            (Format::Glb, _) => "m".into(),
            (_, Some(label)) if !label.trim().is_empty() => label,
            _ => {
                return Err(String::from(
                    "OBJ, STL and PLY imports require an explicit units label.",
                )
                .into());
            }
        };
        let name = path
            .to_str()
            .ok_or_else(|| String::from("expected a UTF-8 input path"))?;
        let bytes = fs::read(path).map_err(|e| format!("{name}: {e}"))?;
        let imported = mw_io::import(format, &bytes)?;
        let file = json!({"path":name,"bytes":bytes.len(),"digest":imported.report.source});
        drop(bytes);
        let mut recipe = Recipe {
            settings: Settings { units },
            inputs: [("source".into(), imported.report.source)].into(),
            ..Recipe::default()
        };
        for part in imported.parts {
            recipe.outputs.insert(part.name.clone(), part.name.clone());
            recipe.nodes.insert(part.name, part.call);
        }
        let scene = self.session.prepare(recipe)?;
        let revision = self.session.save_revision(&scene, None)?;
        Ok(json!({"revision":revision,"units":scene.settings().units,
            "up_axis":imported.report.up_axis.unwrap_or("unknown"),"file":file,
            "script":mw_lang::print(&scene.recipe()),"report":imported.report}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mw_geom::Mesh;

    #[test]
    fn mismatched_saved_glb_is_never_published() {
        let dir = std::env::temp_dir().join(format!("mw-verify-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("asset.glb");
        let node = Id::try_from("ab".repeat(32)).unwrap();
        let mesh =
            Mesh::from_faces(vec![[0.; 3], [1., 0., 0.], [0., 1., 0.]], &[vec![0, 1, 2]]).unwrap();
        let part = Part {
            name: "actual",
            node,
            mesh: &mesh,
        };
        let settings = Settings::default();
        let export = mw_io::export_glb(&[part], &settings, node, ExportOptions::default()).unwrap();
        let expected = Part {
            name: "expected",
            ..part
        };
        let error = save_glb(
            &path,
            export,
            &[expected],
            &settings,
            ExportOptions::default(),
        )
        .unwrap_err();
        assert!(error.message.contains("expected") && error.message.contains("actual"));
        assert_eq!(error.details["export"]["matches"], true);
        assert_eq!(error.details["verification"]["matches"], false);
        assert!(!path.exists());
        fs::remove_dir(dir).unwrap();
    }
}
