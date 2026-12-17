//! Only the native call crosses the ownership boundary.
#![allow(unsafe_code)]

use mw_geom::{Mesh, Point};
use opensubdiv_core_sys as _;

unsafe extern "C" {
    fn mw_subdiv_evaluate(
        vertices: i32,
        cage: *const Point,
        faces: i32,
        sizes: *const i32,
        indices: *const i32,
        creases: i32,
        pairs: *const [i32; 2],
        weights: *const f32,
        levels: i32,
        corners: bool,
        on_limit: bool,
        count: i32,
        samples: *mut Point,
    ) -> i32;
}

pub fn evaluate(
    mesh: &Mesh,
    levels: u32,
    corners: bool,
    on_limit: bool,
    samples: &mut [Point],
) -> Result<(), String> {
    let sizes: Vec<_> = mesh.faces().map(|f| f.len() as i32).collect();
    let mut pairs = Vec::new();
    let mut weights = Vec::new();
    for c in mesh.creases() {
        pairs.push(c.edge.map(|i| i as i32));
        weights.push((10. * c.sharpness * c.sharpness) as f32);
    }

    // SAFETY: Mesh validates the indices, face spans and crease endpoints.
    // Grid preflight bounds every count and index below i32::MAX, so the u32
    // indices have the same representation as positive C++ ints. Each input
    // spans its declared count and remains live. Only the disjoint sample
    // triples are writable. The bridge retains no pointers and catches exceptions.
    let code = unsafe {
        mw_subdiv_evaluate(
            mesh.vertex_count() as i32,
            mesh.positions().as_ptr(),
            sizes.len() as i32,
            sizes.as_ptr(),
            mesh.indices().as_ptr().cast(),
            pairs.len() as i32,
            pairs.as_ptr(),
            weights.as_ptr(),
            levels as i32,
            corners,
            on_limit,
            samples.len() as i32,
            samples.as_mut_ptr(),
        )
    };
    match code {
        0 => Ok(()),
        1 => Err("OpenSubdiv rejected the cage topology".into()),
        2 => Err("non-manifold vertex in subdivision cage".into()),
        3 => Err("OpenSubdiv could not evaluate a surface patch".into()),
        _ => Err("OpenSubdiv failed during refinement".into()),
    }
}
