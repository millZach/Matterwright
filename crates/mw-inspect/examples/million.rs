//! Run with cargo run -p mw-inspect --release --example million.
//! Prints build time, index size and ray time. It does not print peak memory:
//! read the process's peak working set from outside while it runs.
use mw_geom::Mesh;
use mw_inspect::RayScene;
use std::time::Instant;

fn main() {
    const W: u32 = 1000;
    const H: u32 = 500;
    let positions = (0..=H)
        .flat_map(|y| (0..=W).map(move |x| [x as f64, y as f64, 0.]))
        .collect();
    let mut indices = Vec::with_capacity(3_000_000);
    for y in 0..H {
        for x in 0..W {
            let a = y * (W + 1) + x;
            let b = a + W + 1;
            indices.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
    }
    let mesh = Mesh::new(
        positions,
        indices,
        (0..=3_000_000).step_by(3).collect(),
        Default::default(),
        vec![],
    )
    .unwrap();
    let start = Instant::now();
    let scene = RayScene::build([("sheet", &mesh)]).unwrap();
    println!(
        "triangles={} build={:?} index_bytes={}",
        mesh.face_count(),
        start.elapsed(),
        scene.index_bytes()
    );
    let start = Instant::now();
    let mut sum = 0_u64;
    for y in 0..H {
        for x in 0..W {
            for (u, v) in [(0.75, 0.25), (0.25, 0.75)] {
                let hit = scene
                    .cast_ray([x as f64 + u, y as f64 + v, 1.], [0., 0., -1.])
                    .unwrap()
                    .unwrap();
                assert_eq!(hit.distance, 1.);
                assert_eq!(hit.face, 2 * (y * W + x) + u32::from(v > u));
                sum += u64::from(hit.face);
            }
        }
    }
    assert_eq!(sum, 499_999_500_000);
    println!(
        "rays=1000000 time={:?} face_checksum={sum}",
        start.elapsed()
    );
}
