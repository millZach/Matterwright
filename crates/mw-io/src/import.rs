use crate::{Result, glb, obj, ply, stl};
use mw_core::{Call, Id, Registry};
use mw_geom::Point;
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Glb,
    Obj,
    Ply,
    Stl,
}

#[derive(Debug)]
pub struct Import {
    pub parts: Vec<ImportedPart>,
    pub report: ImportReport,
}

#[derive(Debug)]
pub struct ImportedPart {
    pub name: String,
    pub call: Call,
}

#[derive(Debug, Serialize)]
pub struct ImportReport {
    pub source: Id,
    pub format: Format,
    pub units: Option<&'static str>,
    pub up_axis: Option<&'static str>,
    pub parts: Vec<PartSummary>,
    pub dropped: BTreeSet<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct PartSummary {
    pub name: String,
    pub vertices: usize,
    pub faces: usize,
}

#[derive(Default)]
pub(crate) struct Geometry {
    pub points: Vec<Point>,
    pub faces: Vec<Vec<u32>>,
}

pub(crate) struct Builder {
    result: Import,
    template: Call,
    names: BTreeMap<String, usize>,
}

impl Builder {
    pub fn dropped(&mut self, item: impl Into<String>) {
        self.result.report.dropped.insert(item.into());
    }

    pub fn note(&mut self, note: impl Into<String>) {
        self.result.report.notes.push(note.into());
    }

    pub fn part(&mut self, base: &str, geometry: Geometry) -> Result<()> {
        let Geometry { points, faces } = geometry;
        if points.is_empty() || faces.is_empty() {
            return Err(format!("'{base}' needs vertices and polygon faces"));
        }
        if points.len() > u32::MAX as usize || points.iter().flatten().any(|x| !x.is_finite()) {
            return Err(format!(
                "'{base}' needs finite coordinates and at most u32::MAX vertices"
            ));
        }
        let mut count = 0u32;
        for (i, face) in faces.iter().enumerate() {
            if face.len() < 3 {
                return Err(format!("'{base}' face {i} needs at least three vertices"));
            }
            if let Some(index) = face.iter().find(|&&v| v as usize >= points.len()) {
                return Err(format!(
                    "'{base}' face {i}: vertex index {index} out of range"
                ));
            }
            count = count
                .checked_add(u32::try_from(face.len()).map_err(|_| "face too large")?)
                .ok_or("too many polygon indices")?;
        }

        let mut name = base.to_owned();
        while let Some(n) = self.names.get_mut(base) {
            *n += 1;
            name = format!("{base}.{n}");
            if !self.names.contains_key(&name) {
                break;
            }
        }
        self.names.insert(name.clone(), 1);
        self.result.report.parts.push(PartSummary {
            name: name.clone(),
            vertices: points.len(),
            faces: faces.len(),
        });
        let mut call = self.template.clone();
        call.params.insert("vertices".into(), json!(points));
        drop(points);
        call.params.insert("faces".into(), json!(faces));
        self.result.parts.push(ImportedPart { name, call });
        Ok(())
    }
}

/// Return recipe-ready mesh calls and a digest of the unmodified source bytes.
/// Unknown units or axes are left unspecified. No external files are followed.
pub fn import(format: Format, bytes: &[u8]) -> Result<Import> {
    let mut registry = Registry::default();
    mw_geom::register(&mut registry)?;
    let mut builder = Builder {
        template: registry.get("mesh")?.call(),
        names: BTreeMap::new(),
        result: Import {
            parts: Vec::new(),
            report: ImportReport {
                source: Id::try_from(blake3::hash(bytes).to_string()).map_err(|e| e.to_string())?,
                format,
                units: (format == Format::Glb).then_some("m"),
                up_axis: (format == Format::Glb).then_some("+Z"),
                parts: Vec::new(),
                dropped: BTreeSet::new(),
                notes: Vec::new(),
            },
        },
    };
    match format {
        Format::Glb => glb::read(bytes, &mut builder),
        Format::Obj => obj::read(bytes, &mut builder),
        Format::Ply => ply::read(bytes, &mut builder),
        Format::Stl => stl::read(bytes, &mut builder),
    }?;
    if builder.result.parts.is_empty() {
        return Err(format!("{format:?} contains no polygon meshes"));
    }
    Ok(builder.result)
}

pub(crate) fn number(word: &str) -> Result<f64> {
    word.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .ok_or_else(|| format!("expected a finite number, got '{word}'"))
}
