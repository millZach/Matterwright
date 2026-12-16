use mw_core::Artifact;
use mw_geom::{Crease, Mesh};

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
