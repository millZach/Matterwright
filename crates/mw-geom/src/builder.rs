use crate::{Crease, FaceGroups, Mesh, Point};

/// Accumulates meshes in input order, keeping coincident vertices separate.
/// Start with `MeshBuilder::default()`, call `append` for each input, then `finish`.
pub struct MeshBuilder {
    pub(crate) positions: Vec<Point>,
    pub(crate) indices: Vec<u32>,
    pub(crate) offsets: Vec<u32>,
    pub(crate) groups: FaceGroups,
    pub(crate) creases: Vec<Crease>,
}

impl Default for MeshBuilder {
    fn default() -> Self {
        Self {
            positions: Vec::new(),
            indices: Vec::new(),
            offsets: vec![0],
            groups: FaceGroups::new(),
            creases: Vec::new(),
        }
    }
}

impl MeshBuilder {
    /// Append an entire mesh. Remap crease endpoints and combine identically named groups.
    pub fn append(&mut self, mesh: &Mesh) -> Result<(), String> {
        self.append_with(mesh, |p| p, false)
    }

    /// Validate and consume the accumulated buffers. Requires at least one vertex.
    pub fn finish(self) -> Result<Mesh, String> {
        Mesh::new(
            self.positions,
            self.indices,
            self.offsets,
            self.groups,
            self.creases,
        )
    }

    pub(crate) fn append_with(
        &mut self,
        mesh: &Mesh,
        transform: impl Fn(Point) -> Point,
        reverse: bool,
    ) -> Result<(), String> {
        let base = self.positions.len();
        let start = self.face_count();
        check_size(
            base + mesh.vertex_count(),
            self.indices.len() + mesh.indices().len(),
        )?;
        self.positions
            .extend(mesh.positions().iter().copied().map(transform));
        let base = base as u32;
        for face in mesh.faces() {
            let first = self.indices.len();
            self.indices.extend(face.iter().map(|i| base + i));
            if reverse {
                self.indices[first..].reverse();
            }
            self.offsets.push(self.indices.len() as u32);
        }
        for (name, faces) in mesh.face_groups() {
            self.groups
                .entry(name.clone())
                .or_default()
                .extend(faces.iter().map(|i| start + i));
        }
        self.creases.extend(mesh.creases().iter().map(|c| Crease {
            edge: c.edge.map(|i| base + i),
            ..*c
        }));
        Ok(())
    }

    pub(crate) fn face_count(&self) -> u32 {
        (self.offsets.len() - 1) as u32
    }

    pub(crate) fn face(&mut self, vertices: &[u32]) {
        self.indices.extend_from_slice(vertices);
        self.offsets.push(self.indices.len() as u32);
    }

    // Stream large cap polygons directly into the index buffer.
    pub(crate) fn cap(&mut self, vertices: impl Iterator<Item = u32>) {
        self.indices.extend(vertices);
        self.offsets.push(self.indices.len() as u32);
    }

    // All faces emitted since the start of a primitive region.
    pub(crate) fn region(&mut self, name: &str, start: u32) {
        self.groups
            .insert(name.into(), (start..self.face_count()).collect());
    }

    // starts[i]..starts[i+1] are the descendants of source face i, possibly empty.
    pub(crate) fn remap_groups(&mut self, mesh: &Mesh, starts: &[u32]) {
        for (name, faces) in mesh.face_groups() {
            self.groups
                .entry(name.clone())
                .or_default()
                .extend(faces.iter().flat_map(|&i| {
                    let i = i as usize;
                    starts[i]..starts[i + 1]
                }));
        }
    }
}

pub(crate) fn check_size(vertices: usize, indices: usize) -> Result<(), String> {
    if vertices > u32::MAX as usize || indices > u32::MAX as usize {
        return Err("requested mesh exceeds u32 vertex or index capacity".into());
    }
    Ok(())
}
