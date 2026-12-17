use crate::{compare::clip, math::*, spatial::Surface};
use mw_geom::{Bounds, Mesh, Point};
use serde::Serialize;

#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Contact {
    Separate { gap: f64 },
    Touching,
    Overlapping { estimated_depth: f64 },
}
#[derive(Debug, Serialize)]
pub struct Relation {
    pub distance: f64,
    pub points: [Point; 2],
    pub contact: Contact,
    pub tolerance: f64,
    pub contact_area: [f64; 2],
    pub contact_samples: [usize; 2],
    pub overlap_samples: usize,
}

/// Distance is between surfaces, even when one closed solid contains the other.
pub fn relate(a: &Mesh, b: &Mesh, tolerance: f64) -> Result<Relation, String> {
    if !tolerance.is_finite() || tolerance < 0. {
        return Err("contact tolerance must be finite and nonnegative".into());
    }
    let a = Surface::new(a)?;
    let b = Surface::new(b)?;
    let mut best = f64::MAX;
    let mut points = [[0.; 3]; 2];
    for t in a.triangles() {
        let tri = a.points(t);
        let bbox = bounds(tri).unwrap();
        b.near(&bbox, &mut best, |other, limit| {
            let [p, q] = closest_pair(tri, other);
            let d = squared(sub(p, q));
            if d < *limit {
                *limit = d;
                points = [p, q];
            }
        });
        if best == 0. {
            break;
        }
    }
    let distance = finite(best.sqrt())?;
    let mut overlap_samples = 0;
    let contact = if let Some(estimated_depth) = overlap(&a, &b, &mut overlap_samples)? {
        Contact::Overlapping { estimated_depth }
    } else if distance <= tolerance {
        Contact::Touching
    } else {
        Contact::Separate { gap: distance }
    };
    let mut contact_area = [0.; 2];
    let mut contact_samples = [0; 2];
    if distance <= tolerance {
        for (i, (source, target)) in [(&a, &b), (&b, &a)].into_iter().enumerate() {
            (contact_area[i], contact_samples[i]) =
                nearby_area(source, target, tolerance, distance < tolerance)?;
        }
    }
    Ok(Relation {
        distance,
        points,
        contact,
        tolerance,
        contact_area,
        contact_samples,
        overlap_samples,
    })
}

// Subtract each parallel target triangle from the still-uncovered portion
// of this source triangle. Only exterior pieces proceed to the next target.
fn nearby_area(
    source: &Surface<'_>,
    target: &Surface<'_>,
    tolerance: f64,
    sample_remainder: bool,
) -> Result<(f64, usize), String> {
    let mut area = 0.;
    let mut samples = 0;
    let mut remaining = Vec::new();
    let mut next = Vec::new();
    for t in source.triangles() {
        let tri = source.points(t);
        let n = normal(tri);
        let bbox = bounds(tri).unwrap();
        remaining.push(tri.to_vec());
        let mut limit = tolerance * tolerance;
        target.near(&bbox, &mut limit, |other, limit| {
            if remaining.is_empty() || box_distance_squared(&bbox, &bounds(other).unwrap()) > *limit
            {
                return;
            }
            let m = normal(other);
            if length(cross(n, m)) > 16. * f64::EPSILON * length(n) * length(m)
                || other.iter().any(|&p| {
                    !tri.contains(&p) && dot(sub(p, tri[0]), n).abs() > tolerance * length(n)
                })
            {
                return;
            }
            let planes = edges(other).map(|(a, b)| (a, cross(m, sub(b, a))));
            for patch in remaining.drain(..) {
                area += cover(patch, planes, &mut next);
            }
            std::mem::swap(&mut remaining, &mut next);
        });
        // At the minimum distance only parallel face pairs can cover area.
        if sample_remainder {
            for patch in &remaining {
                for pair in patch[1..].windows(2) {
                    area += sampled_area(
                        [patch[0], pair[0], pair[1]],
                        target,
                        tolerance,
                        4,
                        &mut samples,
                    );
                }
            }
        }
        remaining.clear();
    }
    Ok((finite(area)?, samples))
}

fn cover(
    mut patch: Vec<Point>,
    planes: [(Point, Point); 3],
    remaining: &mut Vec<Vec<Point>>,
) -> f64 {
    for (origin, inward) in planes {
        let side = |p| dot(sub(p, origin), inward);
        if patch.iter().all(|&p| side(p) <= 0.) {
            remaining.push(patch);
            return 0.;
        }
        if patch.iter().all(|&p| side(p) >= 0.) {
            continue;
        }
        let mut inside = Vec::new();
        let mut outside = Vec::new();
        for (&a, &b) in patch.iter().zip(patch.iter().cycle().skip(1)) {
            let (da, db) = (side(a), side(b));
            if da >= 0. {
                inside.push(a);
            }
            if da <= 0. {
                outside.push(a);
            }
            if (da < 0. && db > 0.) || (da > 0. && db < 0.) {
                let p = add(a, mul(sub(b, a), da / (da - db)));
                inside.push(p);
                outside.push(p);
            }
        }
        remaining.push(outside);
        patch = inside;
    }
    patch[1..]
        .windows(2)
        .map(|p| length(normal([patch[0], p[0], p[1]])) * 0.5)
        .sum()
}

// Curved distance boundaries around edges and corners remain estimates.
// Subdivide only where the centroid's distance cannot decide the whole patch.
fn sampled_area(
    tri: Tri,
    target: &Surface<'_>,
    tolerance: f64,
    depth: usize,
    samples: &mut usize,
) -> f64 {
    let p = center(tri);
    let d = length(sub(p, target.closest(p).0));
    *samples += 1;
    let radius = tri
        .map(|q| length(sub(q, p)))
        .into_iter()
        .fold(0., f64::max);
    if depth == 0 || (d - tolerance).abs() >= radius {
        return if d <= tolerance {
            0.5 * length(normal(tri))
        } else {
            0.
        };
    }
    let [a, b, c] = tri;
    let [u, v, w] = edges(tri).map(|(p, q)| mul(add(p, q), 0.5));
    [[a, u, w], [b, v, u], [c, w, v], [u, v, w]]
        .into_iter()
        .map(|part| sampled_area(part, target, tolerance, depth - 1, samples))
        .sum()
}

// Keep all triangles for surface queries. Only closed shells contribute
// crossings and bounds to the penetration estimate.
fn solid(mesh: &Mesh) -> Option<(Vec<bool>, Bounds)> {
    let topology = mesh.edge_topology();
    let shells = topology.connected_shells();
    let mut closed = vec![true; shells.iter().max()? + 1];
    for (_, uses) in topology.edges() {
        if !matches!(uses, [a,b] if a.face != b.face && a.from != a.to && a.from == b.to && a.to == b.from)
        {
            closed[shells[uses[0].face as usize]] = false;
        }
    }
    let faces: Vec<_> = shells.into_iter().map(|s| closed[s]).collect();
    let bbox = bounds(
        mesh.faces()
            .zip(&faces)
            .filter(|(_, keep)| **keep)
            .flat_map(|(face, _)| face.iter().map(|&i| mesh.positions()[i as usize])),
    )?;
    Some((faces, bbox))
}

pub(crate) fn bounds_depth(a: &Bounds, b: &Bounds) -> f64 {
    (0..3)
        .map(|k| (a.max[k] - b.min[k]).min(b.max[k] - a.min[k]))
        .fold(f64::INFINITY, f64::min)
}

// Compare occupied line intervals by parity. This includes containment,
// ignores surface-only contact and does not depend on outward winding.
fn overlap(a: &Surface<'_>, b: &Surface<'_>, samples: &mut usize) -> Result<Option<f64>, String> {
    if bounds_depth(a.bounds(), b.bounds()) <= 0. {
        return Ok(None);
    }
    let Some((ca, ba)) = solid(a.mesh) else {
        return Ok(None);
    };
    let Some((cb, bb)) = solid(b.mesh) else {
        return Ok(None);
    };
    let depth = bounds_depth(&ba, &bb);
    if depth <= 0. {
        return Ok(None);
    }
    let mut left = Vec::new();
    let mut right = Vec::new();
    let reach = length(sub(ba.max, ba.min)) + length(sub(bb.max, bb.min));
    let mut attempted = false;
    for (source, closed, bbox) in [(a, &ca, &bb), (b, &cb, &ba)] {
        for t in source.triangles() {
            if !closed[t.face as usize] {
                continue;
            }
            let tri = source.points(t);
            // Aim inside the shared bounds, including narrow corner overlaps
            // where neither original triangle centroid reaches the other part.
            if (0..3).any(|k| {
                tri.iter().all(|p| p[k] < bbox.min[k]) || tri.iter().all(|p| p[k] > bbox.max[k])
            }) {
                continue;
            }
            let patch = clip(tri.to_vec(), bbox.min, bbox.max)?;
            if patch.len() < 3 {
                continue;
            }
            let p = mul(
                patch.iter().copied().fold([0.; 3], add),
                1. / patch.len() as f64,
            );
            let n = unit(normal(tri))?;
            attempted = true;
            for origin in [p, mul(add(p, patch[0]), 0.5)] {
                let ray = Ray::new(sub(origin, mul(n, reach)), n);
                if !a.crossings(&ray, &ca, &mut left) || !b.crossings(&ray, &cb, &mut right) {
                    continue;
                }
                *samples += 1;
                for x in left.as_chunks::<2>().0 {
                    for y in right.as_chunks::<2>().0 {
                        if x[1].0.min(y[1].0) - x[0].0.max(y[0].0) > 64. * f64::EPSILON * reach {
                            return Ok(Some(depth));
                        }
                    }
                }
                break;
            }
        }
    }
    if attempted && *samples == 0 {
        return Err("no unambiguous solid crossing samples".into());
    }
    Ok(None)
}
