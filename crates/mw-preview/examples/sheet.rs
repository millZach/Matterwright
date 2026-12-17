//! Write a compact assembly, an asymmetric ribbon and a revision comparison.
use mw_geom::{Mesh, Point};
use mw_preview::{Options, Pass, compare, render};
use std::{
    f64::consts::{PI, TAU},
    fs,
    path::PathBuf,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = PathBuf::from(std::env::args_os().nth(1).ok_or("expected output folder")?);
    fs::create_dir_all(&folder)?;
    let body = case([4.8, 1.35, 2.8], [0.; 3])?;
    let trim = case([4.86, 1.39, 0.58], [0., 0., 1.08])?;
    let lens = barrel(&[
        (1.08, 0.),
        (1.08, 0.23),
        (0.92, 0.23),
        (0.92, 0.8),
        (0.99, 0.8),
        (0.99, 0.99),
        (0.80, 0.99),
        (0.80, 0.91),
    ])?;
    let glass = barrel(&[(0.73, 0.915), (0.67, 0.98), (0.50, 1.04), (0.28, 1.08)])?;
    let finder = case([0.7, 0.13, 0.34], [-1.78, -0.74, 1.08])?;
    let shutter = round(&[(0.42, 1.4), (0.42, 1.62), (0.32, 1.66)])?
        .transform(|[x, y, z]| [x + 1.58, y, z])?;
    let parts = [
        ("body", &body),
        ("trim", &trim),
        ("lens", &lens),
        ("glass", &glass),
        ("finder", &finder),
        ("shutter", &shutter),
    ];
    let assembly = render(
        &parts,
        &Options {
            pass: Pass::Parts,
            ..Options::default()
        },
    )?;
    fs::write(folder.join("assembly.png"), assembly.png)?;
    println!("{}", serde_json::to_string_pretty(&assembly.description)?);

    let surface = render(
        &[("curl", &ribbon()?)],
        &Options {
            smooth: true,
            ..Options::default()
        },
    )?;
    fs::write(folder.join("surface.png"), surface.png)?;

    let extend = |[x, y, z]: Point| [x, y - (-y - 0.675).max(0.) * 0.65, z];
    let extended = lens.transform(extend)?;
    let moved = glass.transform(extend)?;
    let mut after = parts;
    after[2].1 = &extended;
    after[3].1 = &moved;
    let comparison = compare(&parts, &after, &Options::default())?;
    fs::write(folder.join("comparison.png"), comparison.png)?;
    Ok(())
}

// Extrude a polygon between paired rings. The connecting quads also
// accommodate coaxial steps and tapers on the lens.
fn rings(vertices: Vec<Point>, n: usize) -> Result<Mesh, String> {
    let mut faces = vec![(0..n as u32).rev().collect()];
    for start in (0..vertices.len() - n).step_by(n) {
        for i in 0..n {
            let a = (start + i) as u32;
            let b = (start + (i + 1) % n) as u32;
            faces.push(vec![a, b, b + n as u32, a + n as u32]);
        }
    }
    faces.push(((vertices.len() - n) as u32..vertices.len() as u32).collect());
    Mesh::from_faces(vertices, &faces)
}

fn case([w, d, h]: Point, [x, y, z]: Point) -> Result<Mesh, String> {
    let mut vertices = Vec::new();
    for side in [-1., 1.] {
        for (a, b) in [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)] {
            let r = 0.18_f64.min(d * 0.4);
            for i in 0..=5 {
                let t = PI * i as f64 / 10.;
                let (s, c) = if a == b {
                    t.sin_cos()
                } else {
                    let (s, c) = t.sin_cos();
                    (c, s)
                };
                vertices.push([
                    x + a * (w / 2. - r + r * c),
                    y + b * (d / 2. - r + r * s),
                    z + side * h / 2.,
                ]);
            }
        }
    }
    rings(vertices, 24)
}

fn round(profile: &[(f64, f64)]) -> Result<Mesh, String> {
    rings(
        profile
            .iter()
            .flat_map(|&(r, z)| {
                (0..64).map(move |i| {
                    let (s, c) = (TAU * i as f64 / 64.).sin_cos();
                    [r * c, r * s, z]
                })
            })
            .collect(),
        64,
    )
}

fn barrel(profile: &[(f64, f64)]) -> Result<Mesh, String> {
    round(profile)?.transform(|[x, y, z]| [x + 0.44, -0.675 - z, y - 0.14])
}

fn ribbon() -> Result<Mesh, String> {
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    for i in 0..=120 {
        let t = i as f64 / 120.;
        let turn = 1.35 * PI * t - 0.55;
        for j in 0..=18 {
            let v = (j as f64 / 9. - 1.) * (0.28 + 0.76 * t);
            vertices.push([
                4. * t - 2. + 0.24 * v * v,
                v * turn.cos() + 0.46 * (TAU * t).sin(),
                0.82 * (TAU * t - 1.2).sin() + v * turn.sin() + 0.32 * v * v,
            ]);
            if i < 120 && j < 18 {
                let a = i * 19 + j;
                faces.push(vec![a, a + 19, a + 20, a + 1]);
            }
        }
    }
    Mesh::from_faces(vertices, &faces)
}
