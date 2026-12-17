use crate::{
    Mesh, Point,
    measure::{cross, dot},
};
use mw_core::{Kind, Operation, Parameter, Params, Registry, Value};
use std::sync::Arc;

fn vector(name: &'static str, unit: &'static str, default: Point) -> Parameter {
    Parameter {
        name,
        kind: Kind::Vec3,
        unit,
        default: Some(Value::Vec3(default)),
    }
}

/// Add the geometry operations to the host's common registry.
pub fn register(registry: &mut Registry<Mesh>) -> Result<(), String> {
    registry.register(Operation {
        name: "box",
        description: "Make a centered box with positive side lengths.",
        version: 1,
        params: vec![vector("size", "scene", [1.; 3])],
        inputs: &[],
        repeat_last: false,
        output: "mesh",
        evaluate: make_box,
    })?;
    registry.register(Operation {
        name: "mesh",
        description: "Make polygons from vertices and zero-based face indices.",
        version: 1,
        params: vec![
            Parameter {
                name: "vertices",
                kind: Kind::Points,
                unit: "scene",
                default: None,
            },
            Parameter {
                name: "faces",
                kind: Kind::Faces,
                unit: "",
                default: None,
            },
        ],
        inputs: &[],
        repeat_last: false,
        output: "mesh",
        evaluate: raw_mesh,
    })?;
    registry.register(Operation {
        name: "translate",
        description: "Move a mesh by an XYZ offset.",
        version: 1,
        params: vec![vector("offset", "scene", [0.; 3])],
        inputs: &["mesh"],
        repeat_last: false,
        output: "mesh",
        evaluate: translate,
    })?;
    registry.register(Operation {
        name: "rotate",
        description: "Rotate about an axis through the origin by the right-hand rule.",
        version: 2,
        params: vec![
            vector("axis", "", [0., 0., 1.]),
            Parameter {
                name: "angle",
                kind: Kind::Float,
                unit: "deg",
                default: Some(Value::Float(0.)),
            },
        ],
        inputs: &["mesh"],
        repeat_last: false,
        output: "mesh",
        evaluate: rotate,
    })?;
    registry.register(Operation {
        name: "scale",
        description: "Scale along XYZ about the origin.",
        version: 1,
        params: vec![vector("factors", "", [1.; 3])],
        inputs: &["mesh"],
        repeat_last: false,
        output: "mesh",
        evaluate: scale,
    })
}

fn make_box(mut params: Params, _: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let [x, y, z] = params.take_vec3("size")?.map(|v| v * 0.5);
    if x <= 0. || y <= 0. || z <= 0. {
        return Err("size must have three positive lengths".into());
    }
    Mesh::from_faces(
        vec![
            [-x, -y, -z],
            [x, -y, -z],
            [x, y, -z],
            [-x, y, -z],
            [-x, -y, z],
            [x, -y, z],
            [x, y, z],
            [-x, y, z],
        ],
        &[
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![1, 2, 6, 5],
            vec![2, 3, 7, 6],
            vec![3, 0, 4, 7],
        ],
    )
}

fn raw_mesh(mut params: Params, _: &[Arc<Mesh>]) -> Result<Mesh, String> {
    Mesh::from_faces(
        params.take_points("vertices")?,
        &params.take_faces("faces")?,
    )
}

fn translate(mut params: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let d = params.take_vec3("offset")?;
    inputs[0].transform(|p| std::array::from_fn(|i| p[i] + d[i]))
}

fn scale(mut params: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let factors = params.take_vec3("factors")?;
    inputs[0].transform(|p| std::array::from_fn(|i| p[i] * factors[i]))
}

fn rotate(mut params: Params, inputs: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let axis = params.take_vec3("axis")?;
    let largest = axis.into_iter().map(f64::abs).fold(0., f64::max);
    if largest == 0. || !largest.is_finite() {
        return Err("axis must have finite, nonzero length".into());
    }
    let axis = axis.map(|x| x / largest);
    let length = axis[0].hypot(axis[1]).hypot(axis[2]);
    let unit = axis.map(|x| x / length);
    let angle = params.take_float("angle")?;
    let (sin, cos) = (angle % 360.).to_radians().sin_cos();
    inputs[0].transform(|p| {
        let tangent = cross(unit, p);
        let parallel = dot(unit, p) * (1. - cos);
        std::array::from_fn(|i| cos * p[i] + sin * tangent[i] + parallel * unit[i])
    })
}
