use crate::{Engine, Failure, Outcome};
use mw_core::{Id, Scene};
use mw_inspect::RayScene;
use mw_view::{Description, Pair};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, net::SocketAddr, time::Duration};

// Test the author's topology before GLB splits vertices for sharp normals.
// Separate shells can face different ways, even in the same part.
fn single_shell(mesh: &mw_geom::Mesh) -> bool {
    let edges = mesh.edge_topology();
    edges.is_closed() && edges.connected_shells().iter().all(|&id| id == 0)
}

impl Engine {
    pub(crate) fn review(
        &mut self,
        revision: Option<&str>,
        before: Option<&str>,
        address: Option<SocketAddr>,
        stop: bool,
    ) -> Outcome {
        let root = self.session.store().root().to_owned();
        if stop {
            if revision.is_some() || before.is_some() || address.is_some() {
                return Err("review stop takes no revision, before or address"
                    .to_owned()
                    .into());
            }
            return Ok(json!({"stopped":mw_view::stop(&root).map_err(|e|e.to_string())?}));
        }
        let revision =
            self.resolve(revision.ok_or_else(|| "review needs a revision or stop".to_owned())?)?;
        if self.session.store().revision(revision)?.parts.is_empty() {
            return Err(mw_view::EMPTY.to_owned().into());
        }
        let scene = self.session.reopen(revision)?;
        let earlier = before.map(|s| self.earlier_scene(s, &scene)).transpose()?;
        let before = earlier.as_ref().map(|(id, _)| *id);
        if Some(revision) == before {
            return Err("before must be a different revision".to_owned().into());
        }
        fs::create_dir_all(root.join("review")).map_err(|e| e.to_string())?;
        self.review_model(revision, &scene)?;
        if let Some((id, other)) = earlier {
            self.review_model(id, &other)?;
        }
        let executable = self
            .one_shot
            .as_deref()
            .expect("review dispatched to one-shot helper");
        let (url, pid) = mw_view::start(
            &root,
            executable,
            address.unwrap_or_else(|| ([127, 0, 0, 1], 0).into()),
            Pair { revision, before },
        )
        .map_err(|e| format!("starting review server: {e}"))?;
        Ok(
            json!({"revision":revision,"before":before,"url":url,"pid":pid,"units":scene.settings().units}),
        )
    }

    fn review_model(&mut self, id: Id, scene: &Scene) -> Result<(), Failure> {
        let root = self.session.store().root().to_owned();
        let units = &scene.settings().units;
        // The page undoes whatever scale the file states, so a label that GLB
        // export does not know is carried one to one.
        let options = mw_io::ExportOptions {
            meters_per_unit: Some(mw_io::meters_per_unit(units).unwrap_or(1.)),
            smooth_angle_degrees: Some(30.),
        };
        let (_, meshes) = self.write_glb(id, scene, &mw_view::model_path(&root, id), options)?;
        let model = Description {
            revision: id,
            units: units.clone(),
            parts: meshes
                .iter()
                .map(|(name, mesh)| {
                    let mw_geom::Bounds { min, max } = mesh.bounds();
                    mw_view::Part {
                        name: name.clone(),
                        single_shell: single_shell(mesh),
                        bounds: mw_view::Bounds { min, max },
                        size: std::array::from_fn(|i| max[i] - min[i]),
                    }
                })
                .collect(),
        };
        mw_view::describe(&root, &model).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(crate) fn pins(&mut self, revision: &str, wait_seconds: f64) -> Outcome {
        let wait = Duration::try_from_secs_f64(wait_seconds)
            .map_err(|_| "wait_seconds must be finite and nonnegative".to_owned())?;
        let (revision, scene) = self.scene(revision)?;
        let records = mw_view::records(self.session.store().root(), revision, wait)
            .map_err(|e| e.to_string())?;
        // Keep one surface index at a time. Use the original pin location even
        // if the part has moved or disappeared in the revision being reviewed.
        let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for pin in &records.pins {
            groups.entry(&pin.spot.part).or_default().push(pin);
        }
        let mut checked = BTreeMap::new();
        for (name, pins) in groups {
            if !scene.outputs().contains_key(name) {
                continue;
            }
            let mesh = self.session.evaluate(&scene, name)?;
            let surface = RayScene::build([(name.as_str(), mesh.as_ref())])?;
            for pin in pins {
                let hit = surface
                    .closest_point(pin.spot.point)?
                    .ok_or_else(|| format!("no surface on part '{name}'"))?;
                checked.insert(pin.number, (hit.point, hit.distance));
            }
        }
        let mut pins = Vec::new();
        let mut answers = Vec::new();
        for pin in &records.pins {
            if pin.revision == revision {
                let (nearest, distance) = checked
                    .get(&pin.number)
                    .ok_or_else(|| format!("missing part '{}'", pin.spot.part))?;
                let mut data = json!(pin);
                data["nearest"] = json!(nearest);
                data["distance"] = json!(distance);
                pins.push(data);
            }
        }
        for answer in records.answers {
            let mut data = json!(answer);
            data["distance"] = checked
                .get(&answer.pin)
                .map_or(Value::Null, |(_, d)| json!(d));
            data["missing"] = json!(!checked.contains_key(&answer.pin));
            answers.push(data);
        }
        Ok(
            json!({"revision":revision,"units":scene.settings().units,"pins":pins,"answers":answers}),
        )
    }
}

#[test]
fn only_one_consistently_wound_closed_shell_can_skip_hidden_faces() {
    use mw_geom::Mesh;

    let mut points = vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let mut faces = vec![vec![0, 2, 1], vec![0, 1, 3], vec![0, 3, 2], vec![1, 2, 3]];
    let check = |points: &[_], faces: &[_]| {
        single_shell(&Mesh::from_faces(points.to_vec(), faces).unwrap())
    };
    assert!(check(&points, &faces));
    assert!(!check(&points, &faces[..3]));
    faces[0].reverse();
    assert!(!check(&points, &faces));
    faces[0].reverse();
    points.extend([[3., 0., 0.], [4., 0., 0.], [3., 1., 0.], [3., 0., 1.]]);
    faces.extend([vec![4, 6, 5], vec![4, 5, 7], vec![4, 7, 6], vec![5, 6, 7]]);
    assert!(!check(&points, &faces));
}

#[test]
fn review_model_smooths_a_gentle_fold_and_keeps_a_right_angle() {
    let root = std::env::temp_dir().join(format!("mw-review-fold-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let mut engine = Engine::open(&root, crate::Options::default()).unwrap();
    // An open sheet. The first triangle meets the second along X and the third along Y.
    let script = "sheet=mesh vertices=[[0,0,0],[1,0,0],[0,1,0],[0,-1,0.25],[0,0,1]] \
                  faces=[[0,1,2],[1,0,3],[0,2,4]]\npart fold=sheet\n";
    let recipe = mw_lang::parse(script, engine.session.registry()).unwrap();
    let scene = engine.session.prepare(recipe).unwrap();
    let id = engine.session.save_revision(&scene, None).unwrap();
    fs::create_dir(root.join("review")).unwrap();
    // Publishing the model requires both in-memory and on-disk GLB verification.
    engine.review_model(id, &scene).unwrap();
    let bytes = fs::read(mw_view::model_path(&root, id)).unwrap();
    fs::remove_dir_all(root).unwrap();

    // Read the same interleaved GLB layout as the page, in triangle corner order.
    let word = |i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    let end = 20 + word(12);
    let doc: Value = serde_json::from_slice(&bytes[20..end]).unwrap();
    let view = |i: usize| end + 8 + doc["bufferViews"][i]["byteOffset"].as_u64().unwrap() as usize;
    let normal = |corner: usize| {
        let start = view(1) + 24 * word(view(0) + 4 * corner) + 12;
        [0, 4, 8].map(|offset| {
            let i = start + offset;
            f32::from_le_bytes(bytes[i..i + 4].try_into().unwrap())
        })
    };
    assert_eq!(normal(0), normal(4));
    assert_eq!(normal(1), normal(3));
    let [x, y, z] = normal(0);
    assert!(x == 0. && y > 0.9 && z < -0.1); // Between the faces in GLB's Y-up frame.
    assert_eq!(normal(2), [0., 1., 0.]);
    assert_eq!(normal(6), [1., 0., 0.]);
    assert_eq!(normal(7), [1., 0., 0.]);
}
