//! Run in release mode. Sample the process peak working set externally.
//! A rolling sheet gives all four cameras projected area and self-occlusion.
use mw_core::Artifact;
use mw_geom::Mesh;
use mw_preview::{Options, render};
use std::f64::consts::TAU;

fn main() -> Result<(), String> {
    const W: u32 = 1000;
    const H: u32 = 500;
    let mut vertices = Vec::with_capacity(((W + 1) * (H + 1)) as usize);
    let mut indices = Vec::with_capacity(3_000_000);
    for row in 0..=H {
        for col in 0..=W {
            let x = col as f64;
            let y = row as f64;
            let z = 100. * (TAU * x / W as f64).sin() + 60. * (TAU * y / H as f64).cos();
            vertices.push([x, y, z]);
            if row < H && col < W {
                let a = row * (W + 1) + col;
                let b = a + W + 1;
                indices.extend([a, a + 1, b + 1, a, b + 1, b]);
            }
        }
    }
    let mesh = Mesh::new(
        vertices,
        indices,
        (0..=3_000_000).step_by(3).collect(),
        Default::default(),
        vec![],
    )?;
    let options = Options::default();
    let sheet = render(&[("wave", &mesh)], &options)?;
    let desc = sheet.description;
    assert_eq!(desc.size, [1024; 2]);
    assert_eq!(desc.panels.len(), 4);
    assert!(desc.panels.iter().all(|p| p.visible.contains_key("wave")));
    println!(
        "triangles={} vertices={} mesh_bytes={} threads_cap={} elapsed_ms={:.3} png_bytes={}",
        mesh.face_count(),
        mesh.vertex_count(),
        mesh.byte_size(),
        options.threads,
        desc.elapsed_ms,
        sheet.png.len()
    );
    Ok(())
}
