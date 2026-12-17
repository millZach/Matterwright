use crate::{
    ExportOptions, Part, Result,
    export::{Frame, Groups, oriented_normal},
    glb::{self, Instance},
};
use gltf::{
    Semantic,
    accessor::{DataType, Dimensions},
};
use mw_core::Settings;
use mw_geom::{Bounds, Mesh, Point};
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
    let mut checked_normals = vec![false; doc.accessors().len()];
    for instance in glb::instances(&doc)?.0 {
        check_static_mesh(&instance, bin, &mut checked_normals)?;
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
            worst_rounding_error: 0.,
            tolerance: error + 8. * f64::EPSILON * magnitude,
            matches: false,
        };
        if let Some(instance) = instances.remove(part.name) {
            check.found = true;
            let geometry_matches = measure(&instance, bin, scale, mesh, &mut check)?;
            check.matches = instance.node.as_ref().and_then(gltf::Node::name) == Some(part.name)
                && instance.mesh.name() == Some(part.name)
                && geometry_matches
                && check.worst_rounding_error <= check.tolerance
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

fn check_static_mesh(instance: &Instance<'_>, bin: &[u8], checked: &mut [bool]) -> Result<()> {
    let node = instance.node.as_ref();
    if node.is_some_and(|n| n.skin().is_some()) {
        return Err(format!("cannot verify active skin on '{}'", instance.name));
    }
    let weights = node
        .and_then(gltf::Node::weights)
        .or_else(|| instance.mesh.weights())
        .unwrap_or_default();
    for p in instance.mesh.primitives() {
        if p.morph_targets()
            .zip(weights)
            .any(|(target, &weight)| weight != 0. && target.positions().is_some())
        {
            return Err(format!(
                "cannot verify weighted POSITION morph on '{}'",
                instance.name
            ));
        }
        let a = p.get(&Semantic::Normals).ok_or("missing NORMAL")?;
        if a.data_type() != DataType::F32 || a.dimensions() != Dimensions::Vec3 || a.normalized() {
            return Err("expected float32 VEC3 for NORMAL".into());
        }
        // Groups commonly share an accessor. The raw scan already checked finiteness.
        if !std::mem::replace(&mut checked[a.index()], true) {
            let normals = p
                .reader(|_| Some(bin))
                .read_normals()
                .ok_or("invalid NORMAL")?;
            for (i, normal) in normals.enumerate() {
                let [x, y, z] = normal.map(f64::from);
                if ((x * x + y * y + z * z).sqrt() - 1.).abs() > 1e-6 {
                    return Err(format!("non-unit NORMAL at element {i}"));
                }
            }
        }
    }
    Ok(())
}

// Try the writer's order first. Only cyclic shifts preserve winding.
fn corner_error(source: [Point; 3], stored: [Point; 3], tolerance: f64) -> f64 {
    let mut best = f64::INFINITY;
    for shift in 0..3 {
        let mut worst = 0_f64;
        for i in 0..3 {
            let point = stored[(i + shift) % 3];
            let [x, y, z] = std::array::from_fn(|j| source[i][j] - point[j]);
            worst = worst.max(x.hypot(y).hypot(z));
        }
        best = best.min(worst);
        if best <= tolerance {
            break;
        }
    }
    best
}

fn measure(
    instance: &Instance<'_>,
    bin: &[u8],
    scale: f64,
    mesh: &Mesh,
    check: &mut PartCheck,
) -> Result<bool> {
    // The writer preserves triangulation order within each group. Look up
    // groups by name so the primitive order in the reopened file is immaterial.
    let groups = Groups::new(mesh);
    let mut source = mesh.triangulate()?;
    source.sort_by_key(|t| groups.owners[t.face as usize]);
    let mut rest = source.as_slice();
    let mut expected = BTreeMap::new();
    for (name, count) in groups.names.into_iter().zip(groups.counts) {
        if name.is_some() || count > 0 {
            let (triangles, tail) = rest.split_at(count);
            expected.insert(name, triangles);
            rest = tail;
        }
    }
    let mut oriented = true;
    let mirrored = instance.mirrored();
    let mut counts = BTreeMap::new();
    let mut bounds = Bounds {
        min: [f64::INFINITY; 3],
        max: [f64::NEG_INFINITY; 3],
    };
    if let Some(groups) = glb::extras(instance.mesh.extras())?[glb::EMPTY_GROUPS].as_array() {
        for name in groups {
            counts.insert(
                Some(name.as_str().ok_or("invalid empty group name")?.to_owned()),
                0,
            );
        }
    }
    for primitive in instance.mesh.primitives() {
        let group = glb::extras(primitive.extras())?[glb::FACE_GROUP]
            .as_str()
            .map(str::to_owned);
        let positions = primitive
            .reader(|_| Some(bin))
            .read_positions()
            .ok_or("missing glTF positions")?;
        let mut count = 0;
        let triangles = expected.get(&group.as_deref()).copied().unwrap_or_default();
        glb::triangles(&primitive, bin, |face| {
            let mut stored = [[0.; 3]; 3];
            for (point, v) in stored.iter_mut().zip(face) {
                let local = positions
                    .clone()
                    .nth(v as usize)
                    .ok_or("glTF position index out of range")?;
                *point = instance.position(local)?.map(|x| x / scale);
                for (i, &x) in point.iter().enumerate() {
                    if !x.is_finite() {
                        return Err("non-finite coordinate in scene units".into());
                    }
                    bounds.min[i] = bounds.min[i].min(x);
                    bounds.max[i] = bounds.max[i].max(x);
                }
            }
            if let Some(triangle) = triangles.get(count) {
                if mirrored {
                    stored.swap(1, 2);
                }
                let original = triangle.indices.map(|i| mesh.positions()[i as usize]);
                oriented &= oriented_normal(original, stored).is_ok();
                let error = corner_error(original, stored, check.tolerance);
                if !error.is_finite() {
                    return Err("non-finite corner displacement in scene units".into());
                }
                check.worst_rounding_error = check.worst_rounding_error.max(error);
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
    check.groups = counts.keys().flatten().cloned().collect();
    Ok(oriented
        && expected.len() == counts.len()
        && counts.iter().all(|(name, count)| {
            expected
                .get(&name.as_deref())
                .is_some_and(|group| group.len() == *count)
        }))
}
