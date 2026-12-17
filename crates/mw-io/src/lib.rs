//! Exchange evaluated meshes with other tools. No session or filesystem access.
mod export;
mod glb;
mod import;
mod normals;
mod obj;
mod ply;
mod stl;
mod verify;

pub use export::{Export, ExportOptions, Part, export_glb, meters_per_unit};
pub use import::{Format, Import, ImportReport, ImportedPart, PartSummary, import};
pub use verify::{ExportReport, PartCheck, verify_glb};

type Result<T> = std::result::Result<T, String>;
