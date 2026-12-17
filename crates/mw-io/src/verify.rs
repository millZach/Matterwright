use crate::{
    ExportOptions, Part, Result,
    export::{Frame, Groups},
    glb::{self, Instance},
};
use mw_core::Settings;
use mw_geom::Bounds;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct ExportReport {
    pub units: String,
    pub meters_per_unit: f64,
    pub matches: bool,
    pub parts: Vec<PartCheck>,
    pub unexpected: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct PartCheck {
    pub name: String,
    pub found: bool,
    pub triangles: usize,
    pub groups: Vec<String>,
    pub bounds: Option<Bounds>,
    pub expected_bounds: Bounds,
    pub worst_rounding_error: f64,
    pub tolerance: f64,
    pub matches: bool,
}

/// Check named geometry in the active scene. Bounds come from drawn vertices,
/// never the extrema declared in accessor JSON.
pub fn verify_glb(
    bytes: &[u8],
    parts: &[Part<'_>],
    settings: &Settings,
    options: ExportOptions,
) -> Result<ExportReport> {
    let scale = options.scale(settings)?;
    let (doc, bin) = glb::open(bytes)?;
    let mut instances = BTreeMap::new();
    for instance in glb::instances(&doc)? {
        if instances.insert(instance.name.clone(), instance).is_some() {
            return Err("duplicate glTF part name".into());
        }
    }
    let mut checks = Vec::new();
    for part in parts {
        let mesh = part.mesh;
        let error = Frame::new(mesh, scale)?.worst_error(mesh)?;
        let expected = mesh.bounds();
        let magnitude = expected
            .min
            .into_iter()
            .chain(expected.max)
            .map(f64::abs)
            .fold(0., f64::max);
        let mut check = PartCheck {
            name: part.name.into(),
            found: false,
            triangles: 0,
            groups: Vec::new(),
            bounds: None,
            expected_bounds: expected,
            worst_rounding_error: error,
            tolerance: error + 8. * f64::EPSILON * magnitude,
            matches: false,
        };
        if let Some(instance) = instances.remove(part.name) {
            check.found = true;
            let groups = Groups::new(mesh);
            let expected_counts: BTreeMap<_, _> = groups
                .names
                .into_iter()
                .zip(groups.counts)
                .filter(|(name, count)| name.is_some() || *count > 0)
                .map(|(name, n)| (name.map(str::to_owned), n))
                .collect();
            let actual = measure(&instance, bin, scale, &mut check)?;
            check.groups = actual.keys().flatten().cloned().collect();
            check.matches = instance.node_name == Some(part.name)
                && instance.mesh.name() == Some(part.name)
                && actual == expected_counts
                && check.bounds.as_ref().is_some_and(|b| {
                    let e = &check.expected_bounds;
                    (0..3).all(|i| {
                        (b.min[i] - e.min[i]).abs() <= check.tolerance
                            && (b.max[i] - e.max[i]).abs() <= check.tolerance
                    })
                });
        }
        checks.push(check);
    }
    Ok(ExportReport {
        units: settings.units.clone(),
        meters_per_unit: scale,
        matches: instances.is_empty() && checks.iter().all(|c| c.matches),
        parts: checks,
        unexpected: instances.into_keys().collect(),
    })
}

fn measure(
    instance: &Instance<'_>,
    bin: &[u8],
    scale: f64,
    check: &mut PartCheck,
) -> Result<BTreeMap<Option<String>, usize>> {
    let mut counts = BTreeMap::new();
    let mut bounds = Bounds {
        min: [f64::INFINITY; 3],
        max: [f64::NEG_INFINITY; 3],
    };
    if let Some(groups) = glb::extras(instance.mesh.extras())?["empty_groups"].as_array() {
        for name in groups {
            counts.insert(
                Some(name.as_str().ok_or("invalid empty group name")?.to_owned()),
                0,
            );
        }
    }
    for primitive in instance.mesh.primitives() {
        let group = glb::extras(primitive.extras())?["face_group"]
            .as_str()
            .map(str::to_owned);
        let positions = primitive
            .reader(|_| Some(bin))
            .read_positions()
            .ok_or("missing glTF positions")?;
        let mut count = 0;
        glb::triangles(&primitive, bin, |face| {
            for v in face {
                let local = positions
                    .clone()
                    .nth(v as usize)
                    .ok_or("glTF position index out of range")?;
                for (i, x) in instance.position(local)?.into_iter().enumerate() {
                    let x = x / scale;
                    if !x.is_finite() {
                        return Err("non-finite coordinate in scene units".into());
                    }
                    bounds.min[i] = bounds.min[i].min(x);
                    bounds.max[i] = bounds.max[i].max(x);
                }
            }
            count += 1;
            Ok(())
        })?;
        if counts.insert(group, count).is_some() {
            return Err("duplicate primitive group".into());
        }
        check.triangles += count;
    }
    if check.triangles > 0 {
        check.bounds = Some(bounds);
    }
    Ok(counts)
}
