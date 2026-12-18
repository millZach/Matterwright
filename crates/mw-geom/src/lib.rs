//! Polygon meshes, measurements and modeling operations.
mod binary;
mod builder;
mod exact;
mod faces;
mod math;
mod measure;
mod mesh;
mod modify;
mod net;
mod ops;
mod polygon;
mod primitives;
mod sweep;
mod topology;

pub use builder::MeshBuilder;
pub use measure::{Bounds, Measurements};
pub use mesh::{Crease, FaceGroups, Mesh, Point};
pub use ops::register;
pub use polygon::Triangle;
pub use topology::{EdgeTopology, EdgeUse};
