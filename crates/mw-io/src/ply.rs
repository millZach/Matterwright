use crate::{
    Result,
    import::{Builder, Geometry},
};
use std::str::SplitWhitespace;

#[derive(Clone, Copy)]
enum Scalar {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Scalar {
    fn parse(name: &str) -> Result<Self> {
        Ok(match name {
            "char" | "int8" => Self::I8,
            "uchar" | "uint8" => Self::U8,
            "short" | "int16" => Self::I16,
            "ushort" | "uint16" => Self::U16,
            "int" | "int32" => Self::I32,
            "uint" | "uint32" => Self::U32,
            "float" | "float32" => Self::F32,
            "double" | "float64" => Self::F64,
            _ => return Err(format!("unknown PLY scalar type '{name}'")),
        })
    }
    fn integer(self) -> bool {
        !matches!(self, Self::F32 | Self::F64)
    }
}

enum Data<'a> {
    Text(SplitWhitespace<'a>),
    Binary(&'a [u8]),
}

impl Data<'_> {
    fn read(&mut self, ty: Scalar) -> Result<f64> {
        macro_rules! read {
            ($t:ty) => {
                match self {
                    Self::Text(words) => {
                        let word = words
                            .next()
                            .ok_or("truncated ASCII PLY record or wrong count")?;
                        word.parse::<$t>()
                            .map_err(|_| format!("invalid PLY {} '{word}'", stringify!($t)))?
                            as f64
                    }
                    Self::Binary(bytes) => {
                        let (chunk, rest) = bytes
                            .split_first_chunk::<{ size_of::<$t>() }>()
                            .ok_or("truncated binary PLY or wrong count")?;
                        *bytes = rest;
                        <$t>::from_le_bytes(*chunk) as f64
                    }
                }
            };
        }
        let value = match ty {
            Scalar::I8 => read!(i8),
            Scalar::U8 => read!(u8),
            Scalar::I16 => read!(i16),
            Scalar::U16 => read!(u16),
            Scalar::I32 => read!(i32),
            Scalar::U32 => read!(u32),
            Scalar::F32 => read!(f32),
            Scalar::F64 => read!(f64),
        };
        if !value.is_finite() {
            return Err("non-finite PLY value".into());
        }
        Ok(value)
    }
}

struct Element<'a> {
    name: &'a str,
    count: usize,
    properties: Vec<Property<'a>>,
}

struct Property<'a> {
    name: &'a str,
    count: Option<Scalar>,
    ty: Scalar,
    field: Field,
}

#[derive(PartialEq)]
enum Field {
    Axis(usize),
    Indices,
    Skip,
}

fn line<'a>(bytes: &mut &'a [u8]) -> Result<&'a str> {
    let end = bytes
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("truncated PLY header")?;
    let (head, tail) = bytes.split_at(end);
    *bytes = &tail[1..];
    std::str::from_utf8(head)
        .map(str::trim)
        .map_err(|_| "invalid PLY header".into())
}

pub(crate) fn read(mut bytes: &[u8], out: &mut Builder) -> Result<()> {
    if line(&mut bytes)? != "ply" {
        return Err("missing PLY signature".into());
    }
    let binary = match line(&mut bytes)?
        .split_whitespace()
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["format", "ascii", "1.0"] => false,
        ["format", "binary_little_endian", "1.0"] => true,
        _ => return Err("expected ASCII or binary little-endian PLY 1.0".into()),
    };
    let mut elements = Vec::<Element>::new();
    loop {
        let header = line(&mut bytes)?;
        let words = header.split_whitespace().collect::<Vec<_>>();
        match words.as_slice() {
            ["end_header"] => break,
            ["comment", ..] => continue,
            ["obj_info", ..] => out.dropped("PLY obj_info"),
            ["element", name, n] => {
                let count = n
                    .parse::<usize>()
                    .map_err(|_| "invalid PLY element count")?;
                if elements.iter().any(|e| e.name == *name) {
                    return Err(format!("duplicate PLY element {name}"));
                }
                elements.push(Element {
                    name,
                    count,
                    properties: Vec::new(),
                });
            }
            ["property", spec @ ..] => {
                let element = elements
                    .last_mut()
                    .ok_or("PLY property without an element")?;
                let (count, ty, name) = match spec {
                    [ty, name] => (None, Scalar::parse(ty)?, *name),
                    ["list", n, ty, name] => (Some(Scalar::parse(n)?), Scalar::parse(ty)?, *name),
                    _ => return Err(format!("invalid PLY property: {header}")),
                };
                if count.is_some_and(|n| !n.integer()) {
                    return Err("PLY list count must be an integer".into());
                }
                let field = match (element.name, name) {
                    ("vertex", "x" | "y" | "z") if count.is_none() => {
                        Field::Axis((name.as_bytes()[0] - b'x') as usize)
                    }
                    ("face", "vertex_indices" | "vertex_index")
                        if count.is_some() && ty.integer() =>
                    {
                        Field::Indices
                    }
                    _ => {
                        out.dropped(format!("PLY {}.{name}", element.name));
                        Field::Skip
                    }
                };
                if element
                    .properties
                    .iter()
                    .any(|p| p.name == name || (field != Field::Skip && field == p.field))
                {
                    return Err(format!("duplicate PLY property {name}"));
                }
                element.properties.push(Property {
                    name,
                    count,
                    ty,
                    field,
                });
            }
            _ => return Err(format!("invalid PLY header line '{header}'")),
        }
    }
    let mut data = if binary {
        Data::Binary(bytes)
    } else {
        Data::Text(
            std::str::from_utf8(bytes)
                .map_err(|_| "invalid ASCII PLY")?
                .split_whitespace(),
        )
    };
    let mut geometry = Geometry::default();
    for element in elements {
        let props = &element.properties;
        if props.is_empty() || element.count > bytes.len() {
            return Err(format!("invalid PLY {} count or properties", element.name));
        }
        if element.name == "vertex"
            && props
                .iter()
                .filter(|p| matches!(p.field, Field::Axis(_)))
                .count()
                != 3
        {
            return Err("PLY vertices need scalar x, y and z".into());
        }
        if element.name == "face" && !props.iter().any(|p| p.field == Field::Indices) {
            return Err("PLY faces need a vertex_indices integer list".into());
        }
        // Consume real values before growing arrays, including for ignored fields.
        for _ in 0..element.count {
            let mut point = [0.; 3];
            let mut face = Vec::new();
            for prop in props {
                let n = if let Some(ty) = prop.count {
                    let n = data.read(ty)?;
                    if n < 0. || n > bytes.len() as f64 {
                        return Err(format!("invalid PLY {} list count", prop.name));
                    }
                    n as usize
                } else {
                    1
                };
                for _ in 0..n {
                    let x = data.read(prop.ty)?;
                    match prop.field {
                        Field::Axis(i) => point[i] = x,
                        Field::Indices if x < 0. => return Err("negative PLY vertex index".into()),
                        Field::Indices => face.push(x as u32),
                        Field::Skip => {}
                    }
                }
            }
            match element.name {
                "vertex" => geometry.points.push(point),
                "face" => geometry.faces.push(face),
                _ => {}
            }
        }
    }
    let extra = match data {
        Data::Binary(b) => !b.is_empty(),
        Data::Text(mut w) => w.next().is_some(),
    };
    if extra {
        return Err("extra PLY data after declared element counts".into());
    }
    out.part("ply", geometry)
}
