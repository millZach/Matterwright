use std::{collections::BTreeMap, sync::Arc};

pub type Point = [f64; 3];
pub type FaceGroups = BTreeMap<String, Vec<u32>>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crease {
    pub edge: [u32; 2],
    pub sharpness: f64,
}

#[derive(Debug, PartialEq)]
struct Topology {
    indices: Box<[u32]>,
    offsets: Box<[u32]>,
    groups: FaceGroups,
    creases: Box<[Crease]>,
}

/// Immutable polygons. Transforms allocate positions and share the topology.
#[derive(Debug, PartialEq)]
pub struct Mesh {
    positions: Box<[Point]>,
    topology: Arc<Topology>,
}

fn check_positions(positions: &[Point]) -> Result<(), String> {
    if positions.is_empty() || positions.len() > u32::MAX as usize {
        return Err("expected 1 to u32::MAX vertices".into());
    }
    if positions.iter().flatten().any(|x| !x.is_finite()) {
        return Err("vertex coordinates must be finite".into());
    }
    Ok(())
}

impl Mesh {
    pub fn new(
        positions: Vec<Point>,
        indices: Vec<u32>,
        offsets: Vec<u32>,
        groups: FaceGroups,
        creases: Vec<Crease>,
    ) -> Result<Self, String> {
        check_positions(&positions)?;
        let index_count = u32::try_from(indices.len()).map_err(|_| "too many indices")?;
        if offsets.first() != Some(&0)
            || offsets.last() != Some(&index_count)
            || offsets.windows(2).any(|w| w[1].saturating_sub(w[0]) < 3)
        {
            return Err(
                "face offsets must cover the indices with at least three corners per face".into(),
            );
        }
        if indices.iter().any(|&i| i as usize >= positions.len()) {
            return Err("vertex index out of bounds".into());
        }
        for (name, faces) in &groups {
            if name.is_empty() || faces.iter().any(|&i| i as usize >= offsets.len() - 1) {
                return Err(format!("invalid face group '{name}'"));
            }
        }
        for crease in &creases {
            let [a, b] = crease.edge;
            if a == b
                || a.max(b) as usize >= positions.len()
                || !crease.sharpness.is_finite()
                || crease.sharpness < 0.0
            {
                return Err("invalid crease endpoints or sharpness".into());
            }
        }
        Ok(Self {
            positions: positions.into_boxed_slice(),
            topology: Arc::new(Topology {
                indices: indices.into_boxed_slice(),
                offsets: offsets.into_boxed_slice(),
                groups,
                creases: creases.into_boxed_slice(),
            }),
        })
    }

    pub fn from_faces(positions: Vec<Point>, faces: &[Vec<u32>]) -> Result<Self, String> {
        let mut indices = Vec::new();
        let mut offsets = vec![0];
        for face in faces {
            indices.extend_from_slice(face);
            offsets.push(u32::try_from(indices.len()).map_err(|_| "too many indices")?);
        }
        Self::new(positions, indices, offsets, FaceGroups::new(), Vec::new())
    }

    pub fn positions(&self) -> &[Point] {
        &self.positions
    }

    pub fn indices(&self) -> &[u32] {
        &self.topology.indices
    }

    pub fn face_offsets(&self) -> &[u32] {
        &self.topology.offsets
    }

    pub fn faces(&self) -> impl Iterator<Item = &[u32]> {
        self.face_offsets()
            .windows(2)
            .map(|w| &self.indices()[w[0] as usize..w[1] as usize])
    }

    pub fn face_groups(&self) -> &FaceGroups {
        &self.topology.groups
    }

    pub fn creases(&self) -> &[Crease] {
        &self.topology.creases
    }

    pub fn transform(&self, f: impl Fn(Point) -> Point) -> Result<Self, String> {
        let positions: Box<[_]> = self.positions.iter().copied().map(f).collect();
        check_positions(&positions)?;
        Ok(Self {
            positions,
            topology: self.topology.clone(),
        })
    }
}
