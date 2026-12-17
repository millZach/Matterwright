use crate::{group_faces, math::*, samples, spatial::Surface};
use mw_geom::{Bounds, FaceGroups, Mesh, Point};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Region {
    Group { name: String },
    Box { min: Point, max: Point },
}

#[derive(Debug, Serialize)]
pub struct SurfaceDistance {
    pub maximum: f64,
    pub mean: f64,
    pub samples: usize,
    pub points: [Point; 2],
}
#[derive(Debug, Serialize)]
pub struct Comparison {
    pub unchanged: bool,
    pub forward: Option<SurfaceDistance>,
    pub reverse: Option<SurfaceDistance>,
    pub before_bounds: Option<Bounds>,
    pub after_bounds: Option<Bounds>,
    /// Deltas of the minimum and maximum corners, respectively.
    pub bounds_change: Option<[Point; 2]>,
    pub changed_groups: Vec<String>,
}

fn distances(
    from: &Surface<'_>,
    to: &Surface<'_>,
    count: usize,
) -> Result<SurfaceDistance, String> {
    let mut maximum = -1.;
    let mut sum = 0.;
    let mut points = [[0.; 3]; 2];
    samples(from, count, true, |p, _| {
        let q = to.closest(p).0;
        let d = length(sub(p, q));
        if d > maximum {
            maximum = d;
            points = [p, q];
        }
        sum += d;
        Ok(())
    })?;
    Ok(SurfaceDistance {
        maximum,
        mean: sum / count as f64,
        samples: count,
        points,
    })
}

fn same_face(a: &Mesh, x: &[u32], b: &Mesh, y: &[u32], cyclic: bool) -> bool {
    let p = |i: u32| a.positions()[i as usize];
    let q = |i: u32| b.positions()[i as usize];
    // Clipping may change which corner comes first. Keep winding and
    // compare the entire boundary, independent of the distance samples.
    let start = if cyclic {
        y.iter().position(|&i| q(i) == p(x[0])).unwrap_or(0)
    } else {
        0
    };
    x.len() == y.len()
        && x.iter()
            .enumerate()
            .all(|(k, &i)| p(i) == q(y[(k + start) % y.len()]))
}

fn same_group(a: &Mesh, b: &Mesh, name: &str, cyclic: bool) -> bool {
    let (Some(x), Some(y)) = (a.face_groups().get(name), b.face_groups().get(name)) else {
        return false;
    };
    x.len() == y.len()
        && x.iter()
            .zip(y)
            .all(|(&i, &j)| same_face(a, polygon(a, i), b, polygon(b, j), cyclic))
}

pub fn compare(
    before: &Mesh,
    after: &Mesh,
    region: Option<&Region>,
    count: usize,
) -> Result<Comparison, String> {
    let a = select(before, region, false)?;
    let b = select(after, region, false)?;
    let (a, b) = (a.mesh(), b.mesh());
    if a.is_none() && b.is_none() {
        return Err("region contains no surface in either version".into());
    }
    let cyclic = matches!(region, Some(Region::Box { .. }));
    let selected_bounds = |mesh: &Mesh| {
        if region.is_some() {
            bounds(mesh.indices().iter().map(|&i| mesh.positions()[i as usize]))
        } else {
            Some(mesh.bounds())
        }
    };
    let before_bounds = a.and_then(selected_bounds);
    let after_bounds = b.and_then(selected_bounds);
    let bounds_change = match (&before_bounds, &after_bounds) {
        (Some(a), Some(b)) => Some([validate(sub(b.min, a.min))?, validate(sub(b.max, a.max))?]),
        _ => None,
    };
    let mut changed_groups = Vec::new();
    let mut forward = None;
    let mut reverse = None;
    let mut unchanged = a == b;
    if !unchanged {
        let names = [a, b]
            .into_iter()
            .flatten()
            .flat_map(|m| m.face_groups())
            .filter(|(_, ids)| region.is_none() || !ids.is_empty())
            .map(|(name, _)| name)
            .collect::<BTreeSet<_>>();
        for name in names {
            if !matches!((a,b),(Some(x),Some(y)) if same_group(x,y,name,cyclic)) {
                changed_groups.push(name.clone());
            }
        }
        if let (Some(a), Some(b)) = (a, b)
            && a.face_count() > 0
            && b.face_count() > 0
        {
            unchanged = region.is_some()
                && changed_groups.is_empty()
                && a.face_count() == b.face_count()
                && a.faces()
                    .zip(b.faces())
                    .all(|(x, y)| same_face(a, x, b, y, cyclic));
            if !unchanged {
                // A cut through a concavity can leave several islands joined
                // by a doubled boundary segment. Use the original triangles
                // for distances when the clipped walk isn't a simple polygon.
                let mut fallback_a = Selection::Empty;
                let mut fallback_b = Selection::Empty;
                let a = distance_surface(a, before, region, &mut fallback_a)?;
                let b = distance_surface(b, after, region, &mut fallback_b)?;
                forward = Some(distances(&a, &b, count)?);
                reverse = Some(distances(&b, &a, count)?);
            }
        }
    }
    Ok(Comparison {
        unchanged,
        forward,
        reverse,
        before_bounds,
        after_bounds,
        bounds_change,
        changed_groups,
    })
}

enum Selection<'a> {
    Whole(&'a Mesh),
    Part(Mesh),
    Empty,
}

impl Selection<'_> {
    fn mesh(&self) -> Option<&Mesh> {
        match self {
            Self::Whole(mesh) => Some(mesh),
            Self::Part(mesh) => Some(mesh),
            Self::Empty => None,
        }
    }
}

fn distance_surface<'a>(
    selected: &'a Mesh,
    original: &'a Mesh,
    region: Option<&Region>,
    fallback: &'a mut Selection<'a>,
) -> Result<Surface<'a>, String> {
    match Surface::new(selected) {
        Err(_) if matches!(region, Some(Region::Box { .. })) => {
            *fallback = select(original, region, true)?;
            Surface::new(fallback.mesh().ok_or("no surface after clipping")?)
        }
        result => result,
    }
}

fn select<'a>(
    mesh: &'a Mesh,
    region: Option<&Region>,
    split: bool,
) -> Result<Selection<'a>, String> {
    let Some(region) = region else {
        return Ok(Selection::Whole(mesh));
    };
    let point = |i: u32| mesh.positions()[i as usize];
    let inside = |i| match region {
        Region::Group { .. } => true,
        Region::Box { min, max } => (0..3).all(|k| (min[k]..=max[k]).contains(&point(i)[k])),
    };
    let mut selected = Vec::new();
    match region {
        Region::Group { name } => {
            let ids = group_faces(mesh, name)?;
            if ids.is_empty() {
                return Ok(Selection::Empty);
            }
            if ids.iter().copied().eq(0..mesh.face_count() as u32) {
                return Ok(Selection::Whole(mesh));
            }
            selected.resize(mesh.face_count(), false);
            for &i in ids {
                selected[i as usize] = true;
            }
        }
        Region::Box { min, max } => {
            validate(*min)?;
            validate(*max)?;
            if (0..3).any(|k| min[k] > max[k]) {
                return Err("box minimum exceeds maximum".into());
            }
            if mesh.face_count() == 0 {
                return Ok(Selection::Empty);
            }
            if mesh.indices().iter().copied().all(inside) {
                return Ok(Selection::Whole(mesh));
            }
        }
    }
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let mut offsets = vec![0];
    let mut remap = vec![u32::MAX; mesh.vertex_count()];
    let mut starts = vec![0; mesh.face_count() + 1];
    let mut add_face = |id: usize, ids: &[u32], cut: Option<Vec<Point>>| -> Result<(), String> {
        let mut vertex = |p: Point, source: Option<u32>| {
            let next = positions.len() as u32;
            if let Some(i) = source {
                let slot = &mut remap[i as usize];
                if *slot != u32::MAX {
                    return *slot;
                }
                *slot = next;
            }
            positions.push(p);
            next
        };
        if let Some(patch) = cut {
            if patch.len() < 3
                || patch[1..]
                    .windows(2)
                    .all(|p| normal([patch[0], p[0], p[1]]) == [0.; 3])
            {
                return Ok(());
            }
            for p in patch {
                let source = ids.iter().copied().find(|&i| point(i) == p);
                indices.push(vertex(p, source));
            }
        } else {
            indices.extend(ids.iter().map(|&i| vertex(point(i), Some(i))));
        }
        offsets.push(u32::try_from(indices.len()).map_err(|_| "too many selected corners")?);
        starts[id + 1] += 1;
        Ok(())
    };
    match region {
        Region::Group { .. } => {
            for (id, ids) in mesh.faces().enumerate() {
                if selected[id] {
                    add_face(id, ids, None)?;
                }
            }
        }
        Region::Box { min, max } => {
            let triangles = mesh.triangulate()?;
            for tris in triangles.chunk_by(|a, b| a.face == b.face) {
                let id = tris[0].face;
                let ids = polygon(mesh, id);
                if ids.iter().copied().all(inside) {
                    add_face(id as usize, ids, None)?;
                    continue;
                }
                let points: Vec<_> = ids.iter().copied().map(point).collect();
                let n = normal(tris[0].indices.map(point));
                // Clip the authored boundary before introducing diagonals.
                // Warped faces instead depend on the triangulated surface.
                if !split && points.iter().all(|&p| dot(sub(p, points[0]), n) == 0.) {
                    add_face(id as usize, ids, Some(clip(points, *min, *max)?))?;
                } else {
                    for t in tris {
                        let patch = clip(t.indices.map(point).to_vec(), *min, *max)?;
                        add_face(id as usize, &t.indices, Some(patch))?;
                    }
                }
            }
        }
    }
    if positions.is_empty() {
        return Ok(Selection::Empty);
    }
    for i in 1..starts.len() {
        starts[i] += starts[i - 1];
    }
    let mut groups = FaceGroups::new();
    for (name, ids) in mesh.face_groups() {
        let faces: Vec<u32> = ids
            .iter()
            .flat_map(|&id| starts[id as usize]..starts[id as usize + 1])
            .collect();
        if !faces.is_empty() {
            groups.insert(name.clone(), faces);
        }
    }
    Mesh::new(positions, indices, offsets, groups, vec![]).map(Selection::Part)
}

pub(crate) fn clip(mut input: Vec<Point>, min: Point, max: Point) -> Result<Vec<Point>, String> {
    let mut output = Vec::new();
    for k in 0..3 {
        for (side, sign) in [(min[k], 1.), (max[k], -1.)] {
            for (&a, &b) in input.iter().zip(input.iter().cycle().skip(1)) {
                let da = sign * (a[k] - side);
                let db = sign * (b[k] - side);
                if da >= 0. {
                    output.push(a);
                }
                if (da < 0. && db > 0.) || (da > 0. && db < 0.) {
                    let mut p = add(a, mul(sub(b, a), da / finite(da - db)?));
                    p[k] = side;
                    output.push(validate(p)?);
                }
            }
            std::mem::swap(&mut input, &mut output);
            output.clear();
            if input.len() < 3 {
                return Ok(vec![]);
            }
        }
    }
    Ok(input)
}

#[test]
fn enclosed_selection_borrows_and_partial_selection_shares_vertices() {
    let mesh = Mesh::from_faces(
        vec![
            [0.; 3],
            [1., 0., 0.],
            [0., 1., 0.],
            [1., 1., 0.],
            [2., 0., 0.],
            [9.; 3],
        ],
        &[vec![0, 1, 2], vec![1, 3, 2], vec![1, 4, 3]],
    )
    .unwrap();
    let region = |x| Region::Box {
        min: [-1.; 3],
        max: [x, 1., 1.],
    };
    let whole = select(&mesh, Some(&region(2.)), false).unwrap();
    assert!(std::ptr::eq(whole.mesh().unwrap(), &mesh));
    let partial = select(&mesh, Some(&region(1.5)), false).unwrap();
    let cut = partial.mesh().unwrap();
    assert_eq!(cut.face_count(), 3);
    assert_eq!(cut.vertex_count(), 6); // four shared originals and two cuts
    let revised = Mesh::new(
        mesh.positions()[..5].to_vec(),
        mesh.indices().to_vec(),
        mesh.face_offsets().to_vec(),
        FaceGroups::new(),
        vec![mw_geom::Crease {
            edge: [0, 1],
            sharpness: 1.,
        }],
    )
    .unwrap();
    let c = compare(&mesh, &revised, Some(&region(2.)), 0).unwrap();
    assert!(c.unchanged);
    assert_eq!(c.before_bounds.unwrap().max, [2., 1., 0.]);
}
