use crate::{
    Result,
    import::{Builder, Geometry, number},
};
use std::collections::HashMap;

fn index(word: &str, len: usize, kind: &str) -> Result<usize> {
    let n = word
        .parse::<i64>()
        .map_err(|_| format!("invalid OBJ {kind} index '{word}'"))?;
    let i = if n < 0 { len as i64 + n } else { n - 1 };
    if i < 0 || i as usize >= len {
        return Err(format!("OBJ {kind} index {n} out of range"));
    }
    Ok(i as usize)
}

pub(crate) fn read(bytes: &[u8], out: &mut Builder) -> Result<()> {
    let text = std::str::from_utf8(bytes).map_err(|_| "expected UTF-8 OBJ")?;
    // A backslash that ends a line continues it. Only such files pay for a copy.
    let joined;
    let text = if text.contains('\\') {
        joined = text.replace("\\\r\n", " ").replace("\\\n", " ");
        joined.as_str()
    } else {
        text
    };
    let mut vertices = Vec::new();
    let mut used = Vec::new();
    let (mut uv, mut normals) = (0, 0);
    let mut geometry = Geometry::default();
    let mut local = HashMap::new();
    let mut object = "obj";
    let mut name = object;
    for (line, raw) in text.lines().enumerate() {
        let text = raw.split('#').next().unwrap_or("").trim();
        let mut words = text.split_whitespace();
        let Some(key) = words.next() else { continue };
        let label = text[key.len()..].trim();
        match key {
            "o" | "g" => {
                if !geometry.faces.is_empty() {
                    out.part(name, std::mem::take(&mut geometry))?;
                    local.clear();
                }
                if key == "o" {
                    object = if label.is_empty() { "obj" } else { label };
                }
                name = if label.is_empty() { object } else { label };
                if name != object && object != "obj" {
                    out.dropped(format!("OBJ object hierarchy: {object}"));
                }
            }
            "v" | "vn" | "vt" => {
                let values = words.map(number).collect::<Result<Vec<_>>>()?;
                match (key, values.as_slice()) {
                    ("v", [x, y, z, extra @ ..]) if matches!(extra.len(), 0 | 1 | 3 | 4) => {
                        if extra.len() == 1 {
                            out.dropped("vertex weights");
                        }
                        if extra.len() >= 3 {
                            out.dropped("vertex colors");
                        }
                        vertices.push([*x, *y, *z]);
                        used.push(false);
                    }
                    ("vn", [_, _, _]) => {
                        normals += 1;
                        out.dropped("normals (vn)");
                    }
                    ("vt", v) if (1..=3).contains(&v.len()) => {
                        uv += 1;
                        out.dropped("texture coordinates (vt)");
                    }
                    _ => {
                        return Err(format!(
                            "OBJ line {}: wrong number of {key} coordinates",
                            line + 1
                        ));
                    }
                }
            }
            "f" => {
                let mut face = Vec::new();
                for token in words {
                    let mut fields = token.split('/');
                    let vertex = index(fields.next().unwrap_or(""), vertices.len(), "vertex")?;
                    if let Some(t) = fields.next() {
                        if !t.is_empty() {
                            index(t, uv, "texture")?;
                        }
                        if let Some(n) = fields.next() {
                            index(n, normals, "normal")?;
                        } else if t.is_empty() {
                            return Err("missing OBJ texture index".into());
                        }
                        if fields.next().is_some() {
                            return Err(format!("invalid OBJ face corner '{token}'"));
                        }
                    }
                    used[vertex] = true;
                    face.push(*local.entry(vertex).or_insert_with(|| {
                        geometry.points.push(vertices[vertex]);
                        (geometry.points.len() - 1) as u32
                    }));
                }
                geometry.faces.push(face);
            }
            "usemtl" => out.dropped(format!("material: {label}")),
            "mtllib" => out.dropped(format!("material library: {label}")),
            _ => out.dropped(format!("OBJ directive: {key}")),
        }
    }
    if !geometry.faces.is_empty() {
        out.part(name, geometry)?;
    }
    if used.contains(&false) {
        out.dropped("unreferenced OBJ vertices");
    }
    Ok(())
}
