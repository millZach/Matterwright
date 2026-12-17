//! Read-only inspection of evaluated polygon meshes. Only explicit checks impose requirements.
mod checks;
mod compare;
mod describe;
mod math;
mod measure;
mod relation;
mod section;
mod spatial;

pub use checks::*;
pub use compare::*;
pub use describe::*;
pub use measure::*;
pub use relation::*;
pub use section::*;
pub use spatial::{Hit, RayScene};
