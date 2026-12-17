use crate::{
    Result,
    import::{Builder, Geometry},
};
use gltf::{
    Document, Mesh, Primitive, Semantic,
    accessor::{DataType, Dimensions},
    mesh::Mode,
};
use mw_geom::Point;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Extras keys this crate writes for face groups and reads back.
pub(crate) const FACE_GROUP: &str = "face_group";
pub(crate) const EMPTY_GROUPS: &str = "empty_groups";

// gltf-json narrows these indices and numeric codes with `as u32`. Limit
// the check to those fields so even integer-valued coordinates pass through.
fn check_references(field: &str, value: &Value) -> Result<()> {
    match value {
        Value::Object(map) => {
            for (key, v) in map {
                if key != "extras" && key != "extensions" {
                    let semantic = matches!(field, "attributes" | "targets");
                    check_references(if semantic { field } else { key }, v)?;
                }
            }
        }
        Value::Array(items) => {
            // Serde also accepts structs as positional arrays, losing the keys
            // checked below. Core glTF arrays never contain arrays themselves.
            if items.iter().any(Value::is_array)
                || matches!(
                    field,
                    "root"
                        | "asset"
                        | "sparse"
                        | "indices"
                        | "values"
                        | "target"
                        | "orthographic"
                        | "perspective"
                        | "pbrMetallicRoughness"
                )
                || field.ends_with("Texture")
            {
                return Err(format!(
                    "expected a glTF object in {field}, got a positional array"
                ));
            }
            for item in items {
                check_references(field, item)?;
            }
        }
        Value::Number(n) if n.as_u64().is_some_and(|v| v > u32::MAX.into()) => {
            let reference =
                matches!(
                    field,
                    "scene" | "nodes" | "children" | "camera" | "mesh" | "skin"
                ) || matches!(
                    field,
                    "attributes" | "indices" | "targets" | "material" | "mode"
                ) || matches!(field, "buffer" | "bufferView" | "target" | "componentType")
                    || matches!(field, "joints" | "skeleton" | "inverseBindMatrices")
                    || matches!(
                        field,
                        "node" | "input" | "output" | "sampler" | "source" | "index"
                    )
                    || matches!(field, "magFilter" | "minFilter" | "wrapS" | "wrapT");
            if reference {
                return Err(format!("glTF {field} index or code out of range"));
            }
        }
        _ => {}
    }
    Ok(())
}

// The reader borrows the BIN chunk. Check lengths before Glb subtracts the
// header size, and POSITION references before gltf-json validates their min/max.
pub(crate) fn open(bytes: &[u8]) -> Result<(Document, &[u8])> {
    if bytes.len() < 12
        || bytes[8..12] != (bytes.len() as u32).to_le_bytes()
        || bytes.len() > u32::MAX as usize
    {
        return Err("truncated GLB or incorrect file length".into());
    }
    let glb = gltf::binary::Glb::from_slice(bytes).map_err(|e| format!("GLB header: {e}"))?;
    let bin = glb.bin.ok_or("missing GLB binary chunk")?;
    if glb.json.len() % 4 != 0
        || bin.len() % 4 != 0
        || bytes.len() != 28 + glb.json.len() + bin.len()
    {
        return Err("misaligned or unexpected GLB chunk".into());
    }
    check_references(
        "root",
        &serde_json::from_slice(&glb.json).map_err(|e| format!("glTF JSON: {e}"))?,
    )?;
    let root: gltf::json::Root =
        serde_json::from_slice(&glb.json).map_err(|e| format!("glTF JSON: {e}"))?;
    if root.asset.version != "2.0" {
        return Err("expected glTF 2.0".into());
    }
    for mesh in &root.meshes {
        for p in &mesh.primitives {
            if p.attributes
                .values()
                .any(|a| a.value() >= root.accessors.len())
            {
                return Err("glTF attribute accessor index out of range".into());
            }
        }
    }
    for node in &root.nodes {
        if node.matrix.is_some()
            && (node.translation.is_some() || node.scale.is_some() || node.rotation.is_some())
        {
            return Err("glTF node has both a matrix and a TRS transform".into());
        }
    }
    let doc = Document::from_json(root).map_err(|e| format!("invalid glTF: {e}"))?;
    let [buffer] = doc.as_json().buffers.as_slice() else {
        return Err("expected one embedded GLB buffer".into());
    };
    let length = buffer.byte_length.0 as usize;
    if buffer.uri.is_some() || length > bin.len() || bin.len() - length > 3 {
        return Err("expected an embedded GLB buffer with matching byteLength".into());
    }
    for view in doc.views() {
        if view.length() == 0
            || view
                .offset()
                .checked_add(view.length())
                .is_none_or(|end| end > length)
        {
            return Err(format!(
                "glTF buffer view {} exceeds binary data or is empty",
                view.index()
            ));
        }
    }
    // Only attributes and indices are read. Morph targets, skins and animation
    // are reported as dropped, so a sparse accessor there does not block the file.
    let mut read = vec![false; doc.accessors().len()];
    for mesh in doc.meshes() {
        for p in mesh.primitives() {
            for a in p.attributes().map(|(_, a)| a).chain(p.indices()) {
                read[a.index()] = true;
            }
        }
    }
    for a in doc.accessors() {
        if a.sparse().is_some() {
            if read[a.index()] {
                return Err("sparse glTF accessors are unsupported".into());
            }
            continue;
        }
        let view = a.view().ok_or("missing glTF accessor buffer view")?;
        let stride = view.stride().unwrap_or(a.size());
        let end = a
            .count()
            .checked_sub(1)
            .and_then(|n| n.checked_mul(stride))
            .and_then(|n| n.checked_add(a.offset()))
            .and_then(|n| n.checked_add(a.size()));
        if stride < a.size() || end.is_none_or(|end| end > view.length()) {
            return Err(format!(
                "invalid glTF accessor {} count, offset or stride",
                a.index()
            ));
        }
    }
    let mut checked = vec![false; doc.accessors().len()];
    for mesh in doc.meshes() {
        for p in mesh.primitives() {
            let pos = p.get(&Semantic::Positions).ok_or("missing POSITION")?;
            if pos.dimensions() != Dimensions::Vec3
                || pos.data_type() != DataType::F32
                || pos.normalized()
            {
                return Err("expected float32 VEC3 for POSITION".into());
            }
            for (semantic, a) in p.attributes() {
                if a.count() != pos.count() {
                    return Err("glTF attribute count mismatch".into());
                }
                if a.data_type() == DataType::F32 && !checked[a.index()] {
                    checked[a.index()] = true;
                    let view = a.view().ok_or("missing glTF accessor buffer view")?;
                    let start = view.offset() + a.offset();
                    let stride = view.stride().unwrap_or(a.size());
                    for (i, row) in bin[start..].chunks(stride).take(a.count()).enumerate() {
                        if row[..a.size()]
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .any(|&b| !f32::from_le_bytes(b).is_finite())
                        {
                            return Err(format!(
                                "non-finite {} at element {i}",
                                semantic.to_string()
                            ));
                        }
                    }
                }
            }
            if let Some(i) = p.indices()
                && (i.dimensions() != Dimensions::Scalar
                    || i.normalized()
                    || !matches!(i.data_type(), DataType::U8 | DataType::U16 | DataType::U32))
            {
                return Err("expected unsigned scalar glTF indices".into());
            }
        }
    }
    let start = bytes.len() - bin.len();
    Ok((doc, &bytes[start..start + length]))
}

pub(crate) fn extras(raw: &gltf::json::Extras) -> Result<Value> {
    raw.as_ref().map_or(Ok(Value::Null), |x| {
        serde_json::from_str(x.get()).map_err(|e| format!("invalid extras: {e}"))
    })
}

// Name each extras key that import leaves behind. Face groups get their own entries.
fn dropped_extras(kind: &str, raw: &gltf::json::Extras, out: &mut Builder) -> Result<Value> {
    let value = extras(raw)?;
    match &value {
        Value::Null => {}
        Value::Object(map) => {
            for key in map
                .keys()
                .filter(|k| *k != FACE_GROUP && *k != EMPTY_GROUPS)
            {
                out.dropped(format!("{kind} extras: {key}"));
            }
        }
        _ => out.dropped(format!("{kind} extras")),
    }
    Ok(value)
}

fn active_scene(doc: &Document) -> Option<gltf::Scene<'_>> {
    doc.default_scene().or_else(|| doc.scenes().next())
}

type Matrix = [[f64; 4]; 4];
const IDENTITY: Matrix = [
    [1., 0., 0., 0.],
    [0., 1., 0., 0.],
    [0., 0., 1., 0.],
    [0., 0., 0., 1.],
];

fn compose(parent: Matrix, local: [[f32; 4]; 4]) -> Result<Matrix> {
    let world: Matrix = std::array::from_fn(|col| {
        std::array::from_fn(|row| {
            (0..4)
                .map(|k| parent[k][row] * f64::from(local[col][k]))
                .sum()
        })
    });
    if !world.iter().flatten().all(|x| x.is_finite()) || world.map(|c| c[3]) != [0., 0., 0., 1.] {
        return Err("expected a finite affine glTF transform".into());
    }
    Ok(world)
}

pub(crate) struct Instance<'a> {
    pub name: String,
    pub node: Option<gltf::Node<'a>>,
    pub mesh: Mesh<'a>,
    matrix: Matrix,
}

impl Instance<'_> {
    pub fn position(&self, p: [f32; 3]) -> Result<Point> {
        let m = &self.matrix;
        let [x, y, z]: Point = std::array::from_fn(|i| {
            m[3][i] + (0..3).map(|k| f64::from(p[k]) * m[k][i]).sum::<f64>()
        });
        if ![x, y, z].iter().all(|v| v.is_finite()) {
            return Err("non-finite glTF position".into());
        }
        Ok([x, -z, y])
    }
    pub fn mirrored(&self) -> bool {
        let [[a, b, c, _], [d, e, f, _], [g, h, i, _], _] = self.matrix;
        a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g) < 0.
    }
}

// Iterative traversal preserves root and child order and bounds stack use.
pub(crate) fn instances(doc: &Document) -> Result<(Vec<Instance<'_>>, Vec<bool>)> {
    if doc.nodes().len() == 0 && doc.scenes().len() == 0 {
        let meshes = doc
            .meshes()
            .map(|mesh| Instance {
                name: mesh
                    .name()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("mesh_{}", mesh.index())),
                node: None,
                mesh,
                matrix: IDENTITY,
            })
            .collect();
        return Ok((meshes, Vec::new()));
    }
    let scene = active_scene(doc);
    let roots = if let Some(s) = &scene {
        s.nodes().collect::<Vec<_>>()
    } else {
        let children: BTreeSet<_> = doc
            .nodes()
            .flat_map(|n| n.children().map(|c| c.index()))
            .collect();
        doc.nodes()
            .filter(|n| !children.contains(&n.index()))
            .collect()
    };
    let mut stack: Vec<_> = roots
        .into_iter()
        .rev()
        .map(|node| (node, IDENTITY))
        .collect();
    let mut seen = vec![false; doc.nodes().len()];
    let mut result = Vec::new();
    let mut name_bytes = 0usize;
    while let Some((node, parent)) = stack.pop() {
        if std::mem::replace(&mut seen[node.index()], true) {
            return Err("cycle or repeated node in glTF scene".into());
        }
        let matrix = compose(parent, node.transform().matrix())?;
        let base = stack.len();
        stack.extend(node.children().map(|child| (child, matrix)));
        stack[base..].reverse();
        if let Some(mesh) = node.mesh() {
            let name = node
                .name()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| mesh.name().filter(|s| !s.trim().is_empty()));
            name_bytes += name.map_or(0, str::len);
            if name_bytes > 16 * 1024 * 1024 {
                return Err("expanded glTF part names exceed 16 MiB".into());
            }
            let name = name
                .map(str::to_owned)
                .unwrap_or_else(|| format!("node_{}", node.index()));
            result.push(Instance {
                name,
                node: Some(node),
                mesh,
                matrix,
            });
        }
    }
    if scene.is_none() && seen.contains(&false) {
        return Err("cycle in glTF hierarchy".into());
    }
    Ok((result, seen))
}

pub(crate) fn triangles(
    p: &Primitive<'_>,
    bin: &[u8],
    mut push: impl FnMut([u32; 3]) -> Result<()>,
) -> Result<()> {
    let count = p
        .get(&Semantic::Positions)
        .ok_or("missing POSITION")?
        .count();
    let reader = p.reader(|_| Some(bin));
    let reserved = match p.indices().map(|a| a.data_type()) {
        Some(DataType::U8) => u32::from(u8::MAX),
        Some(DataType::U16) => u32::from(u16::MAX),
        _ => u32::MAX,
    };
    let indexed = reader.read_indices().map(|i| i.into_u32());
    let range = if indexed.is_none() {
        0..count as u32
    } else {
        0..0
    };
    let indices = indexed.into_iter().flatten().chain(range).map(|i| {
        if i == reserved {
            Err(format!("reserved glTF vertex index {i}"))
        } else if i as usize >= count {
            Err(format!("glTF vertex index {i} out of range"))
        } else {
            Ok(i)
        }
    });
    let mode = p.mode();
    let mut last = [0; 2];
    let mut n = 0;
    for index in indices {
        let i = index?;
        match mode {
            Mode::Triangles => {
                if n % 3 == 2 {
                    push([last[0], last[1], i])?;
                } else {
                    last[n % 3] = i;
                }
            }
            Mode::TriangleStrip | Mode::TriangleFan => {
                if n >= 2 {
                    let [a, b] = last;
                    push(if mode == Mode::TriangleStrip && n % 2 == 1 {
                        [b, a, i]
                    } else {
                        [a, b, i]
                    })?;
                }
                if mode == Mode::TriangleStrip || n == 0 {
                    last[0] = if n == 0 { i } else { last[1] };
                }
                last[1] = i;
            }
            _ => return Err(format!("glTF primitive {mode:?} is not a triangle surface")),
        }
        n += 1;
    }
    if n < 3 || (mode == Mode::Triangles && n % 3 != 0) {
        return Err(format!("invalid glTF triangle index count {n}"));
    }
    Ok(())
}

fn discarded(doc: &Document, seen: &[bool], out: &mut Builder) -> Result<()> {
    let named = |kind: &str, name: Option<&str>, id: usize| {
        format!(
            "{kind}: {}",
            name.map(str::to_owned).unwrap_or_else(|| format!("#{id}"))
        )
    };
    for m in doc.materials() {
        out.dropped(named("material", m.name(), m.index().unwrap_or_default()));
    }
    for t in doc.textures() {
        out.dropped(named("texture", t.name(), t.index()));
    }
    for i in doc.images() {
        out.dropped(named("image", i.name(), i.index()));
    }
    for s in doc.skins() {
        out.dropped(named("skin", s.name(), s.index()));
    }
    for a in doc.animations() {
        out.dropped(named("animation", a.name(), a.index()));
    }
    for c in doc.cameras() {
        out.dropped(named("camera", c.name(), c.index()));
    }
    for e in doc.extensions_used() {
        out.dropped(format!("extension: {e}"));
    }
    dropped_extras("file", &doc.as_json().extras, out)?;
    dropped_extras("asset", &doc.as_json().asset.extras, out)?;
    for scene in doc.scenes() {
        dropped_extras("scene", scene.extras(), out)?;
    }
    for node in doc.nodes() {
        dropped_extras("node", node.extras(), out)?;
        if node.mesh().is_some() {
            if !seen[node.index()] {
                let name = node
                    .name()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("unnamed");
                out.dropped(format!("node #{}: {name}", node.index()));
            }
        } else if let Some(name) = node.name() {
            out.dropped(format!("node: {name}"));
        }
    }
    for mesh in doc.meshes() {
        for p in mesh.primitives() {
            for (semantic, _) in p.attributes() {
                if semantic != Semantic::Positions {
                    out.dropped(semantic.to_string());
                }
            }
            if p.morph_targets().len() > 0 {
                out.dropped(named("morph targets", mesh.name(), mesh.index()));
            }
            if let Some(group) = dropped_extras("primitive", p.extras(), out)?[FACE_GROUP].as_str()
            {
                out.dropped(format!("face group: {group}"));
            }
        }
        if let Some(groups) = dropped_extras("mesh", mesh.extras(), out)?[EMPTY_GROUPS].as_array() {
            for group in groups.iter().filter_map(Value::as_str) {
                out.dropped(format!("face group: {group}"));
            }
        }
    }
    Ok(())
}

pub(crate) fn read(bytes: &[u8], out: &mut Builder) -> Result<()> {
    let (doc, bin) = open(bytes)?;
    let (instances, seen) = instances(&doc)?;
    discarded(&doc, &seen, out)?;
    out.note("Baked node transforms and rotated +Y up to +Z up in meters.");
    let used: BTreeSet<_> = instances.iter().map(|i| i.mesh.index()).collect();
    let active = active_scene(&doc).map(|s| s.index());
    for s in doc.scenes().filter(|s| Some(s.index()) != active) {
        out.dropped(format!(
            "scene #{}: {}",
            s.index(),
            s.name().unwrap_or("unnamed")
        ));
    }
    for m in doc.meshes().filter(|m| !used.contains(&m.index())) {
        out.dropped(format!(
            "mesh #{}: {}",
            m.index(),
            m.name().unwrap_or("unnamed")
        ));
    }
    // Bound instancing and reused accessors before expanding to JSON calls.
    let mut remaining = 16_000_000usize;
    // Each source index records its most recent instance and local vertex.
    // The keys also tell us which positions no active instance ever drew.
    let mut remaps = BTreeMap::new();
    for (id, instance) in instances.into_iter().enumerate() {
        if let Some(label) = instance.mesh.name()
            && instance.name != label
        {
            out.dropped(format!("mesh name: {label}"));
        }
        let mut geometry = Geometry::default();
        let mirrored = instance.mirrored();
        for p in instance.mesh.primitives() {
            let accessor = p.get(&Semantic::Positions).ok_or("missing POSITION")?;
            let remap = remaps.entry(accessor.index()).or_insert_with(HashMap::new);
            let positions = p
                .reader(|_| Some(bin))
                .read_positions()
                .ok_or("invalid GLB positions")?;
            triangles(&p, bin, |mut face| {
                remaining = remaining
                    .checked_sub(3)
                    .ok_or("expanded GLB exceeds import limit")?;
                for v in &mut face {
                    if let Some(&(owner, local)) = remap.get(v)
                        && owner == id
                    {
                        *v = local;
                        continue;
                    }
                    remaining = remaining
                        .checked_sub(3)
                        .ok_or("expanded GLB exceeds import limit")?;
                    let pos = positions
                        .clone()
                        .nth(*v as usize)
                        .ok_or("invalid GLB position index")?;
                    let local = geometry.points.len() as u32;
                    geometry.points.push(instance.position(pos)?);
                    remap.insert(*v, (id, local));
                    *v = local;
                }
                if mirrored {
                    face.swap(1, 2);
                }
                geometry.faces.push(face.to_vec());
                Ok(())
            })?;
        }
        out.part(&instance.name, geometry)?;
    }
    for (index, remap) in remaps {
        let unused = doc.as_json().accessors[index].count.0 as usize - remap.len();
        if unused > 0 {
            out.dropped(format!(
                "unused vertices in POSITION accessor #{index}: {unused}"
            ));
        }
    }
    Ok(())
}
