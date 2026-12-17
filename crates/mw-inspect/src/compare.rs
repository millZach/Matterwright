use crate::{group_faces, math::*, samples, spatial::Surface};
use mw_geom::{Bounds, FaceGroups, Mesh, Point};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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

fn same_group(a: &Mesh, b: &Mesh, name: &str) -> bool {
    let (Some(x), Some(y)) = (a.face_groups().get(name), b.face_groups().get(name)) else {
        return false;
    };
    x.len() == y.len()
        && x.iter().zip(y).all(|(&i, &j)| {
            polygon(a, i)
                .iter()
                .map(|&k| a.positions()[k as usize])
                .eq(polygon(b, j).iter().map(|&k| b.positions()[k as usize]))
        })
}

pub fn compare(
    before: &Mesh,
    after: &Mesh,
    region: Option<&Region>,
    count: usize,
) -> Result<Comparison, String> {
    let a = region.map(|r| select(before, r)).transpose()?;
    let b = region.map(|r| select(after, r)).transpose()?;
    let a = a.as_ref().map_or(Some(before), Option::as_ref);
    let b = b.as_ref().map_or(Some(after), Option::as_ref);
    if a.is_none() && b.is_none() {
        return Err("region contains no surface in either version".into());
    }
    let unchanged = a == b;
    let before_bounds = a.map(Mesh::bounds);
    let after_bounds = b.map(Mesh::bounds);
    let bounds_change = match (&before_bounds, &after_bounds) {
        (Some(a), Some(b)) => Some([validate(sub(b.min, a.min))?, validate(sub(b.max, a.max))?]),
        _ => None,
    };
    let mut changed_groups = Vec::new();
    let mut forward = None;
    let mut reverse = None;
    if !unchanged {
        let names = [a, b]
            .into_iter()
            .flatten()
            .flat_map(|m| m.face_groups().keys())
            .collect::<BTreeSet<_>>();
        for name in names {
            if !matches!((a,b),(Some(x),Some(y)) if same_group(x,y,name)) {
                changed_groups.push(name.clone());
            }
        }
        if let (Some(a), Some(b)) = (a, b)
            && a.face_count() > 0
            && b.face_count() > 0
        {
            let a = Surface::new(a)?;
            let b = Surface::new(b)?;
            forward = Some(distances(&a, &b, count)?);
            reverse = Some(distances(&b, &a, count)?);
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

fn select(mesh: &Mesh, region: &Region) -> Result<Option<Mesh>, String> {
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let mut offsets = vec![0];
    let mut groups = FaceGroups::new();
    match region {
        Region::Group { name } => {
            let mut remap = BTreeMap::new();
            for &id in group_faces(mesh, name)? {
                for &i in polygon(mesh, id) {
                    indices.push(*remap.entry(i).or_insert_with(|| {
                        positions.push(mesh.positions()[i as usize]);
                        (positions.len() - 1) as u32
                    }));
                }
                offsets
                    .push(u32::try_from(indices.len()).map_err(|_| "group has too many corners")?);
            }
            groups.insert(name.clone(), (0..offsets.len() as u32 - 1).collect());
        }
        Region::Box { min, max } => {
            validate(*min)?;
            validate(*max)?;
            if (0..3).any(|k| min[k] > max[k]) {
                return Err("box minimum exceeds maximum".into());
            }
            let mut starts = vec![0; mesh.face_count() + 1];
            for t in mesh.triangulate()? {
                let tri = t.indices.map(|i| mesh.positions()[i as usize]);
                let clipped = clip(tri, *min, *max)?;
                if clipped.len() < 3 {
                    continue;
                }
                for pair in clipped[1..].windows(2) {
                    let face = [clipped[0], pair[0], pair[1]];
                    if normal(face) == [0.; 3] {
                        continue;
                    }
                    let first =
                        u32::try_from(positions.len()).map_err(|_| "too many clipped vertices")?;
                    let end = first.checked_add(3).ok_or("too many clipped vertices")?;
                    positions.extend(face);
                    indices.extend(first..end);
                    offsets.push(end);
                    starts[t.face as usize + 1] += 1;
                }
            }
            for i in 1..starts.len() {
                starts[i] += starts[i - 1];
            }
            for (name, ids) in mesh.face_groups() {
                let faces: Vec<u32> = ids
                    .iter()
                    .flat_map(|&id| starts[id as usize]..starts[id as usize + 1])
                    .collect();
                if !faces.is_empty() {
                    groups.insert(name.clone(), faces);
                }
            }
        }
    }
    if positions.is_empty() {
        return Ok(None);
    }
    Mesh::new(positions, indices, offsets, groups, vec![]).map(Some)
}

// Clip against each slab, retaining triangles crossing a region even when
// all of their original vertices lie outside it.
pub(crate) fn clip(tri: Tri, min: Point, max: Point) -> Result<Vec<Point>, String> {
    let mut input = tri.to_vec();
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
