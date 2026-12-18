use crate::{
    Mesh, Point, faces,
    math::{cross, dot},
    modify, net, primitives, sweep,
};
use mw_core::{Evaluate, Kind, Operation, Parameter, Params, Registry, Value};
use std::sync::Arc;

fn vector(name: &'static str, unit: &'static str, default: Point) -> Parameter {
    Parameter {
        name,
        kind: Kind::Vec3,
        unit,
        default: Some(Value::Vec3(default)),
    }
}

fn number(name: &'static str, unit: &'static str, default: f64) -> Parameter {
    Parameter {
        name,
        kind: Kind::Float,
        unit,
        default: Some(Value::Float(default)),
    }
}

fn integer(name: &'static str, default: i64) -> Parameter {
    Parameter {
        name,
        kind: Kind::Integer,
        unit: "",
        default: Some(Value::Integer(default)),
    }
}

fn switch(name: &'static str, default: bool) -> Parameter {
    Parameter {
        name,
        kind: Kind::Boolean,
        unit: "",
        default: Some(Value::Boolean(default)),
    }
}

fn points(name: &'static str) -> Parameter {
    Parameter {
        name,
        kind: Kind::Points,
        unit: "scene",
        default: None,
    }
}

fn text(name: &'static str, default: Option<&str>) -> Parameter {
    Parameter {
        name,
        kind: Kind::Text,
        unit: "",
        default: default.map(|s| Value::Text(s.into())),
    }
}

fn optional_points(name: &'static str) -> Parameter {
    Parameter {
        default: Some(Value::Points(vec![])),
        ..points(name)
    }
}

fn primitive(
    name: &'static str,
    version: u32,
    description: &'static str,
    params: Vec<Parameter>,
    evaluate: Evaluate<Mesh>,
) -> Operation<Mesh> {
    Operation {
        name,
        description,
        params,
        evaluate,
        version,
        inputs: &[],
        repeat_last: false,
        output: "mesh",
    }
}

fn modifier(
    name: &'static str,
    version: u32,
    description: &'static str,
    params: Vec<Parameter>,
    evaluate: Evaluate<Mesh>,
) -> Operation<Mesh> {
    Operation {
        inputs: &["mesh"],
        ..primitive(name, version, description, params, evaluate)
    }
}

/// Add the geometry operations to the host's common registry.
pub fn register(registry: &mut Registry<Mesh>) -> Result<(), String> {
    registry.register(Operation {
        name: "box",
        description: "Make a centered box with positive side lengths.",
        version: 2,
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
    registry.register(primitive(
        "net",
        1,
        "Rows of columns points make quads, normal = column x row; closed wraps rings. start/end: open, flat (closed) or point (pole). points: start pole, rows, end pole, extras if rows>0; faces adds polygons.",
        vec![
            points("points"),
            Parameter {
                name: "columns",
                kind: Kind::Integer,
                unit: "",
                default: None,
            },
            switch("closed", false),
            text("start", Some("open")),
            text("end", Some("open")),
            integer("rows", 0),
            Parameter {
                name: "faces",
                kind: Kind::Faces,
                unit: "",
                default: Some(Value::Faces(vec![])),
            },
        ],
        net::net,
    ))?;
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
    })?;
    let segments = || integer("segments", 32);
    let height = || number("height", "scene", 1.);
    registry.register(primitive(
        "cylinder",
        2,
        "Center a cylinder, frustum or cone on Z.",
        vec![
            number("bottom_radius", "scene", 1.),
            number("top_radius", "scene", 1.),
            height(),
            segments(),
            switch("caps", true),
        ],
        primitives::cylinder,
    ))?;
    registry.register(primitive(
        "sphere",
        3,
        "Make a sphere with quad bands and triangular poles.",
        vec![
            number("radius", "scene", 1.),
            segments(),
            integer("rings", 16),
        ],
        primitives::sphere,
    ))?;
    registry.register(primitive(
        "torus",
        3,
        "Turn a circular section about Z.",
        vec![
            number("major_radius", "scene", 1.),
            number("minor_radius", "scene", 0.25),
            integer("major_segments", 32),
            integer("minor_segments", 12),
        ],
        primitives::torus,
    ))?;
    registry.register(primitive(
        "grid",
        2,
        "Make a centered XY sheet facing +Z.",
        vec![
            number("width", "scene", 1.),
            number("depth", "scene", 1.),
            integer("x_divisions", 1),
            integer("y_divisions", 1),
        ],
        primitives::grid,
    ))?;
    registry.register(primitive(
        "extrude",
        2,
        "Push a closed XY profile along +Z and cap both ends.",
        vec![points("profile"), height()],
        sweep::extrude,
    ))?;
    registry.register(primitive(
        "revolve",
        3,
        "Turn an XZ profile (x >= 0) about Z. Close the profile for end caps on partial turns.",
        vec![
            points("profile"),
            switch("closed", false),
            number("angle", "deg", 360.),
            segments(),
        ],
        primitives::revolve,
    ))?;
    registry.register(primitive(
        "sweep",
        3,
        "Carry a closed XY profile along an open or closed XYZ path.",
        vec![
            points("profile"),
            points("path"),
            switch("closed", false),
            number("end_scale", "", 1.),
        ],
        sweep::sweep,
    ))?;
    registry.register(Operation {
        repeat_last: true,
        ..modifier(
            "join",
            1,
            "Append meshes in order without welding or cutting.",
            vec![],
            modify::join,
        )
    })?;
    registry.register(modifier(
        "mirror",
        5,
        "Reflect across an origin plane. Keeping the original welds the seam.",
        vec![
            vector("normal", "", [1., 0., 0.]),
            switch("keep_original", false),
            number("tolerance", "scene", 1e-6),
        ],
        modify::mirror,
    ))?;
    registry.register(modifier(
        "repeat",
        3,
        "Step copies by rotation and offset, counting the original.",
        vec![
            integer("count", 2),
            vector("offset", "scene", [0.; 3]),
            vector("axis", "", [0., 0., 1.]),
            number("angle", "deg", 0.),
        ],
        modify::repeat,
    ))?;
    registry.register(modifier(
        "weld",
        4,
        "Merge vertices closer than the given distance and keep surviving face loops.",
        vec![number("distance", "scene", 1e-6)],
        modify::weld,
    ))?;
    registry.register(modifier(
        "flip",
        1,
        "Reverse every polygon's winding.",
        vec![],
        modify::flip,
    ))?;
    registry.register(modifier(
        "triangulate",
        2,
        "Split simple polygons into triangles with the same winding.",
        vec![],
        modify::triangulate,
    ))?;
    let group = || text("group", None);
    let distance = || Parameter {
        name: "distance",
        kind: Kind::Float,
        unit: "scene",
        default: None,
    };
    registry.register(modifier(
        "select",
        1,
        "Name faces filtered by groups, normal cone, centroid bounds and zero-based IDs.",
        vec![
            group(),
            text("from", Some("")),
            text("subtract", Some("")),
            vector("normal", "", [0.; 3]),
            number("angle", "deg", 0.),
            optional_points("bounds"),
            Parameter {
                name: "face_ids",
                kind: Kind::Faces,
                unit: "",
                default: Some(Value::Faces(vec![])),
            },
        ],
        faces::select,
    ))?;
    registry.register(modifier(
        "extrude_faces",
        1,
        "Offset a region or individual faces along normals and name the walls.",
        vec![
            group(),
            distance(),
            switch("individual", false),
            text("walls", Some("walls")),
        ],
        faces::extrude,
    ))?;
    registry.register(modifier(
        "inset_faces",
        1,
        "Offset the region boundary inward and name the rim.",
        vec![group(), distance(), text("rim", Some("rim"))],
        faces::inset,
    ))?;
    registry.register(modifier(
        "move_faces",
        1,
        "Scale and rotate shared vertices about the group centroid or one pivot, then translate.",
        vec![
            group(),
            vector("offset", "scene", [0.; 3]),
            vector("factors", "", [1.; 3]),
            vector("axis", "", [0., 0., 1.]),
            number("angle", "deg", 0.),
            optional_points("pivot"),
        ],
        faces::move_faces,
    ))?;
    registry.register(modifier(
        "delete_faces",
        1,
        "Remove grouped faces and unused vertices, leaving openings.",
        vec![group()],
        faces::delete,
    ))?;
    registry.register(modifier(
        "crease",
        1,
        "Set edge sharpness (zero clears) in boundary, all or angle mode.",
        vec![
            group(),
            text("mode", Some("boundary")),
            number("angle", "deg", 30.),
            number("sharpness", "", 1.),
        ],
        faces::crease,
    ))
}

fn make_box(mut params: Params, _: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let [x, y, z] = params.take_vec3("size")?.map(|v| v * 0.5);
    if x <= 0. || y <= 0. || z <= 0. {
        return Err("size must have three positive lengths".into());
    }
    Mesh::new(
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
        vec![
            0, 3, 2, 1, 4, 5, 6, 7, 0, 1, 5, 4, 1, 2, 6, 5, 2, 3, 7, 6, 3, 0, 4, 7,
        ],
        vec![0, 4, 8, 12, 16, 20, 24],
        ["z_min", "z_max", "y_min", "x_max", "y_max", "x_min"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| (name.into(), vec![i as u32]))
            .collect(),
        vec![],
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
