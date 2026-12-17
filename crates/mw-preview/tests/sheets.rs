use mw_core::{Registry, Session};
use mw_geom::{Crease, Mesh, MeshBuilder};
use mw_preview::*;
use serde_json::{Value, json};
use std::{
    fs,
    io::Cursor,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

fn shape(op: &str, params: Value) -> Arc<Mesh> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = PathBuf::from("target").join(format!(
        "preview-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&path).unwrap();
    let mut registry = Registry::default();
    mw_geom::register(&mut registry).unwrap();
    let mut session = Session::open(&path, registry, 0).unwrap();
    let scene = session
        .prepare(
            serde_json::from_value(json!({
                "nodes":{"geometry":{"op":op,"params":params}},"outputs":{"test":"geometry"}
            }))
            .unwrap(),
        )
        .unwrap();
    let mesh = session.evaluate(&scene, "test").unwrap();
    fs::remove_dir_all(path).unwrap();
    mesh
}

fn top(pass: Pass) -> Options {
    Options {
        size: [216, 288],
        cameras: vec![Camera {
            name: "Top".into(),
            aspect: None,
            eye: [0., 0., 4.],
            target: [0.; 3],
            up: [0., 1., 0.],
            projection: Projection::Orthographic { height: 4. },
        }],
        pass,
        ..Options::default()
    }
}

fn pixels(sheet: &Sheet, panel: usize) -> Vec<Rgb> {
    let desc = &sheet.description;
    let mut reader = png::Decoder::new(Cursor::new(&sheet.png))
        .read_info()
        .unwrap();
    let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut bytes).unwrap();
    assert_eq!([info.width as usize, info.height as usize], desc.size);
    assert_eq!(info.color_type, png::ColorType::Rgb);
    let [x, y] = desc.panels[panel].origin;
    let [w, h] = desc.viewport;
    let mut rgb = Vec::new();
    for row in y..y + h {
        let start = (row * desc.size[0] + x) * 3;
        rgb.extend_from_slice(bytes[start..start + 3 * w].as_chunks::<3>().0);
    }
    rgb
}

#[test]
fn sphere_area_exact_pole_depth_and_perspective() {
    let sphere = shape("sphere", json!({"segments":96,"rings":48}));
    let mut o = top(Pass::Shaded);
    o.size = [217, 289];
    let parts = [("orb", &*sphere)];
    let image = render(&parts, &o).unwrap();
    let [w, h] = image.description.viewport;
    let area = image.samples[0].iter().filter(|s| s.hit()).count() as f64;
    let expected = std::f64::consts::PI * (h as f64 / 4.).powi(2);
    assert!((area / expected - 1.).abs() < 0.01);
    assert_eq!(image.samples[0][w * h / 2].depth, 3.);
    o.smooth = true;
    let smooth = render(&parts, &o).unwrap();
    assert_eq!(image.samples, smooth.samples);
    assert_ne!(image.png, smooth.png);
    o.cameras[0].projection = Projection::Perspective {
        vertical_fov_degrees: 60.,
    };
    let perspective = render(&parts, &o).unwrap();
    assert_eq!(perspective.samples[0][w * h / 2].depth, 3.);
    assert!(
        perspective.description.panels[0].visible["orb"]
            < image.description.panels[0].visible["orb"]
    );
}

#[test]
fn two_parts_have_exact_colors_shares_and_legend() {
    let cube = shape("box", json!({}));
    let left = cube.transform(|[x, y, z]| [x - 1., y, z]).unwrap();
    let right = cube.transform(|[x, y, z]| [x + 1., y, z]).unwrap();
    let mut o = top(Pass::Parts);
    o.size[1] += 42; // One row of swatches, keeping a 200 x 200 viewport.
    let sheet = render(&[("west", &left), ("east", &right)], &o).unwrap();
    let desc = &sheet.description;
    assert_eq!(desc.viewport, [200, 200]);
    let rgb = pixels(&sheet, 0);
    assert_ne!(desc.legend[0].color, desc.legend[1].color);
    for (i, name) in ["west", "east"].into_iter().enumerate() {
        let key = &desc.legend[i];
        assert_eq!(key.name, name);
        assert_eq!(desc.panels[0].visible[name], 1. / 16.);
        assert_eq!(rgb.iter().filter(|&&c| c == key.color).count(), 2500);
    }
}

#[test]
fn comparison_colors_follow_the_sorted_union_of_names() {
    let cube = shape("box", json!({}));
    let left = cube.transform(|[x, y, z]| [x - 1., y, z]).unwrap();
    let right = cube.transform(|[x, y, z]| [x + 1., y, z]).unwrap();
    let mut o = top(Pass::Parts);
    o.size = [648, 330];
    let sheet = compare(&[("west", &left)], &[("east", &right)], &o).unwrap();
    let desc = &sheet.description;
    assert_eq!(desc.parts, ["east", "west"]);
    for (panel, id) in [(0, 1), (1, 0)] {
        let key = &desc.legend[id];
        assert_eq!(key.name, desc.parts[id]);
        let hit = sheet.samples[panel].iter().position(|s| s.hit()).unwrap();
        assert_eq!(sheet.samples[panel][hit].part as usize, id);
        assert_eq!(pixels(&sheet, panel)[hit], key.color);
    }
}

#[test]
fn boundaries_crease_tags_wire_and_back_faces_are_distinct() {
    let grid = shape("grid", json!({"x_divisions":2,"width":2.}));
    let cube = shape("box", json!({}));
    let o = top(Pass::Lines);
    let draw = |m: &Mesh| pixels(&render(&[("sample", m)], &o).unwrap(), 0);
    let boundary = [214, 75, 30];
    let ink = [39, 57, 72];
    let closed = draw(&cube);
    assert!(!closed.contains(&boundary));
    assert!(closed.contains(&ink));
    let grid_color = draw(&grid);
    assert!(grid_color.contains(&boundary));
    assert!(!grid_color.contains(&ink));
    let creased = Mesh::new(
        grid.positions().to_vec(),
        grid.indices().to_vec(),
        grid.face_offsets().to_vec(),
        Default::default(),
        vec![Crease {
            edge: [1, 4],
            sharpness: 1.,
        }],
    )
    .unwrap();
    let creased_color = draw(&creased);
    let wire = render(
        &[("sample", &grid)],
        &Options {
            all_edges: true,
            ..o.clone()
        },
    )
    .unwrap();
    assert_eq!(pixels(&wire, 0), creased_color);
    assert_eq!(creased_color[100 * 200 + 100], ink);
    assert_ne!(creased_color[100 * 200 + 80], ink);
    let faces: Vec<_> = cube
        .faces()
        .map(|f| f.iter().copied().rev().collect())
        .collect();
    let inside = Mesh::from_faces(cube.positions().to_vec(), &faces).unwrap();
    let [r, g, b] = draw(&inside)[100 * 200 + 100];
    assert!(r > b && b > g);
}

#[test]
fn subpixel_faces_still_outline_a_backed_opening() {
    // Four cells per pixel. No center ray hits a cell touching the opening.
    let grid = shape(
        "grid",
        json!({
            "width": 0.48, "depth": 0.48, "x_divisions": 96, "y_divisions": 96
        }),
    );
    let mut faces: Vec<_> = grid
        .faces()
        .enumerate()
        .filter(|(i, _)| !(32..64).contains(&(i % 96)) || !(32..64).contains(&(i / 96)))
        .map(|(_, f)| f.to_vec())
        .collect();
    let mut points = grid.positions().to_vec();
    let a = points.len() as u32;
    for [x, y] in [[-0.16, -0.16], [0.16, -0.16], [0.16, 0.16], [-0.16, 0.16]] {
        points.push([x, y, -0.005]);
    }
    faces.push(vec![a, a + 1, a + 2, a + 3]);
    let mesh = Mesh::from_faces(points, &faces).unwrap();
    let parts = [("plate", &mesh)];
    let mut o = top(Pass::Lines);
    let lines = render(&parts, &o).unwrap();
    let rgb = pixels(&lines, 0);
    let orange = [214, 75, 30];
    for y in 96..104 {
        assert!(rgb[y * 200 + 95..y * 200 + 97].contains(&orange));
        assert!(rgb[y * 200 + 103..y * 200 + 105].contains(&orange));
    }
    // The backing's own edges are hidden just behind the front surface.
    assert_ne!(rgb[100 * 200 + 91], orange);
    assert_ne!(rgb[100 * 200 + 108], orange);
    o.threads = 1;
    assert_eq!(lines.png, render(&parts, &o).unwrap().png);
    o.pass = Pass::Shaded;
    assert_eq!(lines.samples, render(&parts, &o).unwrap().samples);
}

#[test]
fn hidden_edges_cannot_paint_a_slope_or_spill_past_another_part() {
    let o = top(Pass::Lines);
    let square = shape("grid", json!({"width":2., "depth":2.}));
    let quad = |r: f64, slope: f64, z: f64| {
        square
            .transform(|[x, y, _]| [r * x, r * y, slope * r * x + z])
            .unwrap()
    };
    for (base, hidden, cover) in [
        (quad(1.4, 2., 0.), quad(0.6, 2., -0.01), None),
        (
            quad(1.4, 0., -0.4),
            quad(0.6, 0., 0.),
            Some(quad(0.62, 0., 0.1)),
        ),
    ] {
        let draw = |mesh: &Mesh| {
            let mut parts = vec![("sheet", mesh)];
            if let Some(other) = &cover {
                parts.push(("cover", other));
            }
            render(&parts, &o).unwrap()
        };
        let mut both = MeshBuilder::default();
        both.append(&base).unwrap();
        both.append(&hidden).unwrap();
        let before = draw(&base);
        let after = draw(&both.finish().unwrap());
        assert!(before.samples == after.samples);
        assert!(before.png == after.png, "hidden edges changed the overlay");
    }
}

#[test]
fn both_open_edges_survive_fine_curved_tessellation() {
    for (width, slope, left, shift) in
        [(1.2, 2., 70, 0.), (0.12, 40., 97, 0.), (0.12, 40., 97, 1e8)]
    {
        let strip = shape("grid", json!({"width":width,"depth":2.,"x_divisions":1200}))
            .transform(|[x, y, _]| [shift + x, y, shift + slope * x + 0.1 * x * x])
            .unwrap();
        let mut o = top(Pass::Lines);
        o.cameras[0].eye = [shift, 0., shift + 4.];
        o.cameras[0].target = [shift, 0., shift];
        let sheet = render(&[("strip", &strip)], &o).unwrap();
        let rgb = pixels(&sheet, 0);
        for row in &rgb.as_chunks::<200>().0[50..150] {
            for x in [left, left + 1, 198 - left, 199 - left] {
                assert_eq!(row[x], [214, 75, 30], "column {x}, slope {slope}");
            }
        }
    }
}

#[test]
fn perspective_clips_open_sides_and_tagged_fold_before_projection() {
    let mesh = Mesh::new(
        vec![
            [-1., -1., -2.],
            [0., -1., -2.],
            [1., -1., -2.],
            [0., 2., 1.],
        ],
        vec![0, 1, 3, 1, 2, 3],
        vec![0, 3, 6],
        Default::default(),
        vec![Crease {
            edge: [1, 3],
            sharpness: 1.,
        }],
    )
    .unwrap();
    let mut o = top(Pass::Lines);
    // Leave padding around the square view so the cut is inside the PNG.
    o.size[1] += 40;
    o.cameras[0].aspect = Some(1.);
    o.cameras[0].eye = [0.; 3];
    o.cameras[0].target = [0., 0., -1.];
    o.cameras[0].projection = Projection::Perspective {
        vertical_fov_degrees: 90.,
    };
    let sheet = render(&[("sail", &mesh)], &o).unwrap();
    let rgb = pixels(&sheet, 0);
    let row = &rgb[120 * 200..121 * 200];
    assert!(row[32..35].contains(&[214, 75, 30]));
    assert!(row[165..168].contains(&[214, 75, 30]));
    assert!(row[99..101].contains(&[39, 57, 72]));
    // The view cuts across the face at the top without adding an edge.
    assert_eq!(rgb[20 * 200 + 70], rgb[21 * 200 + 70]);
    assert!(rgb[..20 * 200].iter().all(|&c| c == rgb[0]));
}

#[test]
fn nearly_parallel_up_keeps_the_outline_aligned_with_the_hits() {
    let grid = shape("grid", json!({"width":2., "depth":2.}));
    let mut o = top(Pass::Lines);
    o.cameras[0].eye = [1e8, 3e8, 5e8];
    o.cameras[0].up = [0., 0., 1.];
    let reference = render(&[("plate", &grid)], &o).unwrap();
    o.cameras[0].up = [1e8, 3e8, 5e8 + 1.];
    let tilted = render(&[("plate", &grid)], &o).unwrap();
    assert!(
        reference.samples[0]
            .iter()
            .zip(&tilted.samples[0])
            .all(|(a, b)| a.hit() == b.hit())
    );
    assert!(pixels(&reference, 0) == pixels(&tilted, 0));
}

#[test]
fn camera_json_roundtrip_and_workers_keep_pixels_identical() {
    let cube = shape("box", json!({"size":[2.,1.,0.5]}));
    let parts = [("a", &*cube)];
    let mut o = Options {
        size: [448, 400],
        threads: 1,
        ..Options::default()
    };
    let first = render(&parts, &o).unwrap();
    assert_eq!(first.description.cameras.len(), 4);
    let json = serde_json::to_string(&first.description.cameras).unwrap();
    o.cameras = serde_json::from_str(&json).unwrap();
    o.threads = 4;
    let again = render(&parts, &o).unwrap();
    assert_eq!(first.png, again.png);
    assert_eq!(first.samples, again.samples);
    // A taller layout adds padding without changing the saved field of view.
    o.size[1] += 80;
    let taller = render(&parts, &o).unwrap();
    let width = first.description.viewport[0];
    let start = 20 * width;
    assert_eq!(
        &taller.samples[0][start..start + first.samples[0].len()],
        first.samples[0]
    );
    let moved = cube.transform(|[x, y, z]| [x + 10., y, z]).unwrap();
    let locked = render(&[("a", &moved)], &o).unwrap();
    assert!(locked.samples[1].iter().all(|s| !s.hit()));
}

#[test]
fn comparison_uses_names_and_only_visible_depth_or_identity_changes() {
    let cube = shape("box", json!({}));
    let moved = cube.transform(|[x, y, z]| [x + 1.2, y, z]).unwrap();
    let fixed = cube.transform(|[x, y, z]| [x - 1.2, y, z]).unwrap();
    let mut o = top(Pass::Shaded);
    o.size[0] *= 3;
    let first = [("movable", &*cube), ("fixed", &fixed)];
    let same = compare(&first, &first, &o).unwrap();
    assert_eq!(same.description.panels[2].changed_fraction, Some(0.));
    let second = [("fixed", &fixed), ("movable", &moved)];
    let diff = compare(&first, &second, &o).unwrap();
    assert_eq!(diff.description.parts, ["fixed", "movable"]);
    let mask = &diff.samples[2];
    assert_eq!(diff.description.panels[2].changed_fraction, Some(0.125));
    let colors = pixels(&diff, 2);
    for (k, s) in mask.iter().enumerate() {
        let moved = diff.samples[0][k].part == 1 || diff.samples[1][k].part == 1;
        assert_eq!(s.hit(), moved);
        assert_eq!(colors[k] != colors[0], moved);
    }
    let raised = cube.transform(|[x, y, z]| [x, y, z + 0.25]).unwrap();
    let depth = compare(&first, &[("movable", &raised), ("fixed", &fixed)], &o).unwrap();
    assert_eq!(depth.description.panels[2].changed_fraction, Some(0.0625));
    let renamed = compare(&first, &[("new", &cube), ("fixed", &fixed)], &o).unwrap();
    assert_eq!(renamed.description.panels[2].changed_fraction, Some(0.0625));
}

#[test]
fn hidden_parts_groups_and_clipped_box_preserve_source_faces() {
    let cube = shape("box", json!({}));
    let lid = shape("box", json!({"size":[2.,2.,1.]}))
        .transform(|[x, y, z]| [x, y, z + 1.5])
        .unwrap();
    let p = [("bottom", &*cube), ("lid", &lid)];
    let mut o = top(Pass::Normal);
    let mid = 100 * 200 + 100;
    let normal = render(&p, &o).unwrap();
    assert_eq!(normal.description.not_visible, ["bottom"]);
    assert_eq!(pixels(&normal, 0)[mid], [128, 128, 255]);
    o.focus = Some(Focus::Part {
        part: "bottom".into(),
    });
    let only = render(&p, &o).unwrap();
    assert_eq!(only.description.not_visible, ["lid"]);
    assert_eq!(only.samples[0][mid].face, 1);
    o.ghost = true;
    let ghost = render(&p, &o).unwrap();
    assert!(ghost.description.not_visible.is_empty());
    assert_eq!(ghost.samples[0][mid], only.samples[0][mid]);
    assert_eq!(pixels(&ghost, 0)[100 * 200 + 65], [205, 214, 219]);
    o.ghost = false;
    o.pass = Pass::Depth;
    o.focus = Some(Focus::Box {
        min: [-0.25, -0.25, -0.5],
        max: [0.25, 0.25, 0.5],
    });
    let cut = render(&p, &o).unwrap();
    assert_eq!(cut.samples[0][mid].depth, 3.5);
    assert!(!cut.samples[0][100 * 200 + 80].hit());
    assert_eq!(cut.description.not_visible, ["lid"]);
    o.focus = Some(Focus::Group {
        part: "bottom".into(),
        group: "z_max".into(),
    });
    o.pass = Pass::Groups {
        part: "bottom".into(),
    };
    let group = render(&p, &o).unwrap();
    let swatch = group
        .description
        .legend
        .iter()
        .find(|s| s.name == "z_max")
        .unwrap();
    let k = group.samples[0].iter().position(|s| s.hit()).unwrap();
    assert_eq!(group.samples[0][k].face, 1);
    assert_eq!(pixels(&group, 0)[k], swatch.color);
}

#[test]
fn a_hit_in_the_entrance_pad_cannot_hide_the_box_interior() {
    let grid = shape("grid", json!({"width":2., "depth":2.}));
    let plane = |z| grid.transform(|[x, y, _]| [x, y, z]).unwrap();
    let inside = plane(1e6);
    let mut o = top(Pass::Depth);
    o.cameras[0].eye[2] = 901e6;
    o.cameras[0].target[2] = 1e6;
    o.focus = Some(Focus::Box {
        min: [-0.5, -0.6, 1e6 - 0.25],
        max: [0.7, 0.8, 1e6 + 0.25],
    });
    for gap in [4e-6, 1e-6] {
        let outside = plane(1e6 + 0.25 + gap);
        let sheet = render(&[("inside", &inside), ("outside", &outside)], &o).unwrap();
        assert_eq!(
            sheet.samples[0].iter().filter(|s| s.part == 0).count(),
            4200
        );
        assert_eq!(sheet.description.not_visible, ["outside"]);
    }
}

#[test]
fn translated_box_includes_its_far_face_and_rejects_geometry_beyond_it() {
    let grid = shape("grid", json!({"width":2., "depth":2.}));
    for t in [1000., 1e9] {
        let plane = |s, z| {
            grid.transform(|[x, y, _]| [t + s * x, t + s * y, t + z])
                .unwrap()
        };
        let large = plane(1., 0.);
        let exact = plane(0.5, 0.);
        let behind = plane(1., -0.001);
        let mut o = Options {
            size: [464, 576],
            pass: Pass::Depth,
            focus: Some(Focus::Box {
                min: [t - 0.5, t - 0.5, t],
                max: [t + 0.5, t + 0.5, t + 0.25],
            }),
            ..Default::default()
        };
        let cut = render(&[("plate", &large)], &o).unwrap();
        let outside = render(&[("plate", &behind)], &o).unwrap();
        assert!(outside.samples[0].iter().all(|s| !s.hit()));
        o.cameras = cut.description.cameras;
        o.focus = None;
        let reference = render(&[("plate", &exact)], &o).unwrap();
        for (a, b) in cut.samples[0].iter().zip(&reference.samples[0]) {
            assert_eq!(a.hit(), b.hit(), "translation {t}");
            if b.hit() {
                assert!((a.depth - b.depth).abs() < 8. * f64::EPSILON * t);
            }
        }
    }
}

#[test]
fn groups_only_ghost_the_rest_of_the_selected_part() {
    let grid = shape("grid", json!({"width":2., "depth":2., "x_divisions":2}));
    let panel = Mesh::new(
        grid.positions().to_vec(),
        grid.indices().to_vec(),
        grid.face_offsets().to_vec(),
        [("L".into(), vec![0]), ("R".into(), vec![1])].into(),
        vec![],
    )
    .unwrap();
    let other = grid.transform(|[x, y, _]| [1.6 * x, 1.6 * y, 1.]).unwrap();
    let mut o = top(Pass::Groups {
        part: "panel".into(),
    });
    o.size[1] += 42;
    o.ghost = true;
    o.focus = Some(Focus::Group {
        part: "panel".into(),
        group: "L".into(),
    });
    for expected_ghosts in [5000, 0] {
        let sheet = render(&[("panel", &panel), ("other", &other)], &o).unwrap();
        assert_eq!(sheet.description.not_visible, ["other"]);
        assert_eq!(sheet.description.panels[0].visible["panel"], 0.25);
        assert_eq!(
            pixels(&sheet, 0)
                .iter()
                .filter(|&&c| c == [205, 214, 219])
                .count(),
            expected_ghosts
        );
        o.focus = None;
    }
}

#[test]
fn groups_ghost_the_selected_part_outside_the_box() {
    let grid = shape("grid", json!({"width":2., "depth":2.}));
    let other = grid.transform(|[x, y, _]| [x, y, 1.]).unwrap();
    let mut o = top(Pass::Groups {
        part: "panel".into(),
    });
    o.size[1] += 42;
    o.focus = Some(Focus::Box {
        min: [-0.5; 3],
        max: [0.5; 3],
    });
    o.ghost = true;
    let sheet = render(&[("panel", &grid), ("other", &other)], &o).unwrap();
    assert_eq!(sheet.description.not_visible, ["other"]);
    assert_eq!(sheet.description.panels[0].visible["panel"], 0.25);
    assert_eq!(
        pixels(&sheet, 0)
            .iter()
            .filter(|&&c| c == [205, 214, 219])
            .count(),
        7500
    );
}

#[test]
fn disconnected_unequal_shells_retain_their_gap_and_asymmetry() {
    let cube = shape("box", json!({}));
    let mut builder = MeshBuilder::default();
    builder
        .append(&cube.transform(|[x, y, z]| [x - 1., y, z]).unwrap())
        .unwrap();
    builder
        .append(
            &cube
                .transform(|[x, y, z]| [x / 2. + 1., y / 2. + 1., z])
                .unwrap(),
        )
        .unwrap();
    let pair = builder.finish().unwrap();
    let sheet = render(&[("together", &pair)], &top(Pass::Lines)).unwrap();
    let sample = |x: usize, y: usize| sheet.samples[0][y * 200 + x];
    assert_eq!(sample(50, 100).face, 1);
    assert_eq!(sample(150, 50).face, 7);
    assert!(!sample(100, 100).hit() && !sample(150, 100).hit());
}

#[test]
fn invalid_camera_and_selection_return_specific_errors() {
    let grid = shape("grid", json!({}));
    let p = [("patch", &*grid)];
    let mut o = top(Pass::Normal);
    o.cameras[0].up = [0., 0., 1.];
    assert!(render(&p, &o).unwrap_err().contains("camera up"));
    o.focus = Some(Focus::Group {
        part: "patch".into(),
        group: "absent".into(),
    });
    assert!(render(&p, &o).unwrap_err().contains("group 'absent'"));
}
