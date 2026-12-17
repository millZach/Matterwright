use crate::{
    Contact, IntersectionTest, Plane, Region, compare, describe, directional_distance, extent,
    math::finite, normal_angle, relate, relation::surface_distance, section, spatial::Surface,
    symmetry, wall_thickness,
};
use mw_geom::{Mesh, Point};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub name: String,
    pub part: String,
    pub measure: Measure,
    pub target: Target,
    pub units: String,
    pub required: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Target {
    Around { value: f64, tolerance: f64 },
    Range { min: f64, max: f64 },
}
impl Target {
    fn accepts(self, x: f64) -> Result<bool, String> {
        match self {
            Self::Around { value, tolerance }
                if value.is_finite() && tolerance.is_finite() && tolerance >= 0. =>
            {
                Ok((x - value).abs() <= tolerance)
            }
            Self::Range { min, max } if min.is_finite() && max.is_finite() && min <= max => {
                Ok((min..=max).contains(&x))
            }
            _ => Err("expected finite target with nonnegative tolerance or ordered range".into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Measure {
    VertexCount,
    EdgeCount,
    FaceCount {
        group: Option<String>,
    },
    SurfaceArea,
    Volume,
    Closed,
    ShellCount,
    BoundaryCount,
    BoundaryLength,
    NonManifoldEdges,
    WindingConflicts,
    ZeroAreaFaces,
    UnusedVertices,
    CoincidentSets,
    SelfIntersection {
        pair_budget: usize,
    },
    Extent {
        group: Option<String>,
        direction: Point,
    },
    DirectionalDistance {
        group: Option<String>,
        other: String,
        other_group: Option<String>,
        direction: Point,
    },
    NormalAngle {
        group: String,
        other: String,
        other_group: String,
    },
    Distance {
        other: String,
    },
    Clearance {
        other: String,
    },
    ContactArea {
        other: String,
        tolerance: f64,
    },
    WallThickness {
        samples: usize,
    },
    SectionArea {
        plane: Plane,
    },
    SectionPerimeter {
        plane: Plane,
    },
    SymmetryMaximum {
        plane: Plane,
        samples: usize,
    },
    SymmetryRms {
        plane: Plane,
        samples: usize,
    },
    ChangeMaximum {
        other: String,
        region: Option<Region>,
        samples: usize,
    },
    ChangeMean {
        other: String,
        region: Option<Region>,
        samples: usize,
    },
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pass,
    Fail,
    Inapplicable,
    NoEvidence,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Accuracy {
    Exact,
    Sampled,
}

#[derive(Debug, Serialize)]
pub struct Evidence {
    pub value: f64,
    pub accuracy: Accuracy,
    pub samples: Option<usize>,
    /// Where the value was measured: the two ends of an extent, gap, wall or
    /// worst deviation. For `clearance` and `contact_area` it is the closest
    /// pair of surface points. That pair locates the contact. It does not
    /// span the reported depth or area.
    pub points: Option<[Point; 2]>,
}
impl Evidence {
    fn exact(value: f64) -> Self {
        Self {
            value,
            accuracy: Accuracy::Exact,
            samples: None,
            points: None,
        }
    }
    fn sampled(value: f64, count: usize) -> Self {
        Self {
            value,
            accuracy: Accuracy::Sampled,
            samples: Some(count),
            points: None,
        }
    }
    fn at(mut self, points: [Point; 2]) -> Self {
        self.points = Some(points);
        self
    }
}

#[derive(Debug, Serialize)]
pub struct CheckResult<'a> {
    #[serde(flatten)]
    pub check: &'a Check,
    pub status: Status,
    pub evidence: Option<Evidence>,
    pub reason: Option<String>,
}

enum Unavailable {
    Inapplicable(String),
    Missing(String),
}
impl From<String> for Unavailable {
    fn from(s: String) -> Self {
        Self::Missing(s)
    }
}
impl From<&str> for Unavailable {
    fn from(s: &str) -> Self {
        Self::Missing(s.into())
    }
}

impl Measure {
    fn units(&self, scene: &str) -> String {
        use Measure::*;
        match self {
            Volume => format!("{scene}^3"),
            SurfaceArea | SectionArea { .. } | ContactArea { .. } => format!("{scene}^2"),
            NormalAngle { .. } => "deg".into(),
            VertexCount
            | EdgeCount
            | FaceCount { .. }
            | Closed
            | ShellCount
            | BoundaryCount
            | NonManifoldEdges
            | WindingConflicts
            | ZeroAreaFaces
            | UnusedVertices
            | CoincidentSets
            | SelfIntersection { .. } => String::new(),
            _ => scene.into(),
        }
    }
}

fn evaluate(
    check: &Check,
    parts: &BTreeMap<&str, &Mesh>,
    scene: &str,
) -> Result<Evidence, Unavailable> {
    use Measure::*;
    let get = |name: &str| {
        parts
            .get(name)
            .copied()
            .ok_or_else(|| format!("missing part '{name}'"))
    };
    let mesh = get(&check.part)?;
    let units = check.measure.units(scene);
    if check.units != units {
        return Err(Unavailable::Inapplicable(format!(
            "expected units '{units}', got '{}'",
            check.units
        )));
    }
    let exact = Evidence::exact;
    let topology = || describe(mesh, None);
    let boundary_loops = || -> Result<_, String> {
        let d = topology()?;
        d.boundary_loops
            .ok_or_else(|| d.boundary_error.unwrap_or_default())
    };
    let evidence = match &check.measure {
        VertexCount => exact(mesh.vertex_count() as f64),
        FaceCount { group } => exact(match group {
            Some(name) => crate::measure::distinct_faces(crate::group_faces(mesh, name)?),
            None => mesh.face_count(),
        } as f64),
        SurfaceArea => exact(mesh.measure().surface_area),
        Volume => {
            if !mesh.edge_topology().is_closed() {
                return Err(Unavailable::Inapplicable(
                    "volume requires a closed, consistently wound surface".into(),
                ));
            }
            exact(mesh.measure().volume.ok_or("shell volume is ambiguous")?)
        }
        Closed => exact(u8::from(mesh.edge_topology().is_closed()) as f64),
        EdgeCount => exact(topology()?.edge_count as f64),
        ShellCount => exact(topology()?.shell_count as f64),
        BoundaryCount => exact(boundary_loops()?.len() as f64),
        BoundaryLength => exact(boundary_loops()?.iter().map(|b| b.length).sum()),
        NonManifoldEdges => exact(topology()?.non_manifold_edges.len() as f64),
        WindingConflicts => exact(topology()?.winding_conflicts.len() as f64),
        ZeroAreaFaces => exact(topology()?.zero_area_faces.len() as f64),
        UnusedVertices => exact(topology()?.unused_vertices.len() as f64),
        CoincidentSets => exact(topology()?.coincident_vertices.len() as f64),
        SelfIntersection { pair_budget } => {
            match crate::describe::intersection_test(mesh, Some(*pair_budget)) {
                IntersectionTest::NotChecked { reason } => {
                    return Err(format!("not checked: {reason}").into());
                }
                IntersectionTest::Checked { first_pair } => {
                    exact(u8::from(first_pair.is_some()) as f64)
                }
            }
        }
        Extent { group, direction } => {
            let e = extent(mesh, group.as_deref(), *direction)?;
            exact(e.length).at(e.points)
        }
        DirectionalDistance {
            group,
            other,
            other_group,
            direction,
        } => exact(directional_distance(
            mesh,
            group.as_deref(),
            get(other)?,
            other_group.as_deref(),
            *direction,
        )?),
        NormalAngle {
            group,
            other,
            other_group,
        } => exact(normal_angle(mesh, group, get(other)?, other_group)?),
        Distance { other } => {
            let (distance, points) =
                surface_distance(&Surface::new(mesh)?, &Surface::new(get(other)?)?)?;
            exact(distance).at(points)
        }
        Clearance { other } | ContactArea { other, .. } => {
            let tolerance = if let ContactArea { tolerance, .. } = check.measure {
                tolerance
            } else {
                0.
            };
            let other = get(other)?;
            let r = relate(mesh, other, tolerance)?;
            match check.measure {
                ContactArea { .. } if r.contact_samples[0] > 0 => {
                    Evidence::sampled(r.contact_area[0], r.contact_samples[0])
                }
                ContactArea { .. } => exact(r.contact_area[0]),
                Clearance { .. } if r.overlap_samples > 0 => {
                    let value = if let Contact::Overlapping { estimated_depth } = r.contact {
                        -estimated_depth
                    } else {
                        r.distance
                    };
                    Evidence::sampled(value, r.overlap_samples)
                }
                _ => {
                    // With overlapping bounds, surface distance alone cannot
                    // establish clearance when there is no solid evidence.
                    let bounds = |m: &Mesh| {
                        crate::math::bounds(m.indices().iter().map(|&i| m.positions()[i as usize]))
                            .unwrap()
                    };
                    if crate::relation::bounds_depth(&bounds(mesh), &bounds(other)) > 0. {
                        return Err("no solid clearance evidence within shared bounds".into());
                    }
                    exact(r.distance)
                }
            }
            .at(r.points)
        }
        WallThickness { samples } => {
            let t = wall_thickness(mesh, *samples)?;
            Evidence::sampled(
                t.minimum.ok_or("no inward ray hit a second surface")?,
                t.samples,
            )
            .at(t.points.unwrap())
        }
        SectionArea { plane } => {
            let cut = section(mesh, *plane)?;
            if cut.loops.iter().any(|path| !path.closed) {
                return Err(Unavailable::Inapplicable(
                    "open section has no enclosed area".into(),
                ));
            }
            exact(
                cut.area
                    .ok_or("crossing section contours have ambiguous area")?,
            )
        }
        SectionPerimeter { plane } => exact(section(mesh, *plane)?.perimeter),
        SymmetryMaximum { plane, samples } | SymmetryRms { plane, samples } => {
            let s = symmetry(mesh, *plane, *samples)?;
            let x = if matches!(check.measure, SymmetryRms { .. }) {
                s.rms
            } else {
                s.maximum
            };
            Evidence::sampled(x, s.samples).at(s.points)
        }
        ChangeMaximum {
            other,
            region,
            samples,
        }
        | ChangeMean {
            other,
            region,
            samples,
        } => {
            let c = compare(mesh, get(other)?, region.as_ref(), *samples)?;
            if c.unchanged {
                exact(0.)
            } else {
                let (Some(a), Some(b)) = (c.forward, c.reverse) else {
                    return Err("no surface for comparison in one version".into());
                };
                let worst = if a.maximum > b.maximum { &a } else { &b };
                let x = if matches!(check.measure, ChangeMean { .. }) {
                    (a.mean + b.mean) * 0.5
                } else {
                    worst.maximum
                };
                Evidence::sampled(x, a.samples + b.samples).at(worst.points)
            }
        }
    };
    finite(evidence.value)?;
    Ok(evidence)
}

/// Preserve request order. Each result includes its full selector and target,
/// even when there is no measurement or units are incompatible.
pub fn run_checks<'a, 'b>(
    parts: impl IntoIterator<Item = (&'a str, &'a Mesh)>,
    scene_units: &str,
    checks: &'b [Check],
) -> Vec<CheckResult<'b>> {
    let parts = parts.into_iter().collect();
    checks
        .iter()
        .map(|check| {
            let (status, evidence, reason) = match evaluate(check, &parts, scene_units) {
                Ok(e) => match check.target.accepts(e.value) {
                    Ok(true) => (Status::Pass, Some(e), None),
                    Ok(false) => (Status::Fail, Some(e), None),
                    Err(s) => (Status::NoEvidence, Some(e), Some(s)),
                },
                Err(Unavailable::Inapplicable(s)) => (Status::Inapplicable, None, Some(s)),
                Err(Unavailable::Missing(s)) => (Status::NoEvidence, None, Some(s)),
            };
            CheckResult {
                check,
                status,
                evidence,
                reason,
            }
        })
        .collect()
}
