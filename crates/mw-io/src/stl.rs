use crate::{
    Result,
    import::{Builder, Geometry, number},
};
use mw_geom::Point;
use std::collections::HashMap;

#[derive(Default)]
struct Solid {
    geometry: Geometry,
    vertices: HashMap<[u64; 3], u32>,
}

impl Solid {
    fn triangle(&mut self, points: [Point; 3]) -> Result<()> {
        let mut face = Vec::with_capacity(3);
        for p in points {
            // Treat both signs of zero as the same coordinate.
            let key = p.map(|x| if x == 0. { 0 } else { x.to_bits() });
            let next =
                u32::try_from(self.geometry.points.len()).map_err(|_| "too many STL vertices")?;
            face.push(*self.vertices.entry(key).or_insert_with(|| {
                self.geometry.points.push(p);
                next
            }));
        }
        self.geometry.faces.push(face);
        Ok(())
    }
}

pub(crate) fn read(bytes: &[u8], out: &mut Builder) -> Result<()> {
    out.dropped("facet normals");
    out.note("STL vertices with exactly equal coordinates were merged within each solid.");
    // A binary header can also start with 'solid'. Prefer the exact byte count.
    if bytes.len() >= 84 {
        let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap());
        if 84 + 50 * u64::from(count) == bytes.len() as u64 {
            let mut solid = Solid::default();
            for facet in bytes[84..].as_chunks::<50>().0 {
                let mut values = [[0.; 3]; 4];
                for (x, raw) in values.iter_mut().flatten().zip(facet.as_chunks::<4>().0) {
                    *x = f64::from(f32::from_le_bytes(*raw));
                    if !x.is_finite() {
                        return Err("non-finite binary STL value".into());
                    }
                }
                if facet[48..] != [0, 0] {
                    out.dropped("binary STL facet attributes");
                }
                let [_, a, b, c] = values;
                solid.triangle([a, b, c])?;
            }
            return out.part("stl", solid.geometry);
        }
    }
    let text = std::str::from_utf8(bytes)
        .ok()
        .filter(|s| !s.contains('\0') && s.trim_start().starts_with("solid"))
        .ok_or("truncated binary STL or incorrect triangle count")?;
    let mut lines = text.lines().map(str::trim).filter(|s| !s.is_empty());
    while let Some(header) = lines.next() {
        if header.split_whitespace().next() != Some("solid") {
            return Err("expected ASCII STL solid".into());
        }
        let name = header["solid".len()..].trim();
        let mut solid = Solid::default();
        loop {
            let line = lines
                .next()
                .ok_or("truncated ASCII STL, missing endsolid")?;
            if line.split_whitespace().next() == Some("endsolid") {
                break;
            }
            vector(line, "facet normal")?;
            let start = lines.next().ok_or("truncated ASCII STL facet")?;
            if !start.split_whitespace().eq(["outer", "loop"]) {
                return Err("expected STL outer loop".into());
            }
            let mut points = [[0.; 3]; 3];
            for p in &mut points {
                *p = vector(lines.next().ok_or("truncated STL vertex")?, "vertex")?;
            }
            if lines.next() != Some("endloop") || lines.next() != Some("endfacet") {
                return Err("expected STL endloop and endfacet".into());
            }
            solid.triangle(points)?;
        }
        out.part(if name.is_empty() { "stl" } else { name }, solid.geometry)?;
    }
    Ok(())
}

fn vector(line: &str, prefix: &str) -> Result<Point> {
    let mut words = line.split_whitespace();
    for expected in prefix.split_whitespace() {
        if words.next() != Some(expected) {
            return Err(format!("expected STL {prefix}"));
        }
    }
    let mut point = [0.; 3];
    for x in &mut point {
        *x = number(words.next().ok_or("missing STL coordinate")?)?;
    }
    if words.next().is_some() {
        return Err("extra STL coordinates".into());
    }
    Ok(point)
}
