//! Closed solid operations for the Matterwright mesh registry.
mod bridge;
mod validate;

use manifold3d::{Manifold, OpType};
use mw_core::{Evaluate, Kind, Operation, Parameter, Params, Registry, Value};
use mw_geom::Mesh;
use std::sync::Arc;

/// Register solid Booleans, point-cloud hulls and plane trimming.
pub fn register(registry: &mut Registry<Mesh>) -> Result<(), String> {
    let repeat = |name, description, inputs, evaluate: Evaluate<Mesh>| Operation {
        name,
        description,
        version: 1,
        params: vec![],
        inputs,
        repeat_last: true,
        output: "mesh",
        evaluate,
    };
    registry.register(repeat(
        "union",
        "Fuse one or more closed solids.",
        &["mesh"],
        |_, inputs| boolean(inputs, OpType::Add),
    ))?;
    registry.register(repeat(
        "difference",
        "Subtract each subsequent closed solid from the first.",
        &["mesh", "mesh"],
        |_, inputs| boolean(inputs, OpType::Subtract),
    ))?;
    registry.register(repeat(
        "intersection",
        "Keep the volume shared by all closed solids.",
        &["mesh", "mesh"],
        |_, inputs| boolean(inputs, OpType::Intersect),
    ))?;
    registry.register(repeat(
        "hull",
        "Enclose all input vertices in a convex solid. Open meshes are allowed.",
        &["mesh"],
        hull,
    ))?;
    registry.register(Operation {
        name: "trim",
        description: "Keep the closed solid on the normal side of the plane and group the cut faces.",
        version: 1,
        params: vec![
            Parameter {
                name: "point",
                kind: Kind::Vec3,
                unit: "scene",
                default: Some(Value::Vec3([0.; 3])),
            },
            Parameter {
                name: "normal",
                kind: Kind::Vec3,
                unit: "",
                default: Some(Value::Vec3([0., 0., 1.])),
            },
            Parameter {
                name: "group",
                kind: Kind::Text,
                unit: "",
                default: Some(Value::Text("cut".into())),
            },
        ],
        inputs: &["mesh"],
        repeat_last: false,
        output: "mesh",
        evaluate: trim,
    })
}

fn boolean(inputs: &[Arc<Mesh>], op: OpType) -> Result<Mesh, String> {
    let mut result = bridge::solid(&inputs[0], 1)?;
    for (i, mesh) in inputs.iter().enumerate().skip(1) {
        let next = bridge::solid(mesh, i + 1)?;
        result = result.boolean(&next, op);
        // Force this pair before loading another operand into the lazy CSG tree.
        result
            .status()
            .map_err(|e| format!("combining input {}: {e}", i + 1))?;
    }
    bridge::output(result, inputs, None)
}

fn trim(mut params: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let point = params.take_vec3("point")?;
    let normal = params.take_vec3("normal")?;
    let group = params.take_text("group")?;
    if group.trim().is_empty() {
        return Err("group must name the cut faces".into());
    }
    let scale = normal.map(f64::abs).into_iter().fold(0., f64::max);
    if scale == 0. {
        return Err("normal must have nonzero length".into());
    }
    let [x, y, z] = normal.map(|v| v / scale);
    let length = x.hypot(y).hypot(z);
    let unit = [x, y, z].map(|v| v / length);
    let offset = unit.iter().zip(point).map(|(n, p)| n * p).sum::<f64>();
    if !offset.is_finite() {
        return Err("plane offset exceeds the finite coordinate range".into());
    }
    let solid = bridge::solid(&inputs[0], 1)?;
    // Manifold constructs the cutter with asin(unit.z), which loses a
    // small tilt near either pole. Use an exact quarter turn about Y to
    // keep the argument away from those endpoints.
    let [x, y, z] = unit;
    let trimmed = if z.abs() > x.abs() {
        solid
            .rotate(0., 90., 0.)
            .trim_by_plane([z, y, -x], offset)
            .rotate(0., -90., 0.)
    } else {
        solid.trim_by_plane(unit, offset)
    };
    bridge::output(trimmed, inputs, Some(group))
}

fn hull(_: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let mut count = 0;
    for (i, mesh) in inputs.iter().enumerate() {
        count += mesh.vertex_count();
        if count > i32::MAX as usize {
            return Err(format!("input {} exceeds the hull vertex limit", i + 1));
        }
        validate::scale(mesh).map_err(|e| format!("input {}: {e}", i + 1))?;
    }
    let solid = if inputs.len() == 1 {
        Manifold::hull_pts(inputs[0].positions())
    } else {
        let mut points = Vec::with_capacity(count);
        for mesh in inputs {
            points.extend_from_slice(mesh.positions());
        }
        Manifold::hull_pts(&points)
    };
    // A hull is built from points. It has no source polygons.
    bridge::output(solid, &[], None)
}
