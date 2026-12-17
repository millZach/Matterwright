//! Only the native call crosses the ownership boundary.
#![allow(unsafe_code)]

use mw_geom::{Mesh, Point};
use opensubdiv_core_sys as _;

// SAFETY: Matches the noexcept C ABI of mw_subdiv_evaluate in subdiv.cpp.
// C++ int, float, double and bool match i32, f32, f64 and bool on our targets.
// Point arrays are contiguous double[3] triples and [i32; 2] arrays flatten
// to consecutive pairs of C++ int indices with no intervening padding.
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
        corner_count: i32,
        corner_ids: *const i32,
        corner_weights: *const f32,
        levels: i32,
        corners: bool,
        on_limit: bool,
        count: i32,
        samples: *mut Point,
    ) -> i32;
}

#[derive(Default)]
pub struct Tags {
    pub pairs: Vec<[i32; 2]>,
    pub weights: Vec<f32>,
    pub corner_ids: Vec<i32>,
    pub corner_weights: Vec<f32>,
}

pub fn evaluate(
    mesh: &Mesh,
    levels: u32,
    corners: bool,
    on_limit: bool,
    tags: Tags,
    samples: &mut [Point],
) -> Result<(), String> {
    let sizes: Vec<_> = mesh.faces().map(|f| f.len() as i32).collect();
    assert_eq!(tags.pairs.len(), tags.weights.len());
    assert_eq!(tags.corner_ids.len(), tags.corner_weights.len());

    // SAFETY: Mesh validates the indices, face spans and crease endpoints.
    // The grid derives corners from those endpoints and tag lengths agree.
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
            tags.pairs.len() as i32,
            tags.pairs.as_ptr(),
            tags.weights.as_ptr(),
            tags.corner_ids.len() as i32,
            tags.corner_ids.as_ptr(),
            tags.corner_weights.as_ptr(),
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
