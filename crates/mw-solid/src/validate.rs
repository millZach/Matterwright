//! Check the authored surface before handing it to a kernel that can split
//! pinched vertices and discard unused geometry during import.
mod crossings;

use manifold3d::Manifold;
use mw_geom::{Mesh, Point, Triangle};

pub(super) fn closed(mesh: &Mesh) -> Result<Vec<usize>, String> {
    if mesh.face_count() == 0 {
        return Err("no faces to enclose a solid".into());
    }
    let edges = mesh.edge_topology();
    if !edges.is_closed() {
        let boundary = edges.edges().filter(|(_, uses)| uses.len() == 1).count();
        if boundary > 0 {
            return Err(format!("open surface with {boundary} boundary edges"));
        }
        return Err("non-manifold edge or inconsistent face winding".into());
    }
    let mut used = vec![false; mesh.vertex_count()];
    for &i in mesh.indices() {
        used[i as usize] = true;
    }
    if used.contains(&false) {
        return Err("solid contains unreferenced vertices".into());
    }
    Ok(edges.connected_shells())
}

pub(super) fn scale(mesh: &Mesh) -> Result<f64, String> {
    let largest = mesh
        .positions()
        .iter()
        .flatten()
        .copied()
        .map(f64::abs)
        .fold(0., f64::max);
    // Hull visibility compares squared scalar triple products. Allow headroom
    // for differences, cross products and a plane cutter larger than the box.
    if !(16. * largest).powi(6).is_finite() {
        return Err("coordinates too large for finite solid calculations".into());
    }
    Ok(largest)
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn length([x, y, z]: Point) -> f64 {
    x.hypot(y).hypot(z)
}

fn cross([a, b, c]: Point, [x, y, z]: Point) -> Point {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}

pub(super) struct Probe {
    center: Point,
    normal: Point,
    area: f64,
}

impl Probe {
    // On a non-intersecting connected boundary, winding is constant on
    // either side. Probe the widest triangle away from the tolerance band.
    // An inner wall faces a void, so a negative shell volume can be correct.
    pub(super) fn check(&self, solid: &Manifold) -> Result<(), String> {
        let distance = 8. * solid.epsilon();
        let winding = |d: f64| {
            solid.winding_number(std::array::from_fn(|i| self.center[i] + d * self.normal[i]))
        };
        match (winding(-distance), winding(distance)) {
            (1, 0) => Ok(()),
            (_, -1) => Err("inward winding, expected faces pointing out of the solid".into()),
            _ => Err("invalid outward winding, overlapping solid or wall below tolerance".into()),
        }
    }
}

pub(super) fn surface(
    mesh: &Mesh,
    triangles: &[Triangle],
    shells: Vec<usize>,
) -> Result<Vec<Probe>, String> {
    let epsilon = scale(mesh)? * Manifold::MIN_RELATIVE_PRECISION;
    let mut probes: Vec<Probe> = Vec::new();
    for tri in triangles {
        let [a, b, c] = tri.indices.map(|i| mesh.positions()[i as usize]);
        let u = sub(b, a);
        let v = sub(c, a);
        let normal = cross(u, v);
        let area = length(normal);
        let base = length(u).max(length(v)).max(length(sub(c, b)));
        if area <= epsilon * base {
            return Err(format!(
                "face {} is degenerate or thinner than the solid tolerance",
                tri.face
            ));
        }
        let shell = shells[tri.face as usize];
        if shell == probes.len() || area > probes[shell].area {
            let probe = Probe {
                center: std::array::from_fn(|i| a[i] + (u[i] + v[i]) / 3.),
                normal: normal.map(|x| x / area),
                area,
            };
            if shell == probes.len() {
                probes.push(probe);
            } else {
                probes[shell] = probe;
            }
        }
    }
    drop(shells);
    crossings::check(mesh, triangles.iter().copied())?;
    Ok(probes)
}

pub(super) fn result_contacts(mesh: &Mesh) -> Result<(), String> {
    // The kernel already supplied triangles. Stream them into the same
    // contact check as the next operation would run on this mesh.
    let (indices, _) = mesh.indices().as_chunks::<3>();
    let triangles = indices.iter().enumerate().map(|(face, &indices)| Triangle {
        indices,
        face: face as u32,
    });
    crossings::check(mesh, triangles)
        .map_err(|e| {
            format!("result surface touches or crosses itself, as when shells meet at an edge or point ({e})")
        })
}
