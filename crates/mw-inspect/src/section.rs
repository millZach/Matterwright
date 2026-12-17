use crate::{Plane, math::*};
use mw_geom::{Mesh, Point};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

type Key = [u32; 2];
type Segment = [Key; 2];

#[derive(Debug, Serialize)]
pub struct Bounds2 {
    pub min: [f64; 2],
    pub max: [f64; 2],
}
#[derive(Debug, Serialize)]
pub struct Contour {
    pub points: Vec<Point>,
    pub closed: bool,
    pub area: Option<f64>,
    pub perimeter: f64,
    pub bounds: Bounds2,
}
#[derive(Debug, Serialize)]
pub struct Section {
    pub plane: Plane,
    pub axes: [Point; 2],
    pub loops: Vec<Contour>,
    pub area: Option<f64>,
    pub perimeter: f64,
    pub bounds: Option<Bounds2>,
}

fn ordered<T: Ord>(a: T, b: T) -> [T; 2] {
    if a < b { [a, b] } else { [b, a] }
}

/// Endpoints are identified by the original vertex or crossed edge, never
/// by proximity. Two authored shells may occupy the same coordinates.
pub fn section(mesh: &Mesh, plane: Plane) -> Result<Section, String> {
    let plane = plane.normalized()?;
    let mut axis = [0.; 3];
    let k = (0..3)
        .min_by(|&i, &j| plane.normal[i].abs().total_cmp(&plane.normal[j].abs()))
        .unwrap();
    axis[k] = 1.;
    let u = unit(sub(axis, mul(plane.normal, plane.normal[k])))?;
    let axes = [u, cross(plane.normal, u)];
    let mut segments = BTreeSet::<Segment>::new();
    let mut flat = BTreeMap::<Segment, usize>::new();
    let mut points = BTreeMap::new();
    for tri in mesh.triangulate()? {
        let ids = tri.indices;
        let p = ids.map(|i| mesh.positions()[i as usize]);
        if validate(normal(p))? == [0.; 3] {
            return Err(format!("face {} has a degenerate triangle", tri.face));
        }
        let d = p.map(|v| {
            let s = plane.signed(v);
            let roundoff = 8.
                * f64::EPSILON
                * dot(
                    sub(v, plane.origin).map(f64::abs),
                    plane.normal.map(f64::abs),
                );
            if s.abs() <= roundoff { 0. } else { s }
        });
        for x in d {
            finite(x)?;
        }
        let mut ends = Vec::new();
        for i in 0..3 {
            let j = (i + 1) % 3;
            if d[i] == 0. {
                let key = [ids[i]; 2];
                points.insert(key, p[i]);
                ends.push(key);
            } else if d[j] != 0. && d[i].is_sign_positive() != d[j].is_sign_positive() {
                let key = ordered(ids[i], ids[j]);
                let f = d[i] / finite(d[i] - d[j])?;
                let v = validate(add(p[i], mul(sub(p[j], p[i]), f)))?;
                points.entry(key).or_insert(v);
                ends.push(key);
            }
        }
        match *ends.as_slice() {
            [a, b] => {
                segments.insert(ordered(a, b));
            }
            [a, b, c] => {
                for e in [ordered(a, b), ordered(b, c), ordered(c, a)] {
                    *flat.entry(e).or_default() += 1;
                }
            }
            _ => (),
        }
    }
    segments.extend(
        flat.into_iter()
            .filter_map(|(e, n)| (n % 2 == 1).then_some(e)),
    );
    let mut adjacency = BTreeMap::<Key, BTreeSet<Key>>::new();
    for [a, b] in segments {
        adjacency.entry(a).or_default().insert(b);
        adjacency.entry(b).or_default().insert(a);
    }
    let mut loops = Vec::new();
    let mut branches = adjacency
        .iter()
        .filter_map(|(&k, edges)| (edges.len() != 2).then_some(k))
        .collect::<BTreeSet<_>>();
    while let Some((&first, _)) = adjacency.first_key_value() {
        let start = branches.first().copied().unwrap_or(first);
        let mut path = vec![points[&start]];
        let mut current = start;
        loop {
            let next = *adjacency[&current].first().unwrap();
            for (a, b) in [(current, next), (next, current)] {
                let neighbors = adjacency.get_mut(&a).unwrap();
                neighbors.remove(&b);
                if neighbors.is_empty() {
                    adjacency.remove(&a);
                    branches.remove(&a);
                }
            }
            current = next;
            if current == start {
                break;
            }
            path.push(points[&current]);
            if !adjacency.contains_key(&current) || branches.contains(&current) {
                break;
            }
        }
        loops.push(contour(path, current == start, plane, axes)?);
    }
    let bounds = loops.first().map(|first| {
        let mut b = Bounds2 {
            min: first.bounds.min,
            max: first.bounds.max,
        };
        for path in &loops {
            for k in 0..2 {
                b.min[k] = b.min[k].min(path.bounds.min[k]);
                b.max[k] = b.max[k].max(path.bounds.max[k]);
            }
        }
        b
    });
    let perimeter = finite(loops.iter().map(|path| path.perimeter).sum())?;
    let area = filled_area(&loops, axes).map(finite).transpose()?;
    Ok(Section {
        plane,
        axes,
        loops,
        area,
        perimeter,
        bounds,
    })
}

// Between successive vertex heights each contour edge is linear. Pair
// crossings by parity and integrate the trapezoids. A point contact at a
// slab boundary has zero width, and coincident edges cancel in pairs.
fn filled_area(loops: &[Contour], axes: [Point; 2]) -> Option<f64> {
    let Some(first) = loops.first() else {
        return Some(0.);
    };
    let project = |p| axes.map(|axis| dot(sub(p, first.points[0]), axis));
    let mut edges = Vec::new();
    let mut levels = Vec::new();
    for path in loops {
        if !path.closed {
            return None;
        }
        for (&a, &b) in path.points.iter().zip(path.points.iter().cycle().skip(1)) {
            let (a, b) = (project(a), project(b));
            levels.push(a[1]);
            if a[1] != b[1] {
                edges.push(if a[1] < b[1] { (a, b) } else { (b, a) });
            }
        }
    }
    levels.sort_unstable_by(f64::total_cmp);
    levels.dedup();
    edges.sort_unstable_by(|(a, _), (b, _)| a[1].total_cmp(&b[1]));
    let mut pending = edges.into_iter().peekable();
    let mut active = Vec::new();
    let mut spans = Vec::new();
    let mut area = 0.;
    for level in levels.windows(2) {
        let (lo, hi) = (level[0], level[1]);
        while let Some(edge) = pending.next_if(|(a, _)| a[1] == lo) {
            active.push(edge);
        }
        active.retain(|(_, b)| b[1] > lo);
        spans.clear();
        for &(a, b) in &active {
            let x = |y| {
                if y == b[1] {
                    b[0]
                } else {
                    a[0] + (b[0] - a[0]) * ((y - a[1]) / (b[1] - a[1]))
                }
            };
            spans.push([x(lo), x(hi)]);
        }
        spans.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        // A crossing inside this slab would require another split.
        if spans.windows(2).any(|w| w[0][1] > w[1][1]) || !spans.len().is_multiple_of(2) {
            return None;
        }
        for [a, b] in spans.as_chunks::<2>().0 {
            area += ((b[0] - a[0]) + (b[1] - a[1])) * 0.5 * (hi - lo);
        }
    }
    Some(area)
}

fn contour(
    points: Vec<Point>,
    closed: bool,
    plane: Plane,
    axes: [Point; 2],
) -> Result<Contour, String> {
    let mut bounds = Bounds2 {
        min: [f64::INFINITY; 2],
        max: [f64::NEG_INFINITY; 2],
    };
    let mut perimeter = 0.;
    let mut area = 0.;
    for (i, &a) in points.iter().enumerate() {
        for (k, axis) in axes.iter().enumerate() {
            let x = finite(dot(sub(a, plane.origin), *axis))?;
            bounds.min[k] = bounds.min[k].min(x);
            bounds.max[k] = bounds.max[k].max(x);
        }
        if closed || i + 1 < points.len() {
            let b = points[(i + 1) % points.len()];
            perimeter += length(sub(a, b));
            area += dot(cross(sub(a, points[0]), sub(b, points[0])), plane.normal);
        }
    }
    let area = if closed {
        Some(finite(area.abs() * 0.5)?)
    } else {
        None
    };
    Ok(Contour {
        points,
        closed,
        area,
        perimeter: finite(perimeter)?,
        bounds,
    })
}
