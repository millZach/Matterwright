use mw_geom::Point;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Workload {
    Idle,
    One,
    Four,
    Selective,
    Small,
}

impl Workload {
    pub fn parts(self) -> &'static [&'static str] {
        match self {
            Self::Idle => &[],
            Self::One | Self::Selective => &["p0"],
            Self::Four => &["p0", "p1", "p2", "p3"],
            Self::Small => &["frame", "grip", "plug"],
        }
    }

    pub fn edits(self, scale: f64) -> usize {
        match self {
            Self::Idle => 0,
            Self::Small => ((20. * scale) as usize).max(1),
            _ => 1,
        }
    }
}

pub const ALL: [Workload; 5] = [
    Workload::Idle,
    Workload::One,
    Workload::Four,
    Workload::Selective,
    Workload::Small,
];

#[derive(Serialize)]
pub struct Cage {
    vertices: Vec<Point>,
    faces: Vec<[u32; 4]>,
    cap: Vec<usize>,
    offset: Point,
}

fn cage() -> Cage {
    let mut vertices = vec![];
    let mut faces = vec![];
    let mut cap = vec![];
    let mut ids = BTreeMap::new();
    let dims = [6, 6, 18];
    // Cycle the axes so the positive face is always wound outwards.
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        for side in [0, dims[axis]] {
            for i in 0..dims[u] {
                for j in 0..dims[v] {
                    let mut face = [[0, 0], [1, 0], [1, 1], [0, 1]].map(|[du, dv]| {
                        let mut p = [0; 3];
                        p[axis] = side;
                        p[u] = i + du;
                        p[v] = j + dv;
                        *ids.entry(p).or_insert_with(|| {
                            vertices.push(std::array::from_fn(|a| f64::from(p[a] - dims[a] / 2)));
                            (vertices.len() - 1) as u32
                        })
                    });
                    if side == 0 {
                        face.reverse();
                    } else if axis == 2 {
                        cap.push(faces.len());
                    }
                    faces.push(face);
                }
            }
        }
    }
    Cage {
        vertices,
        faces,
        cap,
        offset: [0.5, -0.25, 0.75],
    }
}

pub struct Job {
    pub name: Workload,
    pub steps: usize,
    pub build: Value,
    pub scripts: Vec<String>,
}

impl Job {
    pub fn new(name: Workload, scale: f64) -> Self {
        let steps = name.edits(scale);
        if name == Workload::Idle {
            return Self {
                name,
                steps,
                build: Value::Null,
                scripts: vec![],
            };
        }
        if name == Workload::Small {
            let widths: Vec<_> = (0..=steps).map(|i| 8. + i as f64 / 8.).collect();
            let scripts = widths
                .iter()
                .map(|w| {
                    include_str!("../../../examples/gauge.mw")
                        .replace("size=[8,6,12]", &format!("size=[{w},6,12]"))
                })
                .collect();
            return Self {
                name,
                steps,
                build: json!({"widths":widths}),
                scripts,
            };
        }
        let cage = cage();
        let levels = ((5. * scale) as usize).max(1);
        let mut places = vec![[0, 0, 0]];
        if name != Workload::One {
            places.extend([[8, 0, 0], [0, 8, 0], [8, 8, 0]]);
        }
        let source = format!(
            "base=mesh vertices={} faces={}\ncap=select base group=\"cap\" face_ids=[{}]\n",
            json!(cage.vertices),
            json!(cage.faces),
            json!(cage.cap)
        );
        let scripts = [false, true].map(|edit| {
            let mut script = source.clone();
            if edit {
                script.push_str(&format!("moved=move_faces cap group=\"cap\" offset={}\n",json!(cage.offset)));
            }
            for (i, place) in places.iter().enumerate() {
                // Translate before refinement. Each full-detail mesh has its own node.
                let input = if i == 0 {
                    if edit { "moved".into() } else { "cap".into() }
                } else {
                    script.push_str(&format!("at{i}=translate base offset={}\n", json!(place)));
                    format!("at{i}")
                };
                script.push_str(&format!("mesh{i}=subdivide {input} levels={levels} limit_surface=true boundary=\"all\"\npart p{i}=mesh{i}\n"));
            }
            script
        });
        let build = json!({"cage":cage,"levels":levels,"places":places,"selective":name==Workload::Selective});
        Self {
            name,
            steps,
            build,
            scripts: scripts.into(),
        }
    }
}

#[test]
fn closed_box_with_a_named_top() {
    let c = cage();
    assert_eq!(
        (c.vertices.len(), c.faces.len(), c.cap.len()),
        (506, 504, 36)
    );
    assert_eq!(c.faces.len() * 4usize.pow(5), 516_096);
    let mesh = mw_geom::Mesh::from_faces(
        c.vertices,
        &c.faces.iter().map(|f| f.to_vec()).collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(mesh.edge_topology().is_closed());
    assert_eq!(mesh.bounds().min, [-3., -3., -9.]);
    assert_eq!(mesh.bounds().max, [3., 3., 9.]);
    assert_eq!(mesh.measure().volume, Some(648.));
    for i in c.cap {
        assert!(
            c.faces[i]
                .iter()
                .all(|&k| mesh.positions()[k as usize][2] == 9.)
        );
    }
    assert!(mesh.positions().contains(&[-3., 1., -7.]));
    assert!(!mesh.positions().contains(&[0.; 3]));
}
