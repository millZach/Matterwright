use super::{close, evaluate, make, solid};
use mw_core::Registry;
use mw_geom::Point;
use serde_json::{Value, json};
use std::f64::consts::TAU;

fn ring(radius: f64, z: f64, columns: usize) -> Vec<Point> {
    (0..columns)
        .map(|c| {
            let (s, k) = (TAU * c as f64 / columns as f64).sin_cos();
            [radius * k, radius * s, z]
        })
        .collect()
}

fn sheet_points(rows: usize, columns: usize) -> Vec<Point> {
    (0..rows)
        .flat_map(|r| (0..columns).map(move |c| [c as f64, r as f64, 0.]))
        .collect()
}

fn assert_matches_mesh(params: Value, expected_faces: Vec<Vec<u32>>) {
    let expected = make(
        "mesh",
        json!({"vertices": params["points"], "faces": expected_faces}),
    );
    let actual = make("net", params);
    assert_eq!(actual, expected);
    assert_eq!(actual.positions(), expected.positions());
    assert_eq!(
        actual.faces().collect::<Vec<_>>(),
        expected.faces().collect::<Vec<_>>()
    );
    assert!(actual.face_groups().is_empty());
    assert!(actual.creases().is_empty());
}

#[test]
fn net_matches_equivalent_mesh_in_order() {
    // 1. Open 4 by 5 sheet (4 rows of 5 points).
    let mut sheet_faces = Vec::new();
    for r in 0..3u32 {
        for c in 0..4u32 {
            let a = r * 5 + c;
            sheet_faces.push(vec![a, a + 1, a + 6, a + 5]);
        }
    }
    assert_matches_mesh(
        json!({"points": sheet_points(4, 5), "columns": 5}),
        sheet_faces,
    );

    // 2 & 3. Closed tube of 3 rings of 6: open, flat start, flat end, both flat caps.
    let mut tube_points = Vec::new();
    for (z, r) in [(0., 2.), (1.5, 2.4), (3., 1.8)] {
        tube_points.extend(ring(r, z, 6));
    }
    let mut tube_bands = Vec::new();
    for r in 0..2u32 {
        for c in 0..6u32 {
            let cn = (c + 1) % 6;
            tube_bands.push(vec![
                r * 6 + c,
                r * 6 + cn,
                (r + 1) * 6 + cn,
                (r + 1) * 6 + c,
            ]);
        }
    }
    let start_flat = vec![5, 4, 3, 2, 1, 0];
    let end_flat = vec![12, 13, 14, 15, 16, 17];
    for (start, end, caps) in [
        ("open", "open", vec![]),
        ("flat", "open", vec![start_flat.clone()]),
        ("open", "flat", vec![end_flat.clone()]),
        ("flat", "flat", vec![start_flat, end_flat]),
    ] {
        let mut faces = tube_bands.clone();
        faces.extend(caps);
        assert_matches_mesh(
            json!({
                "points": tube_points,
                "columns": 6,
                "closed": true,
                "start": start,
                "end": end,
            }),
            faces,
        );
    }

    // 4. Single ring of 6 with both poles (bipyramid).
    let mut bipyramid_points = vec![[0., 0., -2.]];
    bipyramid_points.extend(ring(1.5, 0., 6));
    bipyramid_points.push([0., 0., 2.5]);
    let mut bipyramid_faces = Vec::new();
    for c in 0..6u32 {
        let cn = (c + 1) % 6;
        bipyramid_faces.push(vec![0, 1 + cn, 1 + c]);
    }
    for c in 0..6u32 {
        let cn = (c + 1) % 6;
        bipyramid_faces.push(vec![7, 1 + c, 1 + cn]);
    }
    assert_matches_mesh(
        json!({
            "points": bipyramid_points,
            "columns": 6,
            "closed": true,
            "start": "point",
            "end": "point",
        }),
        bipyramid_faces,
    );

    // 5. Rows with a start pole only (both closed and open).
    let mut cone_points = vec![[0., 0., -1.]];
    cone_points.extend(ring(1., 0., 5));
    cone_points.extend(ring(1.6, 2., 5));
    let mut closed_cone_faces = Vec::new();
    for c in 0..5u32 {
        let cn = (c + 1) % 5;
        closed_cone_faces.push(vec![1 + c, 1 + cn, 6 + cn, 6 + c]);
    }
    for c in 0..5u32 {
        let cn = (c + 1) % 5;
        closed_cone_faces.push(vec![0, 1 + cn, 1 + c]);
    }
    assert_matches_mesh(
        json!({
            "points": cone_points,
            "columns": 5,
            "closed": true,
            "start": "point",
        }),
        closed_cone_faces,
    );

    let mut open_cone_faces = Vec::new();
    for c in 0..4u32 {
        open_cone_faces.push(vec![1 + c, 2 + c, 7 + c, 6 + c]);
    }
    for c in 0..4u32 {
        open_cone_faces.push(vec![0, 2 + c, 1 + c]);
    }
    assert_matches_mesh(
        json!({
            "points": cone_points,
            "columns": 5,
            "closed": false,
            "start": "point",
        }),
        open_cone_faces,
    );

    // End pole only, closed and open, with no start pole before the rows.
    let mut end_points = ring(1.2, 0., 4);
    end_points.extend(ring(0.9, 1.5, 4));
    end_points.push([0.1, -0.2, 2.6]);
    let tube4 = vec![
        vec![0, 1, 5, 4],
        vec![1, 2, 6, 5],
        vec![2, 3, 7, 6],
        vec![3, 0, 4, 7],
    ];
    let end_fan = vec![vec![8, 4, 5], vec![8, 5, 6], vec![8, 6, 7], vec![8, 7, 4]];
    let mut closed_end_faces = tube4.clone();
    closed_end_faces.extend(end_fan.clone());
    assert_matches_mesh(
        json!({"points": end_points, "columns": 4, "closed": true, "end": "point"}),
        closed_end_faces,
    );
    let mut open_end_points = sheet_points(2, 3);
    open_end_points.push([1., 2.5, 0.4]);
    assert_matches_mesh(
        json!({"points": open_end_points, "columns": 3, "end": "point"}),
        vec![
            vec![0, 1, 4, 3],
            vec![1, 2, 5, 4],
            vec![6, 3, 4],
            vec![6, 4, 5],
        ],
    );

    // A flat cap at one end and a pole at the other, both ways round.
    let mut flat_then_point = tube4.clone();
    flat_then_point.push(vec![3, 2, 1, 0]);
    flat_then_point.extend(end_fan);
    assert_matches_mesh(
        json!({
            "points": end_points,
            "columns": 4,
            "closed": true,
            "start": "flat",
            "end": "point",
        }),
        flat_then_point,
    );
    let mut start_points = vec![[0.2, 0.1, -1.4]];
    start_points.extend(ring(1.2, 0., 4));
    start_points.extend(ring(0.9, 1.5, 4));
    assert_matches_mesh(
        json!({
            "points": start_points,
            "columns": 4,
            "closed": true,
            "start": "point",
            "end": "flat",
        }),
        vec![
            vec![1, 2, 6, 5],
            vec![2, 3, 7, 6],
            vec![3, 4, 8, 7],
            vec![4, 1, 5, 8],
            vec![0, 2, 1],
            vec![0, 3, 2],
            vec![0, 4, 3],
            vec![0, 1, 4],
            vec![5, 6, 7, 8],
        ],
    );

    // One ring with two flat caps: the start cap backwards, then the end cap forwards.
    assert_matches_mesh(
        json!({
            "points": ring(1., 0.5, 4),
            "columns": 4,
            "closed": true,
            "start": "flat",
            "end": "flat",
        }),
        vec![vec![3, 2, 1, 0], vec![0, 1, 2, 3]],
    );

    // 6. Net with rows set, two further points and three listed faces.
    let mut extra_points = sheet_points(2, 4);
    extra_points.extend([[1.5, 2.2, 0.5], [2.5, 2.4, -0.3]]);
    let listed = vec![vec![4, 5, 8], vec![5, 6, 9, 8], vec![6, 7, 9]];
    let mut extra_faces = vec![vec![0, 1, 5, 4], vec![1, 2, 6, 5], vec![2, 3, 7, 6]];
    extra_faces.extend(listed.clone());
    assert_matches_mesh(
        json!({
            "points": extra_points,
            "columns": 4,
            "rows": 2,
            "faces": listed,
        }),
        extra_faces,
    );

    // Extra faces without setting rows, including a single row closed by listed faces.
    let single_row = vec![[0., 0., 0.], [2., 0., 0.], [1., 2., 0.]];
    assert_matches_mesh(
        json!({
            "points": single_row,
            "columns": 3,
            "faces": [[0, 1, 2]],
        }),
        vec![vec![0, 1, 2]],
    );
}

#[test]
fn closed_capped_nets_are_closed_outward_and_positive_volume() {
    let n = 6;
    let base_area = 0.5 * n as f64 * (TAU / n as f64).sin();

    // Closed tube with two flat caps: uniform radius 2, heights 0, 1, 3 -> prism volume 3 * 4 * base_area.
    let mut flat_points = Vec::new();
    for z in [0., 1., 3.] {
        flat_points.extend(ring(2., z, n));
    }
    let flat_tube = make(
        "net",
        json!({
            "points": flat_points,
            "columns": n,
            "closed": true,
            "start": "flat",
            "end": "flat",
        }),
    );
    close(solid(&flat_tube), 12. * base_area);
    let normals = flat_tube.face_normals();
    let faces: Vec<_> = flat_tube.faces().collect();
    for (i, face) in faces[..12].iter().enumerate() {
        let cx: f64 = face
            .iter()
            .map(|&v| flat_tube.positions()[v as usize][0])
            .sum();
        let cy: f64 = face
            .iter()
            .map(|&v| flat_tube.positions()[v as usize][1])
            .sum();
        assert!(normals[i][0] * cx + normals[i][1] * cy > 0., "band {i}");
    }
    assert_eq!(normals[12], [0., 0., -1.]);
    assert_eq!(normals[13], [0., 0., 1.]);

    // Closed tube with two poles: prism height 3 plus pyramids of height 1.5 and 2.
    let mut pole_points = vec![[0., 0., -1.5]];
    pole_points.extend(flat_points);
    pole_points.push([0., 0., 5.]);
    let pole_tube = make(
        "net",
        json!({
            "points": pole_points,
            "columns": n,
            "closed": true,
            "start": "point",
            "end": "point",
        }),
    );
    let expected_volume = 4. * base_area * (3. + 1.5 / 3. + 2. / 3.);
    close(solid(&pole_tube), expected_volume);
    let pole_normals = pole_tube.face_normals();
    for (i, n) in pole_normals[12..18].iter().enumerate() {
        assert!(n[2] < 0., "start pole tri {}", i + 12);
    }
    for (i, n) in pole_normals[18..24].iter().enumerate() {
        assert!(n[2] > 0., "end pole tri {}", i + 18);
    }

    // Single ring of 6 with both poles (bipyramid).
    let mut bipyramid_points = vec![[0., 0., -1.]];
    bipyramid_points.extend(ring(1., 0., n));
    bipyramid_points.push([0., 0., 2.]);
    let bipyramid = make(
        "net",
        json!({
            "points": bipyramid_points,
            "columns": n,
            "closed": true,
            "start": "point",
            "end": "point",
        }),
    );
    close(solid(&bipyramid), base_area * (1. + 2.) / 3.);

    // A pole at one end and a flat cap at the other: a prism of height 2 and a pyramid of height 1.5.
    let mut prism = ring(1., 0., n);
    prism.extend(ring(1., 2., n));
    let mut point_then_flat = vec![[0., 0., -1.5]];
    point_then_flat.extend(prism.iter().copied());
    let mut flat_then_point = prism;
    flat_then_point.push([0., 0., 3.5]);
    for (points, start, end) in [
        (point_then_flat, "point", "flat"),
        (flat_then_point, "flat", "point"),
    ] {
        let mesh = make(
            "net",
            json!({"points": points, "columns": n, "closed": true, "start": start, "end": end}),
        );
        close(solid(&mesh), base_area * (2. + 1.5 / 3.));
    }
}

#[test]
fn sheet_with_columns_along_x_and_rows_along_y_faces_plus_z() {
    let flat = make("net", json!({"points": sheet_points(4, 5), "columns": 5}));
    assert_eq!(flat.face_normals(), vec![[0., 0., 1.]; 12]);

    let warped_points: Vec<Point> = (0..4)
        .flat_map(|r| {
            (0..5).map(move |c| {
                let x = c as f64 * 1.3 + 0.1 * r as f64;
                let y = r as f64 * 1.1 - 0.05 * c as f64;
                let z = 0.25 * (x - 2.).powi(2) - 0.15 * y + 0.3 * ((c + r) % 2) as f64;
                [x, y, z]
            })
        })
        .collect();
    let warped = make("net", json!({"points": warped_points, "columns": 5}));
    assert_eq!(warped.face_count(), 12);
    assert!(warped.face_normals().iter().all(|n| n[2] > 0.));
}

#[test]
fn net_refuses_invalid_parameters_counts_and_mesh_errors() {
    let pts = |n: usize| -> Vec<Point> { (0..n).map(|i| [i as f64, 0., 0.]).collect() };
    for (params, fragments) in [
        // columns below 2 (open) or below 3 (closed)
        (
            json!({"points": pts(4), "columns": 1}),
            &["columns", "2", "1"][..],
        ),
        (
            json!({"points": pts(4), "columns": 0}),
            &["columns", "2", "0"],
        ),
        (
            json!({"points": pts(6), "columns": 2, "closed": true}),
            &["columns", "3", "closed", "2"],
        ),
        // bad start or end
        (
            json!({"points": pts(6), "columns": 3, "start": "cap"}),
            &["start", "cap"],
        ),
        (
            json!({"points": pts(6), "columns": 3, "end": "cone"}),
            &["end", "cone"],
        ),
        // flat without closed
        (
            json!({"points": pts(6), "columns": 3, "start": "flat"}),
            &["start", "flat", "closed"],
        ),
        (
            json!({"points": pts(6), "columns": 3, "end": "flat"}),
            &["end", "flat", "closed"],
        ),
        // negative rows
        (
            json!({"points": pts(6), "columns": 3, "rows": -1}),
            &["rows", "-1"],
        ),
        // without rows, row points do not divide by columns
        (
            json!({"points": pts(5), "columns": 3}),
            &["points", "5", "columns", "3"],
        ),
        (
            json!({"points": pts(5), "columns": 3, "start": "point"}),
            &["points", "4", "5", "1", "columns", "3"],
        ),
        (
            json!({"points": pts(1), "columns": 3, "start": "point", "end": "point"}),
            &["points", "1", "2", "columns", "3"],
        ),
        // with rows, fewer points than poles and rows need
        (
            json!({"points": pts(11), "columns": 4, "rows": 3}),
            &["points", "11", "12", "rows", "3", "columns", "4"],
        ),
        (
            json!({"points": pts(7), "columns": 3, "rows": 2, "start": "point", "end": "point"}),
            &["points", "7", "8", "rows", "2", "columns", "3", "2"],
        ),
        (
            json!({"points": pts(8), "columns": 4, "rows": i64::MAX}),
            &["points", "8", "rows", "columns", "4"],
        ),
        // no row at all
        (
            json!({"points": pts(0), "columns": 3}),
            &["points", "0", "columns", "3"],
        ),
        (
            json!({"points": pts(1), "columns": 3, "start": "point"}),
            &["points", "0", "1", "columns", "3"],
        ),
        (
            json!({"points": pts(2), "columns": 3, "start": "point", "end": "point"}),
            &["points", "0", "2", "columns", "3"],
        ),
        // no face at all
        (
            json!({"points": pts(3), "columns": 3}),
            &["0 faces", "rows=1", "faces=0"],
        ),
        (
            json!({"points": pts(5), "columns": 3, "rows": 1, "closed": true}),
            &["0 faces", "rows=1", "faces=0"],
        ),
        // forwarded mesh validation
        (
            json!({"points": pts(6), "columns": 3, "faces": [[0, 1]]}),
            &["at least three corners"],
        ),
        (
            json!({"points": pts(6), "columns": 3, "faces": [[0, 1, 99]]}),
            &["out of bounds"],
        ),
    ] {
        let error = evaluate(json!({"out": {"op": "net", "params": params}})).unwrap_err();
        for fragment in fragments {
            assert!(
                error.contains(fragment),
                "expected {fragment:?} in error {error:?} for {params}"
            );
        }
    }
}

#[test]
fn net_reference_line_matches_signature_and_length_limit() {
    let mut registry = Registry::default();
    mw_geom::register(&mut registry).unwrap();
    let op = registry.get("net").unwrap();
    assert!(
        op.description.chars().count() <= 200,
        "description too long: {} chars",
        op.description.chars().count()
    );
    assert!(!op.description.contains(['\n', '\r']));
    let names: Vec<_> = op.params.iter().map(|p| p.name).collect();
    assert_eq!(
        names,
        [
            "points", "columns", "closed", "start", "end", "rows", "faces"
        ]
    );
}
