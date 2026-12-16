use mw_core::Artifact;
use mw_geom::{Crease, Mesh};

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
