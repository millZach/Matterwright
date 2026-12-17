use mw_core::Artifact;
use mw_geom::{Crease, Mesh};

#[test]
fn topology_matches_a_full_sort_including_repeated_and_reversed_edges() {
    for offset in [0, 100] {
        let mut faces = [vec![5, 2, 5, 5, 0], vec![2, 5, 3], vec![5, 2, 1]];
        for index in faces.iter_mut().flatten() {
            *index += offset;
        }
        let vertices = 6 + offset as usize;
        let mesh = Mesh::from_faces(vec![[0.; 3]; vertices], &faces).unwrap();
        let mut expected = Vec::new();
        for (face, polygon) in faces.iter().enumerate() {
            for (i, &from) in polygon.iter().enumerate() {
                let to = polygon[(i + 1) % polygon.len()];
                expected.push(([from.min(to), from.max(to)], face as u32, from, to));
            }
        }
        expected.sort_unstable();
        let topology = mesh.edge_topology();
        let actual: Vec<_> = topology
            .edges()
            .flat_map(|(key, uses)| uses.iter().map(move |u| (key, u.face, u.from, u.to)))
            .collect();
        assert_eq!(actual, expected);
    }
}

#[test]
fn area_weighted_normals_and_nonmanifold_edge_uses() {
    let vertices = vec![
        [0., 0., 0.],
        [2., 0., 0.],
        [0., 1., 0.],
        [0., 0., 2.],
        [1., -1., 0.],
    ];
    let mut faces = vec![vec![0, 1, 2], vec![1, 0, 3]];
    let folded = Mesh::from_faces(vertices.clone(), &faces).unwrap();
    assert_eq!(folded.face_normals(), [[0., 0., 1.], [0., 1., 0.]]);
    let n = folded.vertex_normals();
    let d = 5_f64.sqrt();
    assert_eq!(n[0], [0., 2. / d, 1. / d]);
    assert_eq!(n[1], n[0]);
    assert_eq!(n[4], [0.; 3]);
    faces.push(vec![1, 0, 4]);
    let fork = Mesh::from_faces(vertices, &faces).unwrap().edge_topology();
    let (edge, uses) = fork.edges().next().unwrap();
    assert_eq!(edge, [0, 1]);
    assert_eq!(uses.iter().map(|u| u.face).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(fork.connected_shells(), [0, 0, 0]);
    assert!(!fork.is_closed());
    assert!(fork.boundary_loops().is_err());
}

#[test]
fn triangulation_keeps_a_reflex_vertex_on_a_rounded_diagonal() {
    let positions = vec![
        [0., 0., 0.],
        [0.2, 1., 0.],
        [-0.3, 1.1, 0.],
        [-0.4, 0.6, 0.],
        [-0.9, 0.7, 0.],
        [-1., 0.2, 0.],
    ];
    let m = Mesh::from_faces(positions.clone(), &[vec![0, 1, 2, 3, 4, 5]]).unwrap();
    let triangles: Vec<_> = m
        .triangulate()
        .unwrap()
        .iter()
        .map(|t| t.indices.to_vec())
        .collect();
    let split = Mesh::from_faces(positions, &triangles).unwrap();
    assert!((split.measure().surface_area - 0.78).abs() < 1e-14);
    assert!(split.face_normals().iter().all(|v| v[2] > 0.));
}

#[test]
fn creases_require_face_edges_with_consistent_sharpness() {
    let quad = |creases| {
        Mesh::new(
            vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
            vec![0, 1, 2, 3],
            vec![0, 4],
            Default::default(),
            creases,
        )
    };
    let crease = |edge, sharpness| Crease { edge, sharpness };
    let closing = crease([0, 3], 0.5);
    assert!(quad(vec![closing]).is_ok());
    let diagonal = quad(vec![closing, crease([2, 0], 0.5)]).unwrap_err();
    assert!(diagonal.contains("[0, 2]") && diagonal.contains("face edge"));
    let conflict = quad(vec![closing, crease([3, 0], 1.)]).unwrap_err();
    assert!(conflict.contains("[0, 3]") && conflict.contains("conflicting"));
}

#[test]
fn polygon_binary_preserves_groups_creases_and_bits() {
    let mesh = Mesh::new(
        vec![
            [0., -0., 0.],
            [2., 0., 0.],
            [2., 2., 0.],
            [1., 1., 0.],
            [0., 2., 0.],
        ],
        vec![0, 1, 2, 3, 4],
        vec![0, 5],
        [("fold".into(), vec![0]), ("tip".into(), vec![0])].into(),
        vec![Crease {
            edge: [2, 3],
            sharpness: 0.75,
        }],
    )
    .unwrap();
    let mut bytes = Vec::new();
    mesh.encode(&mut bytes).unwrap();
    assert_eq!(&bytes[..8], b"MWM\0\x01\0\0\0");
    assert_eq!(&bytes[40..48], &(-0.0f64).to_le_bytes());
    let decoded = Mesh::decode(&bytes).unwrap();
    assert_eq!(decoded, mesh);
    assert_eq!(decoded.measure().surface_area, 3.);
    assert_eq!(decoded.measure().volume, None);
    let translated = decoded.transform(|[x, y, z]| [x, y, z + 2.]).unwrap();
    assert_eq!(translated.face_groups(), mesh.face_groups());
    assert_eq!(translated.creases(), mesh.creases());
    assert!(Mesh::decode(&bytes[..bytes.len() - 1]).is_err());
    bytes[4] = 2;
    assert!(Mesh::decode(&bytes).is_err());
}

fn tetrahedron() -> (Vec<[f64; 3]>, Vec<Vec<u32>>) {
    let points = vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let faces = vec![vec![0, 2, 1], vec![0, 1, 3], vec![1, 2, 3], vec![2, 0, 3]];
    (points, faces)
}

#[test]
fn closure_and_shell_measurements_preserve_the_original_values() {
    let (mut points, faces) = tetrahedron();
    points[3][2] = 2.;
    let check = |points: &[mw_geom::Point], faces: &[Vec<u32>], min, area, volume| {
        let mesh = Mesh::from_faces(points.to_vec(), faces).unwrap();
        assert_eq!(
            mesh.measure(),
            mw_geom::Measurements {
                bounds: mw_geom::Bounds {
                    min,
                    max: [1., 1., 2.]
                },
                vertex_count: points.len(),
                face_count: faces.len(),
                surface_area: area,
                volume,
            }
        );
    };
    check(&points, &faces, [0.; 3], 4., Some(1. / 3.));
    check(&points, &faces[..1], [0.; 3], 0.5, None);
    let mut flipped = faces.clone();
    flipped[0].reverse();
    check(&points, &flipped, [0.; 3], 4., None);
    let mut fork = faces.clone();
    fork.push(vec![0, 1, 4]);
    points.push([0., -1., 0.]);
    check(&points, &fork, [0., -1., 0.], 4.5, None);

    // Two closed tetrahedra touching at just one vertex are separate shells
    // with no provable gap. Joining by vertex would incorrectly give a volume.
    points[4] = [-1., 0., 0.];
    points.extend([[0., -1., 0.], [0., 0., -2.]]);
    let mut touching = faces;
    touching.extend([vec![0, 5, 4], vec![0, 4, 6], vec![4, 5, 6], vec![5, 0, 6]]);
    check(&points, &touching, [-1., -1., -2.], 8., None);
}

#[test]
fn open_and_forked_meshes_with_even_corner_counts_have_no_volume() {
    // An even corner count passes the parity check, so both meshes reach the
    // edge pairing. Each has as many low-to-high uses as high-to-low ones.
    let (mut points, mut faces) = tetrahedron();
    let sheet = Mesh::from_faces(points.clone(), &[vec![0, 2, 1], vec![0, 1, 3]]).unwrap();
    assert_eq!(sheet.measure().volume, None);
    assert!(!sheet.edge_topology().is_closed());

    // Edges 0-1 and 0-2 each get a third use.
    points.push([0., -1., 0.]);
    faces.extend([vec![0, 1, 4], vec![4, 2, 0]]);
    let fork = Mesh::from_faces(points, &faces).unwrap();
    assert_eq!(fork.measure().volume, None);
    assert!(!fork.edge_topology().is_closed());
}

#[test]
fn balanced_edge_counts_alone_do_not_prove_closure() {
    let (points, mut faces) = tetrahedron();
    faces.extend_from_within(..);
    let duplicate = Mesh::from_faces(points.clone(), &faces).unwrap();
    assert_eq!(duplicate.measure().volume, None);
    for face in [vec![0, 1, 2, 1], vec![0, 1, 1, 2]] {
        let mesh = Mesh::from_faces(points.clone(), &[face]).unwrap();
        assert_eq!(mesh.measure().volume, None);
    }
}

#[test]
fn high_valence_and_sparse_vertices_preserve_a_closed_shell() {
    // The hub has many higher-numbered neighbors. A long list of matching
    // probes should fall back to the sorted topology and still find closure.
    let mut points = vec![[0., 0., 3.]];
    let mut faces = Vec::new();
    for i in 0..128 {
        let side = i / 32;
        let t = (i % 32) as f64 / 32.;
        points.push(match side {
            0 => [t, 0., 0.],
            1 => [1., t, 0.],
            2 => [1. - t, 1., 0.],
            _ => [0., 1. - t, 0.],
        });
        faces.push(vec![0, i + 1, (i + 1) % 128 + 1]);
    }
    faces.push((1..=128).rev().collect());
    for size in [129, 1024] {
        points.resize(size, [1e300; 3]);
        let mesh = Mesh::from_faces(points.clone(), &faces).unwrap();
        assert_eq!(mesh.measure().volume, Some(1.));
    }
}

#[test]
fn missing_face_makes_volume_unknown() {
    let (points, faces) = tetrahedron();
    let empty = Mesh::from_faces(points.clone(), &[]).unwrap();
    assert_eq!(empty.measure().volume, None);
    let open = Mesh::from_faces(points.clone(), &faces[..3]).unwrap();
    assert_eq!(open.measure().volume, None);
    let closed = Mesh::from_faces(points, &faces).unwrap();
    assert_eq!(closed.measure().volume, Some(1. / 6.));
}

#[test]
fn unused_vertices_do_not_shift_the_volume_origin() {
    let (mut points, mut faces) = tetrahedron();
    points.insert(0, [2_f64.powi(55), 0., 0.]);
    for i in faces.iter_mut().flatten() {
        *i += 1;
    }
    let mesh = Mesh::from_faces(points, &faces).unwrap();
    assert_eq!(mesh.measure().volume, Some(1. / 6.));
}

#[test]
fn overlapping_bounds_require_a_separation_check() {
    let (points, mut faces) = tetrahedron();
    faces.extend(
        tetrahedron()
            .1
            .iter()
            .map(|face| face.iter().map(|i| i + 4).collect()),
    );
    let pair = |offset: f64| {
        let mut both = points.clone();
        both.extend(points.iter().map(|&[x, y, z]| [x + offset, y + offset, z]));
        Mesh::from_faces(both, &faces).unwrap()
    };
    let separate = pair(0.75);
    assert_eq!(separate.measure().volume, Some(1. / 3.));
    let k = std::f64::consts::FRAC_1_SQRT_2;
    let turned = separate
        .transform(|[x, y, z]| [(x + y) * k, (y - x) * k, z])
        .unwrap();
    assert!((turned.measure().volume.unwrap() - 1. / 3.).abs() < 1e-14);
    assert_eq!(pair(0.5).measure().volume, None);
    assert_eq!(pair(0.25).measure().volume, None);
}

#[test]
fn opposite_shells_add_when_separate_and_may_be_ambiguous_when_nested() {
    let (mut points, mut faces) = tetrahedron();
    let (other, reversed) = tetrahedron();
    faces.extend(
        reversed
            .iter()
            .map(|face| face.iter().rev().map(|i| i + 4).collect()),
    );
    points.extend(other.iter().map(|&[x, y, z]| [x + 3., y, z]));
    let separate = Mesh::from_faces(points.clone(), &faces).unwrap();
    assert_eq!(separate.measure().volume, Some(1. / 3.));
    points.truncate(4);
    points.extend(other.iter().map(|p| p.map(|x| x / 4. + 0.125)));
    let nested = Mesh::from_faces(points, &faces).unwrap();
    assert_eq!(nested.measure().volume, None);
}
