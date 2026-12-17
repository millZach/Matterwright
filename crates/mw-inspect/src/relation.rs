use crate::{compare::clip, math::*, spatial::Surface};
use mw_geom::{Mesh, Point};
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
    let depth = (0..3)
        .map(|k| (a.bounds().max[k] - b.bounds().min[k]).min(b.bounds().max[k] - a.bounds().min[k]))
        .fold(f64::INFINITY, f64::min);
    let contact = if depth > 0.
        && a.mesh.edge_topology().is_closed()
        && b.mesh.edge_topology().is_closed()
        && overlap(&a, &b, &mut overlap_samples)?
    {
        Contact::Overlapping {
            estimated_depth: depth,
        }
    } else if distance <= tolerance {
        Contact::Touching
    } else {
        Contact::Separate { gap: distance }
    };
    let mut contact_area = [0.; 2];
    let mut contact_samples = [0; 2];
    if distance <= tolerance {
        for (i, (source, target)) in [(&a, &b), (&b, &a)].into_iter().enumerate() {
            (contact_area[i], contact_samples[i]) = nearby_area(source, target, tolerance)?;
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

// Only count a whole polygon when its corners and each triangle interior
// are within tolerance. Avoid counting a side that merely shares an edge.
fn nearby_area(
    source: &Surface<'_>,
    target: &Surface<'_>,
    tolerance: f64,
) -> Result<(f64, usize), String> {
    let mut areas = vec![Some(0.); source.mesh.face_count()];
    let mut samples = 0;
    for t in source.triangles() {
        let area = &mut areas[t.face as usize];
        if let Some(total) = area {
            let tri = source.points(t);
            if tri.into_iter().chain([center(tri)]).all(|p| {
                samples += 1;
                let q = target.closest(p).0;
                length(sub(p, q)) <= tolerance
            }) {
                *total += 0.5 * length(normal(tri));
            } else {
                *area = None;
            }
        }
    }
    Ok((finite(areas.into_iter().flatten().sum())?, samples))
}

// Compare occupied line intervals by parity. This includes containment,
// ignores surface-only contact and does not depend on outward winding.
fn overlap(a: &Surface<'_>, b: &Surface<'_>, samples: &mut usize) -> Result<bool, String> {
    let mut left = Vec::new();
    let mut right = Vec::new();
    let reach =
        length(sub(a.bounds().max, a.bounds().min)) + length(sub(b.bounds().max, b.bounds().min));
    for (source, target) in [(a, b), (b, a)] {
        let b = target.bounds();
        for t in source.triangles() {
            let tri = source.points(t);
            // Aim inside the shared bounds, including narrow corner overlaps
            // where neither original triangle centroid reaches the other part.
            if (0..3)
                .any(|k| tri.iter().all(|p| p[k] < b.min[k]) || tri.iter().all(|p| p[k] > b.max[k]))
            {
                continue;
            }
            let patch = clip(tri, b.min, b.max)?;
            if patch.len() < 3 {
                continue;
            }
            let p = mul(
                patch.iter().copied().fold([0.; 3], add),
                1. / patch.len() as f64,
            );
            let n = unit(normal(tri))?;
            let ray = Ray::new(sub(p, mul(n, reach)), n);
            *samples += 1;
            source.crossings(&ray, &mut left);
            target.crossings(&ray, &mut right);
            if left.len() % 2 != 0 || right.len() % 2 != 0 {
                continue;
            }
            for x in left.as_chunks::<2>().0 {
                for y in right.as_chunks::<2>().0 {
                    if x[1].min(y[1]) - x[0].max(y[0]) > 64. * f64::EPSILON * reach {
                        return Ok(true);
                    }
                }
            }
        }
    }
    Ok(false)
}
