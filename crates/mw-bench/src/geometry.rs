use crate::{
    Result,
    runner::Outputs,
    workload::{Job, Workload},
};
use mw_core::Store;
use mw_geom::{Mesh, Point};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::Path};

// Same relative tolerance as mw-subdiv's Blender fixtures.
pub const TOLERANCE: f64 = 5e-7;

#[derive(Serialize, Deserialize)]
pub struct Check {
    pub part: String,
    pub mw_counts: [usize; 2],
    pub blender_counts: [usize; 2],
    pub fraction: f64,
    pub frame_area_volume_match: Option<bool>,
}

impl Check {
    pub fn matches(&self, tolerance: f64) -> bool {
        // Only the Boolean frame may differ in flat tessellation.
        let faces = match self.frame_area_volume_match {
            Some(same) if self.part == "frame" => same,
            _ => self.mw_counts[1] == self.blender_counts[1],
        };
        self.mw_counts[0] == self.blender_counts[0] && faces && self.fraction <= tolerance
    }
}

fn squared(a: Point, b: Point) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

// In-place k-d tree. Split the widest axis to avoid repeatedly splitting
// through a whole coplanar wall. Short leaves use a linear scan.
const LEAF: usize = 12;
fn build(points: &mut [Point], axes: &mut [u8]) {
    if points.len() <= LEAF {
        return;
    }
    let (mut lo, mut hi) = (points[0], points[0]);
    for p in points.iter() {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let axis = (0..3)
        .max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b])))
        .unwrap();
    let mid = points.len() / 2;
    let (before, _, after) = points.select_nth_unstable_by(mid, |a, b| a[axis].total_cmp(&b[axis]));
    axes[mid] = axis as u8;
    build(before, &mut axes[..mid]);
    build(after, &mut axes[mid + 1..]);
}

fn nearest(query: Point, points: &[Point], axes: &[u8], mut best: f64) -> f64 {
    if points.len() <= LEAF {
        for &p in points {
            best = best.min(squared(query, p));
        }
        return best;
    }
    let mid = points.len() / 2;
    let axis = axes[mid] as usize;
    let diff = query[axis] - points[mid][axis];
    best = best.min(squared(query, points[mid]));
    let left = (&points[..mid], &axes[..mid]);
    let right = (&points[mid + 1..], &axes[mid + 1..]);
    let (near, far) = if diff < 0. {
        (left, right)
    } else {
        (right, left)
    };
    best = nearest(query, near.0, near.1, best);
    if diff * diff < best {
        best = nearest(query, far.0, far.1, best);
    }
    best
}

fn directed(a: &[Point], b: &mut [Point]) -> f64 {
    let mut axes = vec![0; b.len()];
    build(b, &mut axes);
    a.iter()
        .map(|&q| nearest(q, b, &axes, f64::INFINITY))
        .fold(0., f64::max)
}

fn compare(
    name: &str,
    mesh: &Mesh,
    mut other: Vec<Point>,
    faces: usize,
    walls: &Value,
) -> Result<Check> {
    if other.is_empty() || other.iter().flatten().any(|v| !v.is_finite()) {
        return Err("expected nonempty finite Blender positions".into());
    }
    let counts = [other.len(), faces];
    let frame_area_volume_match = if name == "frame" {
        let a = mesh.measure();
        let polygons: Vec<Vec<u32>> = serde_json::from_value(walls.clone())?;
        let b = Mesh::from_faces(other.clone(), &polygons)?.measure();
        Some(
            a.volume == Some(7368.)
                && b.volume == a.volume
                && a.surface_area == 3848.
                && b.surface_area == a.surface_area,
        )
    } else {
        None
    };
    let bounds = mesh.bounds();
    let diagonal = squared(bounds.min, bounds.max).sqrt();
    if diagonal == 0. {
        return Err("zero model diagonal".into());
    }
    let worst = directed(mesh.positions(), &mut other)
        .max(directed(&other, &mut mesh.positions().to_vec()));
    Ok(Check {
        part: name.to_owned(),
        mw_counts: [mesh.vertex_count(), mesh.face_count()],
        blender_counts: counts,
        fraction: worst.sqrt() / diagonal,
        frame_area_volume_match,
    })
}

pub fn check(
    job: &Job,
    store: &Store,
    outputs: &Outputs,
    dir: &Path,
    dump: &Value,
) -> Result<Vec<Check>> {
    let mut checks = vec![];
    for (name, &id) in outputs {
        let mesh = store.object::<Mesh>(id)?.ok_or("missing evaluated mesh")?;
        let [vertices, faces]: [usize; 2] = serde_json::from_value(dump[name].clone())?;
        let bytes = fs::read(dir.join(format!("{name}.xyz")))?;
        if bytes.len() != vertices * 12 {
            return Err("wrong Blender position buffer length".into());
        }
        let points = bytes
            .as_chunks::<12>()
            .0
            .iter()
            .map(|p| {
                std::array::from_fn(|i| {
                    f32::from_le_bytes(p[4 * i..4 * i + 4].try_into().unwrap()) as f64
                })
            })
            .collect();
        drop(bytes);
        checks.push(compare(name, &mesh, points, faces, &dump["walls"])?);
    }
    if job.name == Workload::Selective {
        for name in ["p1", "p2", "p3"] {
            if dump[name] != serde_json::json!([506, 504]) {
                return Err("expected level-zero cages for unselected Blender objects".into());
            }
        }
    }
    Ok(checks)
}

#[test]
fn asymmetric_open_mesh_uses_both_directions_and_counts() {
    let mesh =
        Mesh::from_faces(vec![[0.; 3], [3., 0., 0.], [0., 4., 0.]], &[vec![0, 1, 2]]).unwrap();
    let check = |points| compare("open", &mesh, points, 1, &Value::Null).unwrap();
    let mut points = mesh.positions().to_vec();
    points.reverse();
    let equal = check(points.clone());
    assert!(equal.matches(TOLERANCE));
    assert_eq!(equal.fraction, 0.);
    for p in &mut points {
        p[2] += 1.;
    }
    let shifted = check(points);
    assert_eq!(shifted.fraction, 0.2);
    assert!(!shifted.matches(TOLERANCE));
    let missing = check(vec![[0.; 3], [3., 0., 0.], [0.; 3]]);
    assert_eq!(missing.fraction, 0.8);
    assert!(!missing.matches(TOLERANCE));
    let mut extra = mesh.positions().to_vec();
    extra.push([0., 0., 10.]);
    let longer = check(extra);
    assert_eq!(longer.fraction, 2.);
    assert!(!longer.matches(TOLERANCE));
    let mut duplicates = mesh.positions().to_vec();
    duplicates.push([0.; 3]);
    assert!(!check(duplicates).matches(TOLERANCE));
}

#[test]
fn only_the_frame_may_differ_in_face_count() {
    let mut check = Check {
        part: "frame".into(),
        mw_counts: [8, 6],
        blender_counts: [8, 12],
        fraction: 0.,
        frame_area_volume_match: Some(true),
    };
    assert!(check.matches(TOLERANCE));
    check.part = "p0".into();
    assert!(!check.matches(TOLERANCE));
    check.part = "frame".into();
    check.frame_area_volume_match = None;
    assert!(!check.matches(TOLERANCE));
}

#[test]
fn tree_matches_exhaustive_search() {
    let mut points: Vec<Point> = (0..103)
        .map(|i| [(i % 12) as f64, (i / 12) as f64, (i % 7) as f64])
        .collect();
    let mut axes = vec![0; points.len()];
    build(&mut points, &mut axes);
    for i in 0..25 {
        let q = [i as f64 / 2., 2.75, 4.25];
        let expected = points
            .iter()
            .map(|&p| squared(p, q))
            .fold(f64::INFINITY, f64::min);
        assert_eq!(nearest(q, &points, &axes, f64::INFINITY), expected);
    }
}
