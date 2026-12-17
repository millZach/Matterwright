use crate::{
    Result,
    glb::{EMPTY_GROUPS, FACE_GROUP},
    normals,
    verify::{ExportReport, verify_glb},
};
use mw_core::{Id, Settings};
use mw_geom::{Mesh, Point};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub struct Part<'a> {
    pub name: &'a str,
    pub node: Id,
    pub mesh: &'a Mesh,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct ExportOptions {
    /// An explicit conversion overrides the scene label.
    pub meters_per_unit: Option<f64>,
    /// None uses flat triangle normals.
    pub smooth_angle_degrees: Option<f64>,
}

#[derive(Debug)]
pub struct Export {
    pub bytes: Vec<u8>,
    pub report: ExportReport,
}

/// Meters in one unit of a label that GLB export knows.
pub fn meters_per_unit(label: &str) -> Option<f64> {
    Some(match label {
        "m" => 1.,
        "mm" => 0.001,
        "cm" => 0.01,
        "km" => 1000.,
        "in" => 0.0254,
        "ft" => 0.3048,
        _ => return None,
    })
}

impl ExportOptions {
    pub(crate) fn scale(self, settings: &Settings) -> Result<f64> {
        let label = &settings.units;
        let scale = self
            .meters_per_unit
            .or_else(|| meters_per_unit(label))
            .ok_or_else(|| format!("unknown units '{label}', supply meters_per_unit"))?;
        if !scale.is_finite() || scale <= 0. {
            return Err("meters_per_unit must be finite and positive".into());
        }
        Ok(scale)
    }
}

fn y_up([x, y, z]: Point) -> Point {
    [x, z, -y]
}

pub(crate) struct Frame {
    origin: Point,
    scale: f64,
}

impl Frame {
    pub fn new(mesh: &Mesh, scale: f64) -> Result<Self> {
        let b = mesh.bounds();
        // Subtract the *stored* translation. Its rounding residual belongs in
        // local positions, otherwise even a tiny object can move significantly.
        let origin =
            std::array::from_fn(|i| f64::from((b.min[i].midpoint(b.max[i]) * scale) as f32));
        if !origin.iter().all(|x| x.is_finite()) {
            return Err("translation exceeds float32 meters".into());
        }
        Ok(Self { origin, scale })
    }

    fn local(&self, p: Point) -> Result<Point> {
        let local = std::array::from_fn(|i| f64::from((p[i] * self.scale - self.origin[i]) as f32));
        if !local.iter().all(|x| x.is_finite()) {
            return Err("position exceeds float32 meters".into());
        }
        Ok(local)
    }

    pub fn worst_error(&self, mesh: &Mesh) -> Result<f64> {
        let mut worst = 0f64;
        for &p in mesh.positions() {
            let q = self.local(p)?;
            let error = (0..3).fold(0f64, |d, i| {
                d.hypot((q[i] + self.origin[i]) / self.scale - p[i])
            });
            if !error.is_finite() {
                return Err("non-finite position after unit conversion".into());
            }
            worst = worst.max(error);
        }
        Ok(worst)
    }
}

pub(crate) struct Groups<'a> {
    pub names: Vec<Option<&'a str>>,
    pub counts: Vec<usize>,
    pub owners: Vec<usize>,
}

impl<'a> Groups<'a> {
    pub fn new(mesh: &'a Mesh) -> Self {
        let mut names: Vec<_> = mesh
            .face_groups()
            .keys()
            .map(|s| Some(s.as_str()))
            .collect();
        let mut owners = vec![names.len(); mesh.face_count()];
        for (group, faces) in mesh.face_groups().values().enumerate() {
            for &face in faces {
                let owner = &mut owners[face as usize];
                *owner = (*owner).min(group);
            }
        }
        names.push(None);
        let mut counts = vec![0; names.len()];
        for (&group, w) in owners.iter().zip(mesh.face_offsets().windows(2)) {
            counts[group] += (w[1] - w[0] - 2) as usize;
        }
        Self {
            names,
            counts,
            owners,
        }
    }
}

/// One stored vertex: a float32 position followed by a float32 normal.
const VERTEX_BYTES: usize = 24;
const NORMAL_OFFSET: usize = 12;

#[derive(Default)]
struct Writer {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    nodes: Vec<Value>,
    meshes: Vec<Value>,
}

impl Writer {
    fn accessor(&mut self, accessor: Value) -> usize {
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    fn part(&mut self, part: Part<'_>, scale: f64, options: ExportOptions) -> Result<()> {
        let mesh = part.mesh;
        if mesh.face_count() == 0 {
            return Err("cannot export a mesh without faces".into());
        }
        let frame = Frame::new(mesh, scale)?;
        let groups = Groups::new(mesh);
        let smooth = options
            .smooth_angle_degrees
            .map(|angle| normals::smooth(mesh, angle))
            .transpose()?;
        // Allocate one index range per group, then fill all of them in face order.
        let index_start = self.bin.len();
        let mut cursors = Vec::new();
        for count in &groups.counts {
            cursors.push(self.bin.len());
            let end = count
                .checked_mul(12)
                .and_then(|n| n.checked_add(self.bin.len()))
                .filter(|&n| n <= u32::MAX as usize)
                .ok_or("GLB index data exceeds file length limit")?;
            self.bin.resize(end, 0);
        }
        let start = self.bin.len();
        let index_view = self.views.len();
        self.views.push(json!({"buffer":0,"byteOffset":index_start,"byteLength":start-index_start,"target":34963}));
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        let mut last_emitted = vec![u32::MAX; mesh.vertex_count()];
        for triangle in mesh.triangulate()? {
            let face = triangle.face as usize;
            let offsets = &mesh.face_offsets()[face..];
            let polygon = &mesh.indices()[offsets[0] as usize..offsets[1] as usize];
            let source = triangle.indices.map(|i| mesh.positions()[i as usize]);
            let [a, b, c] = source;
            let points = [frame.local(a)?, frame.local(b)?, frame.local(c)?];
            let flat = oriented_normal(source, points).map_err(|_| {
                format!("face {face}: degenerate or reversed triangle at float32 precision")
            })?;
            let cursor = &mut cursors[groups.owners[face]];
            for (v, p) in triangle.indices.into_iter().zip(points) {
                let normal = match &smooth {
                    None => flat,
                    Some(values) => {
                        let i = polygon.iter().position(|&j| j == v).unwrap();
                        values.corners[offsets[0] as usize + i]
                    }
                };
                let normal = packed(y_up(normal));
                // Reuse a source vertex while its normal is unchanged. Never
                // identify different vertices just because they coincide.
                let previous = &mut last_emitted[v as usize];
                if *previous == u32::MAX
                    || smooth.as_ref().is_some_and(|s| s.split[v as usize])
                    || {
                        let n = start + VERTEX_BYTES * *previous as usize + NORMAL_OFFSET;
                        self.bin[n..n + normal.len()] != normal
                    }
                {
                    if self.bin.len() > u32::MAX as usize - VERTEX_BYTES {
                        return Err("GLB vertex data exceeds file length limit".into());
                    }
                    *previous = ((self.bin.len() - start) / VERTEX_BYTES) as u32;
                    let p = y_up(p);
                    for i in 0..3 {
                        min[i] = min[i].min(p[i]);
                        max[i] = max[i].max(p[i]);
                    }
                    self.bin.extend_from_slice(&packed(p));
                    self.bin.extend_from_slice(&normal);
                }
                self.bin[*cursor..*cursor + 4].copy_from_slice(&previous.to_le_bytes());
                *cursor += 4;
            }
        }
        if last_emitted.contains(&u32::MAX) {
            return Err("GLB triangles cannot retain unreferenced vertices".into());
        }
        let view = self.views.len();
        let length = self.bin.len() - start;
        self.views.push(json!({"buffer":0,"byteOffset":start,"byteLength":length,"byteStride":VERTEX_BYTES,"target":34962}));
        let pos = self.accessor(json!({"bufferView":view,"count":length/VERTEX_BYTES,"type":"VEC3","componentType":5126,"min":min,"max":max}));
        let normal = self.accessor(json!({"bufferView":view,"byteOffset":NORMAL_OFFSET,"count":length/VERTEX_BYTES,"type":"VEC3","componentType":5126}));
        let mut primitives = Vec::new();
        let mut empty = Vec::new();
        for ((group, count), end) in groups.names.into_iter().zip(groups.counts).zip(cursors) {
            if count == 0 {
                if let Some(name) = group {
                    empty.push(Value::from(name));
                }
                continue;
            }
            let idx = self.accessor(
                json!({"bufferView":index_view,"byteOffset":end-index_start-count*12,
                "count":count*3,"componentType":5125,"type":"SCALAR"}),
            );
            primitives.push(
                json!({"attributes":{"POSITION":pos,"NORMAL":normal},"indices":idx,"material":0,
                "extras":{FACE_GROUP:group}}),
            );
        }
        self.nodes.push(
            json!({"name":part.name,"mesh":self.meshes.len(),"translation":y_up(frame.origin),
            "extras":{"node":part.node}}),
        );
        let mut mesh = json!({"name":part.name,"extras":{}});
        mesh["primitives"] = Value::Array(primitives);
        mesh["extras"][EMPTY_GROUPS] = Value::Array(empty);
        self.meshes.push(mesh);
        Ok(())
    }

    fn document(&mut self, settings: &Settings, scale: f64, revision: Id) -> Value {
        let mut root = json!({
            "asset":{"version":"2.0","generator":concat!("Matterwright ",env!("CARGO_PKG_VERSION")),
                "extras":{"units":settings.units,"meters_per_unit":scale,"up_axis":"+Z","revision":revision}},
            "scene":0, "scenes":[{}],
            "buffers":[{"byteLength":self.bin.len()}],
            "materials":[{"name":"Neutral","doubleSided":true,
                "pbrMetallicRoughness":{"baseColorFactor":[0.7,0.7,0.7,1.0],"metallicFactor":0,"roughnessFactor":0.8}}]
        });
        // json! serializes interpolated arrays again, including all nested values.
        root["scenes"][0]["nodes"] = Value::Array((0..self.nodes.len()).map(Value::from).collect());
        root["nodes"] = Value::Array(std::mem::take(&mut self.nodes));
        root["meshes"] = Value::Array(std::mem::take(&mut self.meshes));
        root["accessors"] = Value::Array(std::mem::take(&mut self.accessors));
        root["bufferViews"] = Value::Array(std::mem::take(&mut self.views));
        root
    }

    fn finish(mut self, settings: &Settings, scale: f64, revision: Id) -> Result<Vec<u8>> {
        let mut json = serde_json::to_vec(&self.document(settings, scale, revision))
            .map_err(|e| e.to_string())?;
        while json.len() % 4 != 0 {
            json.push(b' ');
        }
        let n = self.bin.len();
        let prefix = 28 + json.len();
        let size = u32::try_from(prefix + n).map_err(|_| "GLB exceeds the 32-bit length limit")?;
        self.bin.resize(size as usize, 0);
        self.bin.copy_within(..n, prefix);
        let header = &mut self.bin[..prefix];
        header[..4].copy_from_slice(b"glTF");
        header[4..8].copy_from_slice(&2u32.to_le_bytes());
        header[8..12].copy_from_slice(&size.to_le_bytes());
        header[12..16].copy_from_slice(&(json.len() as u32).to_le_bytes());
        header[16..20].copy_from_slice(b"JSON");
        header[20..prefix - 8].copy_from_slice(&json);
        header[prefix - 8..prefix - 4].copy_from_slice(&(n as u32).to_le_bytes());
        header[prefix - 4..].copy_from_slice(b"BIN\0");
        Ok(self.bin)
    }
}

fn packed(p: Point) -> [u8; 12] {
    let mut bytes = [0; 12];
    for (chunk, x) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(p) {
        chunk.copy_from_slice(&(if x == 0. { 0f32 } else { x as f32 }).to_le_bytes());
    }
    bytes
}

fn area_direction([a, b, c]: [Point; 3]) -> Result<Point> {
    let [x, y, z]: Point = std::array::from_fn(|i| b[i] - a[i]);
    let [u, v, w]: Point = std::array::from_fn(|i| c[i] - a[i]);
    let left = [y * w, z * u, x * v];
    let right = [z * v, x * w, y * u];
    let area: Point = std::array::from_fn(|i| left[i] - right[i]);
    // One reliable component proves non-collinearity. Otherwise ask mw-geom
    // for its exact fallback on this triangle, even within a larger polygon.
    if (0..3).any(|i| {
        let products = left[i].abs() + right[i].abs();
        area[i].abs() > 8. * f64::EPSILON * products.max(f64::MIN_POSITIVE)
    }) {
        Ok(area)
    } else {
        Ok(Mesh::from_faces(vec![a, b, c], &[vec![0, 1, 2]])?.face_normals()[0])
    }
}

pub(crate) fn oriented_normal(source: [Point; 3], stored: [Point; 3]) -> Result<Point> {
    let normal = normals::unit(area_direction(stored)?)?;
    let dot = area_direction(source)?
        .into_iter()
        .zip(normal)
        .map(|(a, b)| a * b)
        .sum::<f64>();
    if !dot.is_finite() || dot <= 0. {
        return Err("lost triangle orientation".into());
    }
    Ok(normal)
}

/// Write a deterministic GLB and reopen its actual bytes before returning them.
pub fn export_glb(
    parts: &[Part<'_>],
    settings: &Settings,
    revision: Id,
    options: ExportOptions,
) -> Result<Export> {
    let scale = options.scale(settings)?;
    if parts.is_empty() {
        return Err("expected at least one part".into());
    }
    let mut writer = Writer::default();
    let mut names = std::collections::BTreeSet::new();
    for &part in parts {
        if part.name.trim().is_empty() || !names.insert(part.name) {
            return Err(format!("empty or duplicate part name '{}'", part.name));
        }
        writer
            .part(part, scale, options)
            .map_err(|e| format!("part '{}': {e}", part.name))?;
    }
    let bytes = writer.finish(settings, scale, revision)?;
    let report = verify_glb(&bytes, parts, settings, options)?;
    if !report.matches {
        return Err(format!("GLB reopen mismatch: {report:?}"));
    }
    Ok(Export { bytes, report })
}

#[test]
fn document_reuses_the_writers_arrays() {
    let mut writer = Writer::default();
    writer.accessors.push(json!({"type":"SCALAR"}));
    writer.meshes.push(json!({"primitives":[{}]}));
    let accessors = writer.accessors.as_ptr();
    let primitives = writer.meshes[0]["primitives"].as_array().unwrap().as_ptr();
    let revision = Id::try_from("42".repeat(32)).unwrap();
    let doc = writer.document(&Settings::default(), 1., revision);
    assert_eq!(doc["accessors"].as_array().unwrap().as_ptr(), accessors);
    assert_eq!(
        doc["meshes"][0]["primitives"].as_array().unwrap().as_ptr(),
        primitives
    );
}
