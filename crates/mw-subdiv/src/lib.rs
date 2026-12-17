//! Catmull-Clark subdivision of polygon cages using OpenSubdiv on the CPU.
#[cfg(test)]
mod fixtures;
mod grid;
mod native;
#[cfg(test)]
mod tests;

use mw_core::{Kind, Operation, Parameter, Params, Registry, Value};
use mw_geom::Mesh;
use std::sync::Arc;

/// Register the single-input subdivision operation in a mesh host.
pub fn register(registry: &mut Registry<Mesh>) -> Result<(), String> {
    registry.register(Operation {
        name: "subdivide",
        description: "Refine a polygon cage with Catmull-Clark. Boundary accepts all or preserve_corners.",
        version: 2,
        params: vec![
            Parameter {
                name: "levels",
                kind: Kind::Integer,
                unit: "",
                default: Some(Value::Integer(1)),
            },
            Parameter {
                name: "boundary",
                kind: Kind::Text,
                unit: "",
                default: Some(Value::Text("all".into())),
            },
            Parameter {
                name: "limit_surface",
                kind: Kind::Boolean,
                unit: "",
                default: Some(Value::Boolean(true)),
            },
        ],
        inputs: &["mesh"],
        repeat_last: false,
        output: "mesh",
        evaluate,
    })
}

fn evaluate(mut params: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    subdivide(
        &inputs[0],
        params.take_integer("levels")?,
        &params.take_text("boundary")?,
        params.take_boolean("limit_surface")?,
    )
}

fn subdivide(mesh: &Mesh, levels: i64, boundary: &str, limit: bool) -> Result<Mesh, String> {
    if !(1..=10).contains(&levels) {
        return Err("levels must be an integer in 1..=10".into());
    }
    let corners = match boundary {
        "all" => false,
        "preserve_corners" => true,
        _ => return Err("boundary must be all or preserve_corners".into()),
    };
    let mut grid = grid::build(mesh, levels as u32)?;
    native::evaluate(
        mesh,
        levels as u32,
        corners,
        limit,
        grid.tags,
        &mut grid.samples,
    )?;
    let offsets = (0..=grid.indices.len() as u32).step_by(4).collect();
    Mesh::new(
        grid.samples,
        grid.indices,
        offsets,
        grid.groups,
        grid.creases,
    )
}
