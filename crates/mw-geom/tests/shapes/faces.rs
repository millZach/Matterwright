use super::{close, close_point, evaluate, solid};
use mw_geom::{Crease, Mesh};
use serde_json::{Value, json};
use std::sync::Arc;

#[test]
fn inset_and_move_refuse_new_reversals_at_a_corner() {
    let mut nodes = json!({
        "m":{"op":"mesh","params":{
            "vertices":[[0,0,0],[3,0,0],[2,1,0],[0,4,0],[0,2,0],[5,0,0],[5,4,0]],
            "faces":[[1,2,3,4,0],[1,5,6,3,2]]}},
        "g":{"op":"select","inputs":["m"],"params":{"group":"patch"}},
        "out":{"op":"inset_faces","inputs":["g"],"params":{"group":"patch","distance":0.875}}
    });
    evaluate(nodes.clone()).unwrap().triangulate().unwrap();
    nodes["out"]["params"]["distance"] = json!(1);
    let inset = evaluate(nodes.clone());

    // Move only the attached quad. The first corner of face 0 doubles back.
    let mesh = &mut nodes["m"]["params"];
    mesh["vertices"]
        .as_array_mut()
        .unwrap()
        .extend([json!([0, -2, 0]), json!([3, -2, 0])]);
    mesh["faces"]
        .as_array_mut()
        .unwrap()
        .push(json!([0, 7, 8, 1]));
    nodes["g"]["params"]["face_ids"] = json!([[2]]);
    nodes["out"] =
        json!({"op":"move_faces","inputs":["g"],"params":{"group":"patch","offset":[0,1,0]}});
    let moved = evaluate(nodes.clone());
    for result in [inset, moved] {
        let err = result.unwrap_err();
        assert!(err.contains("doubles back"), "{err}");
    }

    // Translating an existing reversal is allowed.
    nodes["m"]["params"]["vertices"][0][1] = json!(1);
    nodes["m"]["params"]["vertices"][1][1] = json!(1);
    nodes["g"]["params"]["face_ids"] = json!([]);
    evaluate(nodes).unwrap();
}

#[test]
fn move_restores_a_warped_face_with_cancelling_area_vectors() {
    let vertices = [
        [0., 0., 0.],
        [-2., -1., 0.],
        [-2., -2., 2.],
        [-2., 0., 1.],
        [-1., -1., -2.],
        [-2., 2., 1.],
        [-2., 0., 0.],
    ];
    let restored = evaluate(json!({
        "m":{"op":"mesh","params":{"vertices":vertices,"faces":[[0,1,2,3,4,5,6]]}},
        "g":{"op":"select","inputs":["m"],"params":{"group":"patch"}},
        "away":{"op":"move_faces","inputs":["g"],"params":{"group":"patch","offset":[0.1,0,0]}},
        "out":{"op":"move_faces","inputs":["away"],"params":{"group":"patch","offset":[-0.1,0,0]}}
    }))
    .unwrap();
    assert_eq!(restored.positions(), vertices);
}

#[test]
fn rotation_cannot_hide_a_face_collapsed_by_scale() {
    let err = evaluate(json!({
        "m":{"op":"mesh","params":{"vertices":[[0,0,0],[1,1,0],[3,0,0]],"faces":[[0,1,2]]}},
        "g":{"op":"select","inputs":["m"],"params":{"group":"patch"}},
        "out":{"op":"move_faces","inputs":["g"],"params":{"group":"patch","factors":[1,0,1],"angle":30}}
    })).unwrap_err();
    assert!(err.contains("collapses face 0"), "{err}");
}

#[test]
fn inclusive_centroid_bounds_are_independent_of_the_first_corner() {
    for bounds in [[[0, 0, 0], [1, 2, 0]], [[-1, 0, 0], [0, 2, 0]]] {
        let m = evaluate(json!({
            "m":{"op":"mesh","params":{"vertices":[[0.1,0,0],[0.1,3,0],[-0.2,0,0]],"faces":[[0,1,2],[1,2,0],[2,0,1]]}},
            "out":{"op":"select","inputs":["m"],"params":{"group":"patch","bounds":bounds}}
        })).unwrap();
        assert_eq!(m.group_faces("patch").unwrap(), [0, 1, 2]);
    }
}

#[test]
fn scale_keeps_a_distant_centroid_local_until_the_move() {
    let k = 1_000_000_000.;
    let mut nodes = json!({
        "m":{"op":"mesh","params":{"vertices":[[k,0,0],[k+1.,0,0],[k,3,0],[k-1.,0,0],[k-1.,3,0]],"faces":[[0,1,2],[2,4,3,0]]}},
        "g":{"op":"select","inputs":["m"],"params":{"group":"patch","face_ids":[[0]]}},
        "out":{"op":"move_faces","inputs":["g"],"params":{"group":"patch","factors":[4,1,1]}}
    });
    let err = evaluate(nodes.clone()).unwrap_err();
    assert!(err.contains("collapses edge [2, 4]"), "{err}");
    nodes["m"]["params"]["faces"] = json!([[0, 1, 2]]);
    nodes["out"]["params"]["factors"] = json!([1000, 1, 1]);
    assert_eq!(evaluate(nodes).unwrap().positions()[0][0], k - 333.);
}

#[test]
fn shifting_the_pivot_along_the_rotation_axis_preserves_contact() {
    let mut nodes = json!({
        "m":{"op":"mesh","params":{"vertices":[[0,0,0.1],[2,0,0.1],[0,1,0.1],[0,2,0.1]],"faces":[[0,1,2],[1,3,2]]}},
        "g":{"op":"select","inputs":["m"],"params":{"group":"patch","face_ids":[[0]]}},
        "out":{"op":"move_faces","inputs":["g"],"params":{"group":"patch","angle":90}}
    });
    for z in [0., 10., 1e9] {
        nodes["out"]["params"]["pivot"] = json!([[0, 0, z]]);
        let err = evaluate(nodes.clone()).unwrap_err();
        assert!(err.contains("collapses edge [1, 3]"), "{err}");
    }
    nodes["out"]["params"]["angle"] = json!(30);
    assert!(
        evaluate(nodes)
            .unwrap()
            .positions()
            .iter()
            .all(|p| p[2].to_bits() == 0.1_f64.to_bits())
    );
}

#[test]
fn coplanar_faces_pass_a_zero_cone_and_do_not_crease() {
    let mut nodes = json!({
        "m":{"op":"mesh","params":{"vertices":[[0,0,0],[1,4,-5],[-1.1,2.2,-1.1],[1,0,-1]],"faces":[[0,1,2],[0,3,1]]}},
        "out":{"op":"select","inputs":["m"],"params":{"group":"pair","normal":[1,1,1]}}
    });
    let pair = evaluate(nodes.clone()).unwrap();
    nodes["g"] = json!({"op":"select","inputs":["m"],"params":{"group":"pair"}});
    nodes["out"] =
        json!({"op":"crease","inputs":["g"],"params":{"group":"pair","mode":"angle","angle":0}});
    let crease = evaluate(nodes);
    assert_eq!(pair.group_faces("pair").unwrap(), [0, 1]);
    assert!(crease.unwrap_err().contains("no edges"));
}

#[test]
fn offsets_refuse_collapsed_edges_even_when_the_cap_has_area() {
    for (op, distance, mesh) in [
        (
            "inset_faces",
            1.,
            json!({
                "vertices":[[0,0,0],[2,0,0],[4,0,0],[0,2,0],[2,1,0],[4,2,0],[0,4,0],[2,4,0],[4,4,0]],
                "faces":[[0,1,4,3],[1,2,5,4],[3,4,7,6],[4,5,8,7]]
            }),
        ),
        (
            "extrude_faces",
            std::f64::consts::SQRT_2,
            json!({
                "vertices":[[0,0,0],[2,0,0],[2,1,0],[0,1,0],[0,-1,0],[2,-1,0],[0,1,4],[0,0,4],[2,0,4],[2,1,4]],
                "faces":[[0,1,2,3],[4,5,1,0],[0,3,6,7],[2,1,8,9]]
            }),
        ),
    ] {
        let err = evaluate(json!({
            "m":{"op":"mesh","params":mesh},
            "g":{"op":"select","inputs":["m"],"params":{"group":"all"}},
            "out":{"op":op,"inputs":["g"],"params":{"group":"all","distance":distance}}
        }))
        .unwrap_err();
        assert!(err.contains("edge [") && err.contains("collapses"), "{err}");
    }
}

#[test]
fn inset_keeps_both_triangles_on_their_planes_at_a_fold() {
    let m = evaluate(json!({
        "m":{"op":"mesh","params":{"vertices":[[0,0,0],[2,0,0],[1,1,0],[1,0,1]],"faces":[[0,1,2],[1,0,3]]}},
        "g":{"op":"select","inputs":["m"],"params":{"group":"fold"}},
        "out":{"op":"inset_faces","inputs":["g"],"params":{"group":"fold","distance":0.25}}
    })).unwrap();
    let corner = m.faces().next().unwrap()[0];
    close_point(
        m.positions()[corner as usize],
        [0.25 * std::f64::consts::SQRT_2, 0., 0.],
    );
    for (face, axis) in m.faces().zip([2, 1]) {
        for &v in face {
            close(m.positions()[v as usize][axis], 0.);
        }
    }
}

fn tapered_walls(width: f64) -> (Arc<Mesh>, Arc<Mesh>) {
    let mut nodes = json!({
        "b":{"op":"box","params":{"size":[width,8,4]}},
        "e":{"op":"extrude_faces","inputs":["b"],"params":{"group":"z_max","distance":3}},
        "out":{"op":"move_faces","inputs":["e"],"params":{"group":"z_max","factors":[0.5,0.5,1]}}
    });
    let before = evaluate(nodes.clone()).unwrap();
    nodes["taper"] = nodes["out"].take();
    nodes["out"] =
        json!({"op":"inset_faces","inputs":["taper"],"params":{"group":"walls","distance":0.5}});
    (before, evaluate(nodes).unwrap())
}

#[test]
fn inset_preserves_volume_on_equally_sloped_walls() {
    let (before, after) = tapered_walls(8.);
    close(solid(&after), solid(&before));
}

#[test]
fn inset_keeps_both_widths_near_unequally_sloped_walls() {
    let (before, after) = tapered_walls(10.);
    let wall = before.group_faces("walls").unwrap()[0] as usize;
    let corner = |m: &Mesh| m.positions()[m.faces().nth(wall).unwrap()[0] as usize];
    let [x, y, z] = corner(&before);
    let [a, b, c] = corner(&after);
    // From the lower left corner the two walls run inward by 2.5 and 2 over a rise of 3.
    for (inward, run) in [(a - x, 2.5_f64), (b - y, 2.)] {
        let slope_length = run.hypot(3.);
        close((run * inward + 3. * (c - z)) / slope_length, 0.5);
        let gap = (3. * inward - run * (c - z)).abs() / slope_length;
        assert!(gap < 0.5 / 10., "wall gap {gap}");
    }
}

#[test]
fn inset_refuses_a_miter_that_loses_its_width() {
    let err = evaluate(json!({
        "m":{"op":"mesh","params":{"vertices":[[0,0,0],[200000000,0,0],[200000000,1,0]],"faces":[[0,1,2]]}},
        "g":{"op":"select","inputs":["m"],"params":{"group":"tip"}},
        "out":{"op":"inset_faces","inputs":["g"],"params":{"group":"tip","distance":0.1}}
    })).unwrap_err();
    assert!(err.contains("width") && err.contains("vertex 0"), "{err}");
}

#[test]
fn centroid_preserves_constant_coordinates_for_bounds_and_pivots() {
    let triangle = evaluate(json!({
        "m":{"op":"mesh","params":{"vertices":[[0,0,0.1],[4,0,0.1],[1,3,0.1]],"faces":[[0,1,2]]}},
        "out":{"op":"select","inputs":["m"],"params":{"group":"flat","bounds":[[-1,-1,0],[5,5,0.1]]}}
    })).unwrap();
    assert_eq!(triangle.group_faces("flat").unwrap(), [0]);
    let z = 999_999_999.9;
    let grid = evaluate(json!({
        "g":{"op":"grid","params":{"x_divisions":100,"y_divisions":100}},
        "t":{"op":"translate","inputs":["g"],"params":{"offset":[0,0,z]}},
        "out":{"op":"move_faces","inputs":["t"],"params":{"group":"surface","factors":[1,1,1000]}}
    }))
    .unwrap();
    assert!(grid.positions().iter().all(|p| p[2] == z));
}

#[test]
fn oblique_angle_at_the_threshold_selects_but_does_not_crease() {
    // The dot product and cross magnitude of the unnormalized normals both equal five.
    let mut nodes = json!({
        "m":{"op":"mesh","params":{"vertices":[[0,0,0],[0,0,1],[-1,2,0],[3,-1,0]],"faces":[[0,1,2],[0,3,1]]}},
        "out":{"op":"select","inputs":["m"],"params":{"group":"pair","normal":[-1,-3,0],"angle":45}}
    });
    let pair = evaluate(nodes.clone()).unwrap();
    assert_eq!(pair.group_faces("pair").unwrap(), [0, 1]);
    nodes["selected"] = nodes["out"].take();
    nodes["out"] = json!({"op":"crease","inputs":["selected"],"params":{"group":"pair","mode":"angle","angle":45}});
    assert!(evaluate(nodes).unwrap_err().contains("no edges"));
}

#[test]
fn move_refuses_only_new_collapses_in_incident_faces() {
    // The second offset flattens a side without making any two corners coincide.
    for (offset, problem) in [([0., 0., -1.], "edge ["), ([1.25, 0., -1.], "face 2")] {
        let err = evaluate(json!({
            "b":{"op":"box"},
            "out":{"op":"move_faces","inputs":["b"],"params":{"group":"z_max","offset":offset}}
        }))
        .unwrap_err();
        assert!(err.contains("collapses") && err.contains(problem), "{err}");
    }
    // The neighboring face was already collinear and has a repeated position.
    let m = evaluate(json!({
        "m":{"op":"mesh","params":{"vertices":[[0,0,0],[1,0,0],[0,1,0],[-1,0,0],[-1,0,0]],"faces":[[0,1,2],[0,3,4]]}},
        "g":{"op":"select","inputs":["m"],"params":{"group":"patch","face_ids":[[0]]}},
        "out":{"op":"move_faces","inputs":["g"],"params":{"group":"patch","offset":[1,0,0]}}
    })).unwrap();
    assert_eq!(m.positions()[0], [1., 0., 0.]);
}

#[test]
fn boss_preserves_the_cap_and_other_groups() {
    let m = evaluate(json!({
        "b":{"op":"box","params":{"size":[4,6,8]}},
        "out":{"op":"extrude_faces","inputs":["b"],"params":{"group":"z_max","distance":2,"walls":"band"}}
    })).unwrap();
    assert_eq!(solid(&m), 4. * 6. * 8. + 4. * 6. * 2.);
    assert_eq!((m.vertex_count(), m.face_count()), (12, 10));
    assert_eq!(m.group_faces("z_max").unwrap(), [1]);
    assert_eq!(m.group_faces("band").unwrap(), [6, 7, 8, 9]);
    assert_eq!(m.group_faces("x_min").unwrap(), [5]);
    assert_eq!(m.bounds().max, [2., 3., 6.]);
    for &i in m.faces().nth(1).unwrap() {
        assert_eq!(m.positions()[i as usize][2], 6.);
    }
    assert_eq!(m.faces().nth(5).unwrap(), [3, 0, 4, 7]);
    assert_eq!(&m.face_normals()[6..], &m.face_normals()[2..6]);
}

#[test]
fn recess_example_has_an_exact_floor_and_inward_walls() {
    let example: Value =
        serde_json::from_str(include_str!("../../../../examples/recess.recipe.json")).unwrap();
    let mut nodes = example["nodes"].clone();
    nodes["out"] = nodes[example["outputs"]["body"].as_str().unwrap()].clone();
    let m = evaluate(nodes).unwrap();
    assert_eq!(solid(&m), 10. * 8. * 4. - 8. * 6. * 2.);
    assert_eq!(
        m.group_faces("floor").unwrap(),
        m.group_faces("z_max").unwrap()
    );
    assert_eq!(m.group_faces("rim").unwrap(), [6, 7, 8, 9]);
    assert_eq!(m.group_faces("walls").unwrap(), [10, 11, 12, 13]);
    assert_eq!(
        &m.positions()[12..],
        &[[-4., -3., 0.], [4., -3., 0.], [4., 3., 0.], [-4., 3., 0.]]
    );
    assert_eq!(m.face_normals()[10], [0., 1., 0.]);
}

#[test]
fn adjacent_faces_share_a_strip_only_in_region_mode() {
    let run = |individual| {
        evaluate(json!({
            "b":{"op":"box"},
            "pair":{"op":"select","inputs":["b"],"params":{"group":"pair","from":"x_max,z_max"}},
            "out":{"op":"extrude_faces","inputs":["pair"],"params":{"group":"pair","distance":1,"individual":individual}}
        })).unwrap()
    };
    let region = run(false);
    assert_eq!((region.vertex_count(), region.face_count()), (14, 12));
    assert!(region.edge_topology().is_closed());
    assert_eq!(region.group_boundary("pair").unwrap().len(), 6);
    let d = 0.5 + 1. / 2_f64.sqrt();
    close_point(region.positions()[9], [d, -0.5, d]);
    let individual = run(true);
    assert_eq!(
        (individual.vertex_count(), individual.face_count()),
        (16, 14)
    );
    assert!(individual.edge_topology().is_closed());
    assert_eq!(individual.group_boundary("pair").unwrap().len(), 8);
    assert_eq!(individual.positions()[9], [0.5, -0.5, 1.5]);
    assert_eq!(individual.positions()[15], [1.5, -0.5, 0.5]);
}

#[test]
fn grid_keeps_an_open_base_and_reuses_interior_vertices() {
    let m = evaluate(json!({
        "g":{"op":"grid","params":{"x_divisions":2,"y_divisions":2,"width":4,"depth":4}},
        "rim":{"op":"inset_faces","inputs":["g"],"params":{"group":"surface","distance":0.5}},
        "out":{"op":"extrude_faces","inputs":["rim"],"params":{"group":"surface","distance":3}}
    }))
    .unwrap();
    assert_eq!(
        m.edge_topology().boundary_loops().unwrap(),
        [vec![0, 1, 2, 5, 8, 7, 6, 3]]
    );
    assert_eq!(m.measure().volume, None);
    assert_eq!((m.vertex_count(), m.face_count()), (25, 20));
    assert_eq!(m.positions()[4], [0., 0., 3.]);
    assert_eq!(m.positions()[17], [-1.5, -1.5, 3.]);
    assert_eq!(m.positions()[18], [0., -1.5, 3.]);
    assert_eq!(m.group_faces("walls").unwrap().len(), 8);

    let sheet = evaluate(json!({
        "g":{"op":"grid","params":{"x_divisions":2}},
        "out":{"op":"extrude_faces","inputs":["g"],"params":{"group":"surface","distance":1}}
    }))
    .unwrap();
    assert_eq!(
        sheet.edge_topology().boundary_loops().unwrap(),
        [vec![0, 1, 2, 5, 4, 3]]
    );
    assert_eq!((sheet.vertex_count(), sheet.face_count()), (12, 8));
}

#[test]
fn inset_offsets_both_rings_and_carries_internal_creases_to_the_new_edges() {
    let m = evaluate(json!({
        "g":{"op":"grid","params":{"width":3,"depth":3,"x_divisions":3,"y_divisions":3}},
        "middle":{"op":"select","inputs":["g"],"params":{"group":"middle","face_ids":[[4]]}},
        "ring":{"op":"select","inputs":["middle"],"params":{"group":"ring","subtract":"middle"}},
        "sharp":{"op":"crease","inputs":["ring"],"params":{"group":"ring","mode":"all"}},
        "out":{"op":"inset_faces","inputs":["sharp"],"params":{"group":"ring","distance":0.25}}
    }))
    .unwrap();
    assert_eq!(m.group_faces("rim").unwrap().len(), 16);
    assert_eq!(m.group_boundary("ring").unwrap().len(), 16);
    assert_eq!(m.positions()[16], [-1.25, -1.25, 0.]);
    assert_eq!(m.positions()[18], [-0.75, -0.75, 0.]);
    assert_eq!(m.faces().nth(4).unwrap(), [5, 6, 10, 9]);
    assert_eq!(m.measure().surface_area, 9.);
    // Eight internal edges move. The sixteen boundary edges each have two descendants.
    assert_eq!(m.creases().len(), 40);
    assert!(!m.creases().iter().any(|c| c.edge == [1, 5]));
    assert!(m.creases().iter().any(|c| c.edge == [17, 18]));
}

#[test]
fn vertex_only_neighbors_have_independent_normals() {
    let m = evaluate(json!({
        "mesh":{"op":"mesh","params":{"vertices":[[0,0,0],[1,0,0],[0,1,0],[0,-2,0],[0,0,3]],"faces":[[0,1,2],[0,3,4]]}},
        "all":{"op":"select","inputs":["mesh"],"params":{"group":"petals"}},
        "out":{"op":"extrude_faces","inputs":["all"],"params":{"group":"petals","distance":1}}
    })).unwrap();
    assert_eq!((m.vertex_count(), m.face_count()), (11, 8));
    assert_eq!(m.positions()[5], [0., 0., 1.]);
    assert_eq!(m.positions()[8], [-1., 0., 0.]);
    assert_eq!(&m.edge_topology().connected_shells()[..2], &[0, 1]);
}

#[test]
fn move_uses_shared_vertices_and_a_single_pivot() {
    let run = |params| {
        evaluate(json!({
            "b":{"op":"box","params":{"size":[2,4,6]}},
            "out":{"op":"move_faces","inputs":["b"],"params":params}
        }))
        .unwrap()
    };
    let m = run(json!({"group":"z_max","offset":[3,-1,0]}));
    assert_eq!(solid(&m), 48.);
    assert_eq!(m.bounds().min, [-1., -3., -3.]);
    assert_eq!(m.bounds().max, [4., 2., 3.]);
    assert_eq!(m.positions()[0], [-1., -2., -3.]);
    assert_eq!(m.faces().nth(2).unwrap(), [0, 1, 5, 4]);
    let centered = run(json!({"group":"z_max","factors":[2,1,3],"angle":90}));
    assert_eq!(centered.positions()[4], [2., -2., 3.]);
    let pivot = run(
        json!({"group":"z_max","factors":[2,1,3],"angle":90,"pivot":[[1,0,0]],"offset":[0,0,1]}),
    );
    assert_eq!(pivot.positions()[4], [3., -4., 10.]);
    let scaled = run(json!({"group":"z_max","factors":[1,2,1],"pivot":[[1e30,0,0]]}));
    assert_eq!(scaled.positions()[4], [-1., -4., 3.]);
}

#[test]
fn deletion_keeps_previously_unused_vertices_but_requires_a_surviving_face() {
    let mut nodes = json!({
        "m":{"op":"mesh","params":{"vertices":[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[3,4,5]],"faces":[[0,1,2],[0,2,3]]}},
        "g":{"op":"select","inputs":["m"],"params":{"group":"cut","face_ids":[[0]]}},
        "out":{"op":"delete_faces","inputs":["g"],"params":{"group":"cut"}}
    });
    let m = evaluate(nodes.clone()).unwrap();
    assert_eq!(
        m.positions(),
        &[[0., 0., 0.], [1., 1., 0.], [0., 1., 0.], [3., 4., 5.]]
    );
    assert_eq!(m.indices(), [0, 1, 2]);
    nodes["g"]["params"]["face_ids"] = json!([[0, 1]]);
    let err = evaluate(nodes).unwrap_err();
    assert!(err.contains("at least one face must remain"), "{err}");
}

#[test]
fn deletion_leaves_one_loop_and_remaps_surviving_edges_and_groups() {
    let m = evaluate(json!({
        "b":{"op":"box"},
        "out":{"op":"delete_faces","inputs":["b"],"params":{"group":"z_max"}}
    }))
    .unwrap();
    assert_eq!(
        m.edge_topology().boundary_loops().unwrap(),
        [vec![4, 7, 6, 5]]
    );
    assert_eq!(m.measure().volume, None);
    assert_eq!(m.group_faces("x_min").unwrap(), [4]);
    assert!(m.group_faces("z_max").unwrap().is_empty());
    let strip = evaluate(json!({
        "g":{"op":"grid","params":{"x_divisions":2}},
        "left":{"op":"select","inputs":["g"],"params":{"group":"left","face_ids":[[0]]}},
        "sharp":{"op":"crease","inputs":["left"],"params":{"group":"left","sharpness":0.6}},
        "out":{"op":"delete_faces","inputs":["sharp"],"params":{"group":"left"}}
    }))
    .unwrap();
    assert_eq!(strip.vertex_count(), 4);
    assert_eq!(strip.indices(), [0, 1, 3, 2]);
    assert_eq!(strip.group_faces("surface").unwrap(), [0]);
    assert_eq!(
        strip.creases(),
        [Crease {
            edge: [0, 2],
            sharpness: 0.6
        }]
    );
}

#[test]
fn crease_angle_is_strict_and_boundary_skips_the_shared_edge() {
    let run = |params| {
        evaluate(json!({
            "b":{"op":"box"},
            "all":{"op":"select","inputs":["b"],"params":{"group":"whole"}},
            "pair":{"op":"select","inputs":["all"],"params":{"group":"pair","from":"x_max, z_max"}},
            "out":{"op":"crease","inputs":["pair"],"params":params}
        }))
    };
    let all = run(json!({"group":"whole","mode":"angle","angle":89})).unwrap();
    assert_eq!(all.creases().len(), 12);
    assert!(
        run(json!({"group":"whole","mode":"angle","angle":90}))
            .unwrap_err()
            .contains("no edges")
    );
    let boundary = run(json!({"group":"pair"})).unwrap();
    assert_eq!(boundary.creases().len(), 6);
    assert!(boundary.creases().iter().all(|c| c.edge != [5, 6]));
    assert_eq!(
        run(json!({"group":"pair","mode":"all"}))
            .unwrap()
            .creases()
            .len(),
        7
    );
}

#[test]
fn selection_composes_filters_and_replaces_in_mesh_order() {
    let cap = evaluate(json!({
        "tube":{"op":"cylinder","params":{"segments":7}},
        "out":{"op":"select","inputs":["tube"],"params":{"group":"cap","normal":[0,0,4],"angle":5}}
    }))
    .unwrap();
    assert_eq!(
        cap.group_faces("cap").unwrap(),
        cap.group_faces("end").unwrap()
    );
    let m = evaluate(json!({
        "b":{"op":"box"},
        "all":{"op":"select","inputs":["b"],"params":{"group":"patch","subtract":"z_min, y_min"}},
        "out":{"op":"select","inputs":["all"],"params":{"group":"patch","from":"patch","face_ids":[[5,1,0,1,2]]}}
    })).unwrap();
    assert_eq!(m.group_faces("patch").unwrap(), [1, 5]);
}

#[test]
fn warped_pentagon_and_detached_triangle_survive_a_chain_of_edits() {
    let mut nodes = json!({
        "seed":{"op":"mesh","params":{"vertices":[[0,0,0],[4,0,0],[5,2,0.5],[2,4,0],[0,2,0],[9,2,1],[8,1,-2],[10,0,0]],
            "faces":[[0,1,2,3,4],[5,6,7]]}},
        "a":{"op":"select","inputs":["seed"],"params":{"group":"fin","bounds":[[2,1,0],[3,2,1]]}},
        "b":{"op":"select","inputs":["a"],"params":{"group":"tip","subtract":"fin"}},
        "c":{"op":"crease","inputs":["b"],"params":{"group":"tip","sharpness":0.75}},
        "d":{"op":"crease","inputs":["c"],"params":{"group":"fin","sharpness":0.5}},
        "e":{"op":"inset_faces","inputs":["d"],"params":{"group":"fin","distance":0.2,"rim":"collar"}},
        "f":{"op":"extrude_faces","inputs":["e"],"params":{"group":"fin","distance":0.3}},
        "g":{"op":"move_faces","inputs":["f"],"params":{"group":"fin","offset":[0.1,0.2,0.3]}},
        "out":{"op":"crease","inputs":["g"],"params":{"group":"fin","sharpness":0}}
    });
    let m = evaluate(nodes.clone()).unwrap();
    assert_eq!(m.group_faces("fin").unwrap(), [0]);
    assert_eq!(m.faces().next().unwrap().len(), 5);
    assert_eq!(m.group_faces("collar").unwrap().len(), 5);
    assert_eq!(m.group_faces("tip").unwrap(), [1]);
    assert_eq!(
        &m.positions()[5..8],
        &[[9., 2., 1.], [8., 1., -2.], [10., 0., 0.]]
    );
    assert_eq!(m.faces().nth(1).unwrap(), [5, 6, 7]);
    assert_eq!(
        m.creases().iter().filter(|c| c.sharpness == 0.75).count(),
        3
    );
    assert_eq!(
        m.creases().iter().filter(|c| c.sharpness == 0.5).count(),
        10
    );
    assert_eq!(m.edge_topology().boundary_loops().unwrap().len(), 2);
    nodes["out"] = json!({"op":"delete_faces","inputs":["g"],"params":{"group":"fin"}});
    let open = evaluate(nodes).unwrap();
    assert_eq!(open.edge_topology().boundary_loops().unwrap().len(), 3);
    assert_eq!(open.creases().len(), 18);
}

#[test]
fn invalid_edits_name_the_problem() {
    let error = |op, params| {
        evaluate(json!({
            "b":{"op":"box"},
            "out":{"op":op,"inputs":["b"],"params":params}
        }))
        .unwrap_err()
    };
    for (op, params) in [
        ("select", json!({"group":"a","subtract":"bad"})),
        ("move_faces", json!({"group":"bad"})),
    ] {
        let reason = error(op, params);
        for name in ["bad", "x_min", "x_max", "y_min", "y_max", "z_min", "z_max"] {
            assert!(reason.contains(name), "{reason}");
        }
    }
    for (op, params, expected) in [
        (
            "select",
            json!({"group":"a","from":"x_min","normal":[0,0,1]}),
            "matched no faces",
        ),
        (
            "select",
            json!({"group":"a","face_ids":[[6]]}),
            "out of bounds",
        ),
        (
            "select",
            json!({"group":"a","face_ids":[[]]}),
            "matched no faces",
        ),
        (
            "inset_faces",
            json!({"group":"z_max","distance":0.6}),
            "collapses",
        ),
        (
            "extrude_faces",
            json!({"group":"z_max","distance":0}),
            "nonzero",
        ),
        (
            "extrude_faces",
            json!({"group":"z_max","distance":1,"walls":"z_min"}),
            "already exists",
        ),
        (
            "crease",
            json!({"group":"z_min","sharpness":-1}),
            "sharpness",
        ),
        (
            "move_faces",
            json!({"group":"z_min","axis":[0,0,0]}),
            "axis",
        ),
    ] {
        let reason = error(op, params);
        assert!(reason.contains(expected), "{reason}");
    }
}
