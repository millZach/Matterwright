use crate::{Mesh, MeshBuilder};
use mw_core::Params;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cap {
    Open,
    Flat,
    Point,
}

impl Cap {
    fn parse(name: &str, value: &str) -> Result<Self, String> {
        match value {
            "open" => Ok(Self::Open),
            "flat" => Ok(Self::Flat),
            "point" => Ok(Self::Point),
            _ => Err(format!(
                "{name} must be \"open\", \"flat\" or \"point\", got {value:?}"
            )),
        }
    }
}

pub(crate) fn net(mut params: Params, _: &[Arc<Mesh>]) -> Result<Mesh, String> {
    let points = params.take_points("points")?;
    let columns_raw = params.take_integer("columns")?;
    let closed = params.take_boolean("closed")?;
    let start = Cap::parse("start", &params.take_text("start")?)?;
    let end = Cap::parse("end", &params.take_text("end")?)?;
    let rows_raw = params.take_integer("rows")?;
    let faces = params.take_faces("faces")?;

    let min_columns = if closed { 3 } else { 2 };
    if columns_raw < min_columns {
        return Err(if closed {
            format!("columns must be at least 3 when closed is true, got {columns_raw}")
        } else {
            format!("columns must be at least 2, got {columns_raw}")
        });
    }
    if !closed {
        if start == Cap::Flat {
            return Err("start=\"flat\" requires closed=true".into());
        }
        if end == Cap::Flat {
            return Err("end=\"flat\" requires closed=true".into());
        }
    }
    if rows_raw < 0 {
        return Err(format!("rows must be nonnegative, got {rows_raw}"));
    }
    if points.len() > u32::MAX as usize {
        return Err(format!(
            "points has {} points, exceeding the u32 vertex limit {}",
            points.len(),
            u32::MAX
        ));
    }

    let start_pole = usize::from(start == Cap::Point);
    let end_pole = usize::from(end == Cap::Point);
    let poles = start_pole + end_pole;
    let pole_word = if poles == 1 { "pole" } else { "poles" };
    let point_count = points.len();
    let columns_u128 = columns_raw as u128;

    let row_count = if rows_raw > 0 {
        let needed = (poles as u128) + (rows_raw as u128) * columns_u128;
        if (point_count as u128) < needed {
            return Err(format!(
                "points has {point_count}, fewer than the {needed} needed for rows={rows_raw}, columns={columns_raw} and {poles} {pole_word}"
            ));
        }
        rows_raw as usize
    } else {
        if point_count < poles {
            return Err(format!(
                "points has {point_count}, fewer than the {poles} {pole_word} and at least 1 row of columns={columns_raw}"
            ));
        }
        let row_points = point_count - poles;
        if row_points == 0 {
            return Err(format!(
                "points has 0 row points ({point_count} total minus {poles} {pole_word}); need at least 1 row of columns={columns_raw}"
            ));
        }
        if !(row_points as u128).is_multiple_of(columns_u128) {
            return Err(format!(
                "points has {row_points} row points ({point_count} total minus {poles} {pole_word}), which does not divide by columns={columns_raw}"
            ));
        }
        ((row_points as u128) / columns_u128) as usize
    };
    let columns = columns_raw as usize;

    let span = if closed { columns } else { columns - 1 };
    let cap_counts = |cap: Cap| -> Option<(usize, usize)> {
        Some(match cap {
            Cap::Open => (0, 0),
            Cap::Flat => (1, columns),
            Cap::Point => (span, span.checked_mul(3)?),
        })
    };
    let band_faces = (row_count - 1)
        .checked_mul(span)
        .ok_or_else(|| "too many indices".to_string())?;
    let (start_faces, start_indices) =
        cap_counts(start).ok_or_else(|| "too many indices".to_string())?;
    let (end_faces, end_indices) = cap_counts(end).ok_or_else(|| "too many indices".to_string())?;
    let total_faces = band_faces
        .checked_add(start_faces)
        .and_then(|n| n.checked_add(end_faces))
        .and_then(|n| n.checked_add(faces.len()))
        .ok_or_else(|| "too many indices".to_string())?;
    if total_faces == 0 {
        return Err(format!(
            "net produces 0 faces (rows={row_count}, start=\"open\", end=\"open\", faces=0)"
        ));
    }
    let extra_indices = faces
        .iter()
        .try_fold(0usize, |acc, face| acc.checked_add(face.len()))
        .ok_or_else(|| "too many indices".to_string())?;
    let total_indices = band_faces
        .checked_mul(4)
        .and_then(|n| n.checked_add(start_indices))
        .and_then(|n| n.checked_add(end_indices))
        .and_then(|n| n.checked_add(extra_indices))
        .ok_or_else(|| "too many indices".to_string())?;
    u32::try_from(total_indices).map_err(|_| "too many indices".to_string())?;
    let offset_len = total_faces
        .checked_add(1)
        .ok_or_else(|| "too many indices".to_string())?;

    let mut out = MeshBuilder {
        positions: points,
        ..MeshBuilder::default()
    };
    out.indices.reserve_exact(total_indices);
    out.offsets.reserve_exact(total_faces);

    let row_base = start_pole as u32;
    let cols = columns as u32;
    let next_col = |c: u32| if c + 1 == cols { 0 } else { c + 1 };

    // Orientation:
    // Each band quad Q(r,c) = (A,B,C,D) = ((r,c), (r,c+1), (r+1,c+1), (r+1,c)) has exact area
    // vector (1/2)(C-A)x(D-B) = m_u x m_v, where m_u = ((B-A)+(C-D))/2 is its mean step along
    // +column and m_v = ((D-A)+(C-B))/2 its mean step along +row. So every band faces along
    // (column step) x (row step), whatever its shape.
    // - Sheet with columns along +X and rows along +Y: +X x +Y = +Z, matching `grid`.
    // - Level rings stacked along +Z: when each row has one z, m_u = s*t is horizontal (t a unit
    //   vector, s > 0) and m_v = dz*z + h with dz > 0 and h horizontal. Then
    //   m_u x m_v = s*dz*(t x z) + s*(t x h), and t x h is vertical, so the horizontal part of
    //   the normal is s*dz*(t x z): the right-hand side of the mean chord seen from +Z. For rings
    //   that run anticlockwise seen from +Z and are turned little against each other, that side
    //   is outside the ring. It is outward from the ring, not from the Z axis: a ring that sits
    //   off the axis can face it. Tilted rings, or neighbouring rings turned far against each
    //   other, are not covered by this argument.
    //
    // Edge pairing:
    // Every edge shared by two generated faces is used once in each direction (columns >= 3 when
    // closed keeps all cyclic face vertices distinct):
    // - interior row edges: Q(r-1,c) uses (r,c+1)->(r,c); Q(r,c) uses (r,c)->(r,c+1).
    // - interior and wrapped column edges: Q(r,c-1) uses (r,c)->(r+1,c); Q(r,c) uses
    //   (r+1,c)->(r,c), wrapping c-1 to columns-1 at c=0 when closed.
    // - start rim: "flat" (row 0 backwards) and "point" (pole,(0,c+1),(0,c)) both use
    //   (0,c+1)->(0,c), opposite Q(0,c)'s bottom edge (0,c)->(0,c+1) (or the end cap when R=1).
    // - end rim: "flat" (row R-1 forwards) and "point" (pole,(R-1,c),(R-1,c+1)) both use
    //   (R-1,c)->(R-1,c+1), opposite Q(R-2,c)'s top edge (R-1,c+1)->(R-1,c) (or start cap if R=1).
    // - pole spokes: start triangles T(c-1), T(c) use pole->(0,c) and (0,c)->pole; end triangles
    //   use (R-1,c)->pole and pole->(R-1,c), wrapping at c=0 when closed.
    // Thus a closed, capped net forms one consistently oriented closed surface.

    for r in 0..row_count - 1 {
        let r0 = row_base + (r as u32) * cols;
        let r1 = r0 + cols;
        for c in 0..span as u32 {
            let cn = next_col(c);
            out.face(&[r0 + c, r0 + cn, r1 + cn, r1 + c]);
        }
    }

    match start {
        Cap::Open => {}
        Cap::Flat => out.cap((0..cols).rev().map(|c| row_base + c)),
        Cap::Point => {
            let pole = 0;
            for c in 0..span as u32 {
                let cn = next_col(c);
                out.face(&[pole, row_base + cn, row_base + c]);
            }
        }
    }

    let last_row = row_base + ((row_count - 1) as u32) * cols;
    match end {
        Cap::Open => {}
        Cap::Flat => out.cap((0..cols).map(|c| last_row + c)),
        Cap::Point => {
            let pole = last_row + cols;
            for c in 0..span as u32 {
                let cn = next_col(c);
                out.face(&[pole, last_row + c, last_row + cn]);
            }
        }
    }

    for face in &faces {
        out.face(face);
    }

    debug_assert_eq!(out.indices.len(), total_indices);
    debug_assert_eq!(out.offsets.len(), offset_len);

    out.finish()
}
