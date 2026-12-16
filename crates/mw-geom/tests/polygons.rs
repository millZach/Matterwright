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

#[test]
fn missing_face_makes_volume_unknown() {
    let points = vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let faces = vec![vec![0, 2, 1], vec![0, 1, 3], vec![1, 2, 3], vec![2, 0, 3]];
    let open = Mesh::from_faces(points.clone(), &faces[..3]).unwrap();
    assert_eq!(open.measure().volume, None);
    let closed = Mesh::from_faces(points, &faces).unwrap();
    assert_eq!(closed.measure().volume, Some(1. / 6.));
}
