//! Deterministic CPU review sheets for evaluated meshes. See the crate README.
mod camera;
mod draw;
mod focus;
mod render;
mod surface;

pub use camera::{Camera, Projection, fit};
use draw::{Layout, Page};
use mw_geom::{Mesh, Point};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};

pub type Parts<'a> = &'a [(&'a str, &'a Mesh)];
pub type Rgb = [u8; 3];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    /// Overall PNG dimensions, including all annotations.
    pub size: [usize; 2],
    /// Empty fits the standard set, jointly across both inputs for compare.
    pub cameras: Vec<Camera>,
    pub pass: Pass,
    pub smooth: bool,
    pub all_edges: bool,
    pub focus: Option<Focus>,
    pub ghost: bool,
    pub threads: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: [1024, 1024],
            cameras: Vec::new(),
            pass: Pass::Lines,
            smooth: false,
            all_edges: false,
            focus: None,
            ghost: false,
            threads: 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Pass {
    Shaded,
    Lines,
    Parts,
    Groups { part: String },
    Depth,
    Normal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Focus {
    Part { part: String },
    Group { part: String, group: String },
    Box { min: Point, max: Point },
}

/// An unannotated pixel. Misses have infinite distance and MAX indices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub depth: f64,
    /// Index into Description::parts, shared by both revisions.
    pub part: u32,
    /// Original polygon number within the corresponding mesh.
    pub face: u32,
}
impl Sample {
    const MISS: Self = Self {
        depth: f64::INFINITY,
        part: u32::MAX,
        face: u32::MAX,
    };
    pub fn hit(self) -> bool {
        self.part != u32::MAX
    }
}

#[derive(Debug)]
pub struct Sheet {
    pub png: Vec<u8>,
    pub description: Description,
    /// One row-major buffer per panel, excluding labels and margins.
    /// Changes retain the new sample (old on removal), with misses elsewhere.
    pub samples: Vec<Vec<Sample>>,
}

#[derive(Debug, Serialize)]
pub struct Description {
    pub size: [usize; 2],
    pub viewport: [usize; 2],
    pub cameras: Vec<Camera>,
    pub pass: Pass,
    pub parts: Vec<String>,
    pub panels: Vec<Panel>,
    pub not_visible: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub legend: Vec<Swatch>,
    pub elapsed_ms: f64,
}

#[derive(Debug, Serialize)]
pub struct Swatch {
    pub name: String,
    pub color: Rgb,
}

#[derive(Debug, Serialize)]
pub struct Panel {
    pub camera: usize,
    pub role: Role,
    /// Top left of the data viewport in the PNG.
    pub origin: [usize; 2],
    /// Fraction of all viewport pixels, including background in the denominator.
    pub visible: BTreeMap<String, f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_fraction: Option<f64>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    View,
    Before,
    After,
    Change,
}

pub fn render(parts: Parts<'_>, options: &Options) -> Result<Sheet, String> {
    sheet(parts, None, options)
}

pub fn compare(before: Parts<'_>, after: Parts<'_>, options: &Options) -> Result<Sheet, String> {
    sheet(before, Some(after), options)
}

fn sheet(before: Parts<'_>, after: Option<Parts<'_>>, o: &Options) -> Result<Sheet, String> {
    let start = Instant::now();
    if o.threads == 0 {
        return Err("thread cap must be positive".into());
    }
    let mut parts = Vec::new();
    let mut groups = BTreeSet::new();
    let mut corners = Vec::new();
    for scene in [Some(before), after].into_iter().flatten() {
        let mut seen = BTreeSet::new();
        for &(name, mesh) in scene {
            if name.trim().is_empty() || !seen.insert(name) {
                return Err(format!(
                    "expected unique, nonempty part names, got '{name}'"
                ));
            }
            if let Pass::Groups { part } = &o.pass
                && part == name
            {
                groups.extend(mesh.face_groups().keys().cloned());
            }
            parts.push(name);
        }
        if scene.is_empty() && o.focus.is_none() && focus::selected(o).is_none() {
            continue;
        }
        let b = focus::framing(scene, o)?;
        corners.extend([b.min, b.max]);
    }
    if after.is_some() {
        parts.sort_unstable();
        parts.dedup();
    }
    if parts.len() > u32::MAX as usize {
        return Err("too many parts".into());
    }
    let ids = parts
        .iter()
        .enumerate()
        .map(|(i, &name)| (name, i as u32))
        .collect();
    let parts: Vec<_> = parts.into_iter().map(str::to_owned).collect();
    let legend: Vec<_> = match &o.pass {
        Pass::Parts => parts.clone(),
        Pass::Groups { .. } => groups.into_iter().collect(),
        _ => Vec::new(),
    }
    .into_iter()
    .enumerate()
    .map(|(i, name)| Swatch {
        name,
        color: draw::color(i),
    })
    .collect();
    let count = if o.cameras.is_empty() {
        4
    } else {
        o.cameras.len()
    };
    let layout = Layout::new(o.size, count, after.is_some(), &legend)?;
    let [w, h] = layout.viewport;
    let mut cameras = if o.cameras.is_empty() {
        camera::fit_bounds(&camera::bounds(corners)?, w as f64 / h as f64)?
    } else {
        o.cameras.clone()
    };
    for camera in &mut cameras {
        camera.aspect.get_or_insert(w as f64 / h as f64);
    }
    let frames = cameras
        .iter()
        .map(|c| c.frame([w, h]))
        .collect::<Result<Vec<_>, _>>()?;
    // Render revisions sequentially, dropping the first index before building the second.
    let first = render::views(before, o, &ids, &legend, &frames)?;
    let mut second = after
        .map(|p| render::views(p, o, &ids, &legend, &frames))
        .transpose()?
        .unwrap_or_default()
        .into_iter();
    let mut page = Page::new(layout, &legend);
    let mut samples = Vec::new();
    let mut panels = Vec::new();
    let mut seen = vec![false; parts.len()];
    for (camera, view) in first.into_iter().enumerate() {
        let mut write = |role, view: render::View| {
            let mut counts = vec![0usize; parts.len()];
            for s in view.samples.iter().filter(|s| s.hit()) {
                counts[s.part as usize] += 1;
                seen[s.part as usize] = true;
            }
            let fraction = |n: usize| n as f64 / (w * h) as f64;
            let changed_fraction =
                matches!(role, Role::Change).then(|| fraction(counts.iter().sum()));
            let visible = counts
                .into_iter()
                .enumerate()
                .filter(|&(_, n)| n != 0)
                .map(|(id, n)| (parts[id].clone(), fraction(n)))
                .collect();
            let panel = Panel {
                camera,
                role,
                origin: page.layout.origin(panels.len()),
                visible,
                changed_fraction,
            };
            page.draw(
                &panel,
                &cameras[camera].name,
                &frames[camera],
                &o.pass,
                &view.colors,
            );
            panels.push(panel);
            samples.push(view.samples);
        };
        if let Some(other) = second.next() {
            let changes = render::changes(&view, &other);
            write(Role::Before, view);
            write(Role::After, other);
            write(Role::Change, changes);
        } else {
            write(Role::View, view);
        }
    }
    let not_visible = parts
        .iter()
        .zip(seen)
        .filter(|&(_, seen)| !seen)
        .map(|(name, _)| name.clone())
        .collect();
    let png = page
        .encode()
        .map_err(|e| format!("PNG encoding failed: {e}"))?;
    Ok(Sheet {
        png,
        description: Description {
            size: o.size,
            viewport: [w, h],
            cameras,
            pass: o.pass.clone(),
            parts,
            panels,
            not_visible,
            legend,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.,
        },
        samples,
    })
}
