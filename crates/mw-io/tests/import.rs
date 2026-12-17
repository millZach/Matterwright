use mw_io::{Format, import};
use serde_json::{Value, json};

#[test]
fn obj_names_negative_indices_and_polygon_order() {
    let bytes = b"mtllib shell.mtl
o Shell
v 0 0 0
v 2 0 1
v 3 2 1
v 2 2 1
v 1 3 0
vt 0 0
vn 0 0 1
usemtl Brass
f -5/1/1 -4/1/1 -3/1/1 -2/1/1 -1/1/1
g Tip
f 2//1 4//1 5//1";
    let imported = import(Format::Obj, bytes).unwrap();
    let report = imported.report;
    assert_eq!((report.units, report.up_axis), (None, None));
    assert_eq!(report.source.to_string(), blake3::hash(bytes).to_string());
    for item in [
        "texture coordinates (vt)",
        "normals (vn)",
        "material: Brass",
        "material library: shell.mtl",
    ] {
        assert!(report.dropped.contains(item));
    }
    assert_eq!(imported.parts.len(), 2);
    let shell = &imported.parts[0];
    assert_eq!(shell.name, "Shell");
    assert_eq!(shell.call.op, "mesh");
    assert_eq!(shell.call.params["faces"], json!([[0, 1, 2, 3, 4]]));
    let tip = &imported.parts[1];
    assert_eq!(tip.name, "Tip");
    assert_eq!(
        tip.call.params["vertices"],
        json!([[2., 0., 1.], [2., 2., 1.], [1., 3., 0.]])
    );
}

#[test]
fn obj_faces_continue_after_a_trailing_backslash() {
    for bytes in [
        &b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 \\\n3"[..],
        b"v 0 0 0\r\nv 1 0 0\r\nv 0 1 0\r\nf 1 2 \\\r\n3",
    ] {
        let imported = import(Format::Obj, bytes).unwrap();
        assert_eq!(imported.parts[0].call.params["faces"], json!([[0, 1, 2]]));
    }
}

fn binary_stl() -> Vec<u8> {
    let mut bytes = vec![0; 80];
    bytes[..5].copy_from_slice(b"solid");
    bytes.extend_from_slice(&2u32.to_le_bytes());
    for triangle in [
        [0f32, 0., 0., 1., 0., 0., 0., 1., 0.],
        [-0., 0., 0., 0., 1., 0., 0.00001, 1., 1.],
    ] {
        for value in [0., 0., 1.].into_iter().chain(triangle) {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&0u16.to_le_bytes());
    }
    bytes
}

#[test]
fn stl_only_shares_exact_matches() {
    let text = b"solid Kite
facet normal 0 0 1
outer loop
vertex 0 0 0
vertex 1 0 0
vertex 0 1 0
endloop
endfacet
facet normal 0 0 1
outer loop
vertex -0 0 0
vertex 0 1 0
vertex 0.00001 1 1
endloop
endfacet
endsolid Kite";
    for (bytes, name) in [(text.as_slice(), "Kite"), (binary_stl().as_slice(), "stl")] {
        let result = import(Format::Stl, bytes).unwrap();
        assert_eq!(result.parts[0].name, name);
        assert_eq!(
            result.parts[0].call.params["faces"],
            json!([[0, 1, 2], [0, 2, 3]])
        );
        assert_eq!(result.report.parts[0].vertices, 4);
        assert!(result.report.dropped.contains("facet normals"));
        assert!(result.report.notes[0].contains("merged"));
        assert_eq!((result.report.up_axis, result.report.units), (None, None));
    }
}

const PLY: &str = "ply
format ascii 1.0
comment test
obj_info scanner 3
element vertex 4
property float z
property uchar red
property double x
property float y
property float nx
element face 1
property list uchar int vertex_indices
property list uchar float texcoord
end_header
";

fn binary_ply() -> Vec<u8> {
    let mut bytes = PLY
        .replace("ascii", "binary_little_endian")
        .replace('\n', "\r\n")
        .into_bytes();
    for (x, y) in [(0f64, 0f32), (2., 0.), (2., 3.), (0., 3.)] {
        bytes.extend_from_slice(&7f32.to_le_bytes());
        bytes.push(255);
        bytes.extend_from_slice(&x.to_le_bytes());
        bytes.extend_from_slice(&y.to_le_bytes());
        bytes.extend_from_slice(&0f32.to_le_bytes());
    }
    bytes.push(4);
    for v in 0i32..4 {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    bytes.push(0);
    bytes
}

#[test]
fn ply_property_order_and_polygon_list_in_both_encodings() {
    let text = format!("{PLY}7 255 0 0 0\n7 255 2 0 0\n7 255 2 3 0\n7 255 0 3 0\n4 0 1 2 3 0");
    for bytes in [text.as_bytes(), &binary_ply()] {
        let result = import(Format::Ply, bytes).unwrap();
        assert_eq!(result.parts[0].call.params["faces"], json!([[0, 1, 2, 3]]));
        assert_eq!(
            result.parts[0].call.params["vertices"],
            json!([[0., 0., 7.], [2., 0., 7.], [2., 3., 7.], [0., 3., 7.]])
        );
        for property in [
            "PLY vertex.red",
            "PLY vertex.nx",
            "PLY face.texcoord",
            "PLY obj_info",
        ] {
            assert!(result.report.dropped.contains(property));
        }
        assert_eq!((result.report.units, result.report.up_axis), (None, None));
    }
}

// Construct a GLB independently of the writer, including indexed and
// non-indexed geometry and both node transform encodings.
fn fixture(change: impl FnOnce(&mut Value, &mut Vec<u8>)) -> Vec<u8> {
    let mut bin: Vec<u8> = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    bin.extend_from_slice(&[0, 1, 2, 0]);
    for data in [
        &[0f32, 0., 1., 0., 0., 1., 0., 0., 1.][..],
        &[0., 0., 1., 0., 0., 1.],
        &[0., 1., 2.],
    ] {
        bin.extend(data.iter().flat_map(|x| x.to_le_bytes()));
    }
    let mut root = json!({
        "asset":{"version":"2.0"},
        "scene":0, "scenes":[{"nodes":[0]}],
        "nodes":[{"name":"Body","translation":[10,20,30],"children":[1,2]},
            {"mesh":0,"name":"Wing","matrix":[1,0,0,0,0,1,0,0,0,0,1,0,1,2,3,1]},
            {"mesh":1,"rotation":[0,0,1,0],"scale":[-2,1,1]}],
        "meshes":[{"name":"fallback","primitives":[{"attributes":{"POSITION":0,"NORMAL":2,"TEXCOORD_0":3},"indices":1,"material":0}]},
            {"name":"Tail","primitives":[{"attributes":{"POSITION":0}}]}],
        "buffers":[{"byteLength":bin.len()}],
        "bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":3},
            {"buffer":0,"byteOffset":40,"byteLength":36},{"buffer":0,"byteOffset":76,"byteLength":24},
            {"buffer":0,"byteOffset":100,"byteLength":12}],
        "accessors":[{"bufferView":0,"componentType":5126,"type":"VEC3","count":3,"min":[0,0,0],"max":[1,1,0]},
                     {"bufferView":1,"componentType":5121,"type":"SCALAR","count":3},
                     {"bufferView":2,"componentType":5126,"type":"VEC3","count":3},
                     {"bufferView":3,"componentType":5126,"type":"VEC2","count":3},
                     {"bufferView":4,"componentType":5126,"type":"SCALAR","count":3,"min":[0],"max":[2]}],
        "materials":[{"name":"Clay"}],
        "skins":[{"name":"Hinge","joints":[0]}],
        "animations":[{"name":"Flap","channels":[{"sampler":0,"target":{"node":2,"path":"translation"}}],
            "samplers":[{"input":4,"output":0}]}]
    });
    change(&mut root, &mut bin);
    gltf::binary::Glb {
        header: gltf::binary::Header {
            magic: *b"glTF",
            version: 2,
            length: 0,
        },
        json: serde_json::to_vec(&root).unwrap().into(),
        bin: Some(bin.into()),
    }
    .to_vec()
    .unwrap()
}

#[test]
fn glb_nested_transforms_reflection_and_dropped_assets() {
    let result = import(Format::Glb, &fixture(|_, _| {})).unwrap();
    assert_eq!(result.parts.len(), 2);
    let wing = &result.parts[0];
    assert_eq!(wing.name, "Wing");
    assert_eq!(
        wing.call.params["vertices"],
        json!([[11., -33., 22.], [12., -33., 22.], [11., -33., 23.]])
    );
    let tail = &result.parts[1];
    assert_eq!(tail.name, "Tail");
    assert_eq!(
        tail.call.params["vertices"],
        json!([[10., -30., 20.], [12., -30., 20.], [10., -30., 19.]])
    );
    assert_eq!(tail.call.params["faces"], json!([[0, 2, 1]]));
    for item in [
        "material: Clay",
        "NORMAL",
        "TEXCOORD_0",
        "skin: Hinge",
        "animation: Flap",
        "node: Body",
        "mesh name: fallback",
    ] {
        assert!(result.report.dropped.contains(item));
    }
}

fn fails(format: Format, data: &[u8], reason: &str) {
    let error = import(format, data).unwrap_err();
    assert!(error.contains(reason), "{error} should contain {reason}");
}

#[test]
fn a_sparse_accessor_blocks_only_data_that_is_read() {
    let sparse = json!({"componentType":5126,"type":"VEC3","count":3,"min":[0,0,0],"max":[1,1,0],
        "sparse":{"count":1,"indices":{"bufferView":1,"componentType":5121},"values":{"bufferView":0}}});
    let morph = fixture(|r, _| {
        r["accessors"].as_array_mut().unwrap().push(sparse.clone());
        r["meshes"][0]["primitives"][0]["targets"] = json!([{"POSITION":5}]);
    });
    let dropped = import(Format::Glb, &morph).unwrap().report.dropped;
    assert!(dropped.contains("morph targets: fallback"));
    let drawn = fixture(|r, _| {
        r["accessors"].as_array_mut().unwrap().push(sparse.clone());
        r["meshes"][1]["primitives"][0]["attributes"]["POSITION"] = json!(5);
    });
    fails(Format::Glb, &drawn, "sparse");
}

#[test]
fn shared_positions_only_contribute_drawn_vertices_to_each_part() {
    let bytes = fixture(|r, bin| {
        *bin = [
            0f32, 0., 0., 1., 0., 0., 0., 1., 0., 50., 0., 0., 51., 0., 0., 50., 1., 0., 99., 0.,
            0.,
        ]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
        bin.extend([0, 1, 2, 0, 3, 4, 5, 0]);
        r["buffers"][0]["byteLength"] = json!(bin.len());
        r["bufferViews"] =
            json!([{"buffer":0,"byteLength":84},{"buffer":0,"byteOffset":84,"byteLength":8}]);
        r["accessors"] = json!([
            {"bufferView":0,"componentType":5126,"type":"VEC3","count":7,"min":[0,0,0],"max":[99,1,0]},
            {"bufferView":1,"componentType":5121,"type":"SCALAR","count":3},
            {"bufferView":1,"componentType":5121,"type":"SCALAR","count":3,"byteOffset":4}
        ]);
        r["nodes"] = json!([{"mesh":0},{"mesh":1}]);
        r["scenes"][0]["nodes"] = json!([0, 1]);
        r["meshes"] = json!([
            {"primitives":[{"attributes":{"POSITION":0},"indices":1}]},
            {"primitives":[{"attributes":{"POSITION":0},"indices":2}]}
        ]);
        r["animations"] = json!([]);
    });
    let imported = import(Format::Glb, &bytes).unwrap();
    assert_eq!(imported.parts.len(), 2);
    for (part, x) in imported.parts.iter().zip([0., 50.]) {
        assert_eq!(
            part.call.params["vertices"],
            json!([[x, 0., 0.], [x + 1., 0., 0.], [x, 0., 1.]])
        );
        assert_eq!(part.call.params["faces"], json!([[0, 1, 2]]));
    }
    assert!(
        imported
            .report
            .dropped
            .contains("unused vertices in POSITION accessor #0: 1")
    );
}

#[test]
fn omitted_instances_are_reported_even_when_the_mesh_is_used() {
    let bytes = fixture(|r, _| {
        r["nodes"].as_array_mut().unwrap().extend([
            json!({"mesh":0,"name":"wheel","translation":[4,5,6]}),
            json!({"mesh":1}),
        ]);
        r["scenes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"backup","nodes":[3]}));
    });
    let imported = import(Format::Glb, &bytes).unwrap();
    assert_eq!(imported.parts.len(), 2);
    assert!(imported.report.dropped.contains("node #3: wheel"));
    assert!(imported.report.dropped.contains("node #4: unnamed"));
}

#[test]
fn omitted_nodes_keep_distinct_indices_even_with_the_same_name() {
    let bytes = fixture(|r, _| {
        for x in [123, 124] {
            r["nodes"]
                .as_array_mut()
                .unwrap()
                .push(json!({"mesh":0,"name":"stand","translation":[x,0,0]}));
        }
    });
    let dropped = import(Format::Glb, &bytes).unwrap().report.dropped;
    assert!(dropped.contains("node #3: stand"));
    assert!(dropped.contains("node #4: stand"));
}

#[test]
fn positional_primitives_cannot_hide_wrapping_references() {
    let bytes = fixture(|r, _| {
        r["meshes"][0]["primitives"][0] =
            json!([{"POSITION":4294967296u64,"NORMAL":2},null,null,1,0,4,null]);
    });
    fails(Format::Glb, &bytes, "object");
}

#[test]
fn explicit_indices_cannot_use_the_reserved_maximum() {
    let bytes = fixture(|r, bin| {
        r["scenes"][0]["nodes"] = json!([1]);
        r["meshes"][0]["primitives"][0]["attributes"] = json!({"POSITION":0});
        r["accessors"][0]["count"] = json!(256);
        r["bufferViews"][0]["byteOffset"] = json!(bin.len());
        r["bufferViews"][0]["byteLength"] = json!(256 * 12);
        bin[38] = 255;
        bin.extend_from_within(0..24);
        bin.resize(bin.len() + 253 * 12, 0);
        bin.extend_from_within(24..36);
        r["buffers"][0]["byteLength"] = json!(bin.len());
    });
    fails(Format::Glb, &bytes, "reserved");
}

#[test]
fn glb_references_and_codes_cannot_wrap_to_valid_values() {
    let wrap = 1u64 << 32;
    for path in [
        "/meshes/0/primitives/0/attributes/POSITION",
        "/nodes/2/mesh",
        "/accessors/0/componentType",
    ] {
        let bytes = fixture(|r, _| {
            let value = r.pointer_mut(path).unwrap();
            *value = json!(wrap + value.as_u64().unwrap());
        });
        fails(Format::Glb, &bytes, "out of range");
    }
    let bytes = fixture(|r, _| {
        r["nodes"][0]["translation"][0] = json!(wrap);
        r["extras"] = json!({"mesh":wrap});
    });
    import(Format::Glb, &bytes).unwrap();
}

#[test]
fn invalid_counts_references_and_coordinates() {
    fails(Format::Obj, b"v 0 0 0\nf -1 1 2", "out of range");
    fails(Format::Obj, b"v 0 NaN 0", "finite");
    fails(Format::Stl, &binary_stl()[..100], "truncated");
    fails(
        Format::Stl,
        b"solid a\nfacet normal 0 1 0\nouter loop\n",
        "truncated",
    );
    let mut stl = binary_stl();
    stl[80..84].copy_from_slice(&u32::MAX.to_le_bytes());
    fails(Format::Stl, &stl, "count");
    let mut ply = binary_ply();
    ply.pop();
    fails(Format::Ply, &ply, "truncated");
    fails(
        Format::Ply,
        PLY.replace("vertex 4", "vertex 4294967295").as_bytes(),
        "count",
    );
    fails(
        Format::Ply,
        format!("{PLY}0 1 0 1 0\n0 1 0 1 0\n0 1 0 1 0\n0 1 0 1 0\n3 0 1 4 0").as_bytes(),
        "out of range",
    );
    fails(Format::Glb, &fixture(|_, _| {})[..12], "length");
    fails(Format::Glb, &fixture(|_, b| b[36] = 3), "out of range");
    fails(
        Format::Glb,
        &fixture(|_, b| b[..4].copy_from_slice(&f32::NAN.to_le_bytes())),
        "finite",
    );
    fails(
        Format::Glb,
        &fixture(|r, _| r["meshes"][0]["primitives"][0]["attributes"]["POSITION"] = json!(9)),
        "accessor index",
    );
    fails(
        Format::Glb,
        &fixture(|r, _| r["accessors"][0]["count"] = json!(u64::MAX)),
        "count",
    );
    fails(
        Format::Glb,
        &fixture(|r, _| r["accessors"][1]["count"] = json!(0)),
        "count",
    );
    fails(
        Format::Glb,
        &fixture(|r, _| r["nodes"][1]["children"] = json!([0])),
        "cycle",
    );
}
