use crate::{Focus, Options, Parts, Pass, camera::*};
use mw_geom::{Bounds, Mesh, Point};
use mw_inspect::{Hit, RayScene};

fn find<'a>(parts: Parts<'a>, name: &str) -> Result<&'a Mesh, String> {
    parts
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, mesh)| *mesh)
        .ok_or_else(|| format!("unknown part '{name}'"))
}

fn group_ids<'a>(mesh: &'a Mesh, name: &str) -> Result<&'a [u32], String> {
    mesh.face_groups()
        .get(name)
        .filter(|ids| !ids.is_empty())
        .map(Vec::as_slice)
        .ok_or_else(|| format!("unknown or empty group '{name}'"))
}

pub fn polygon(mesh: &Mesh, face: u32) -> &[u32] {
    let [a, b] = range(mesh, face);
    &mesh.indices()[a..b]
}

pub fn range(mesh: &Mesh, face: u32) -> [usize; 2] {
    let i = face as usize;
    [
        mesh.face_offsets()[i] as usize,
        mesh.face_offsets()[i + 1] as usize,
    ]
}

pub fn selected(o: &Options) -> Option<&str> {
    match (&o.focus, &o.pass) {
        (Some(Focus::Part { part } | Focus::Group { part, .. }), _)
        | (_, Pass::Groups { part }) => Some(part),
        _ => None,
    }
}

pub fn framing(parts: Parts<'_>, o: &Options) -> Result<Bounds, String> {
    if let Pass::Groups { part } = &o.pass {
        find(parts, part)?;
        if selected(o) != Some(part.as_str()) {
            return Err("group pass and focus must name the same part".into());
        }
    }
    match &o.focus {
        Some(Focus::Box { min, max }) => {
            if (0..3).any(|i| !min[i].is_finite() || !max[i].is_finite() || min[i] > max[i]) {
                return Err("focus box needs finite ordered bounds".into());
            }
            Ok(Bounds {
                min: *min,
                max: *max,
            })
        }
        Some(Focus::Group { part, group }) => {
            let m = find(parts, part)?;
            bounds(
                group_ids(m, group)?
                    .iter()
                    .flat_map(|&id| polygon(m, id))
                    .map(|&v| m.positions()[v as usize]),
            )
        }
        _ => {
            if let Some(name) = selected(o) {
                Ok(find(parts, name)?.bounds())
            } else {
                bounds(
                    parts
                        .iter()
                        .flat_map(|(_, m)| m.positions().iter().copied()),
                )
            }
        }
    }
}

// RayScene accepts whole meshes. Only a partial group needs a temporary subset. Keep
// original polygon IDs for data, shading, creases and authored boundary tests.
pub struct Subset {
    pub mesh: Mesh,
    pub source: Vec<u32>,
}
pub fn subset(parts: Parts<'_>, o: &Options) -> Result<Option<Subset>, String> {
    let Some(Focus::Group { part, group }) = &o.focus else {
        return Ok(None);
    };
    let m = find(parts, part)?;
    let mut source = group_ids(m, group)?.to_vec();
    source.sort_unstable();
    source.dedup();
    if source.len() == m.face_count() {
        return Ok(None);
    }
    let mut remap = vec![u32::MAX; m.vertex_count()];
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let mut offsets = vec![0];
    for &face in &source {
        for &v in polygon(m, face) {
            let id = &mut remap[v as usize];
            if *id == u32::MAX {
                *id = positions.len() as u32;
                positions.push(m.positions()[v as usize]);
            }
            indices.push(*id);
        }
        offsets.push(indices.len() as u32);
    }
    let mesh = Mesh::new(positions, indices, offsets, Default::default(), vec![])?;
    Ok(Some(Subset { mesh, source }))
}

#[test]
fn group_covering_every_face_borrows_the_mesh_after_deduplication() {
    let mesh = Mesh::new(
        vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]],
        vec![0, 1, 2, 1, 3, 2],
        vec![0, 3, 6],
        [("all".into(), vec![1, 0, 1]), ("one".into(), vec![1, 1])].into(),
        vec![],
    )
    .unwrap();
    let select = |group: &str| {
        subset(
            &[("plate", &mesh)],
            &Options {
                focus: Some(Focus::Group {
                    part: "plate".into(),
                    group: group.into(),
                }),
                ghost: true,
                ..Options::default()
            },
        )
        .unwrap()
    };
    assert!(select("all").is_none());
    assert_eq!(select("one").unwrap().source, [1]);
}

pub struct Rays<'a> {
    pub scene: RayScene<'a>,
    pub context: Option<&'a RayScene<'a>>,
    pub ghost_box: bool,
    pub subset: Option<&'a Subset>,
    pub focus: Option<&'a Focus>,
}

impl<'a> Rays<'a> {
    // Both pixel centers and feature points see the selection first. Ghosts
    // fill missed pixels but never occlude an edge of the selection.
    pub fn selected_hit(&self, origin: Point, dir: Point) -> Result<Option<Hit<'a>>, String> {
        let mut hit = if let Some(Focus::Box { min, max }) = self.focus {
            self.clipped(origin, dir, *min, *max)?
        } else {
            self.scene.cast_ray(origin, dir)?
        };
        if let Some(ref mut h) = hit
            && let Some(s) = self.subset
        {
            h.face = s.source[h.face as usize];
        }
        Ok(hit)
    }

    pub fn cast(&self, origin: Point, dir: Point) -> Result<Option<(Hit<'a>, bool)>, String> {
        let hit = self.selected_hit(origin, dir)?;
        if hit.is_none()
            && let Some(ctx) = if self.ghost_box {
                Some(&self.scene)
            } else {
                self.context
            }
        {
            return Ok(ctx.cast_ray(origin, dir)?.map(|h| (h, true)));
        }
        Ok(hit.map(|h| (h, false)))
    }

    // Move the ray origin to the box entrance. A foreground surface outside
    // the box must not hide selected geometry. Preserve camera-space distance.
    fn clipped(
        &self,
        origin: Point,
        dir: Point,
        min: Point,
        max: Point,
    ) -> Result<Option<Hit<'a>>, String> {
        let (mut near, mut far) = (0_f64, f64::INFINITY);
        for i in 0..3 {
            if dir[i] == 0. {
                if origin[i] < min[i] || origin[i] > max[i] {
                    return Ok(None);
                }
            } else {
                let a = (min[i] - origin[i]) / dir[i];
                let b = (max[i] - origin[i]) / dir[i];
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
        }
        if near > far || !near.is_finite() {
            return Ok(None);
        }
        let pad = 32. * f64::EPSILON * near;
        let mut entry = add(origin, mul(dir, near - pad));
        'cast: while let Some(mut hit) = self.scene.cast_ray(entry, dir)? {
            for i in 0..3 {
                // The allowance belongs to the face, independent of camera distance.
                let below = min[i] - hit.point[i] > 8. * f64::EPSILON * min[i].abs();
                let above = hit.point[i] - max[i] > 8. * f64::EPSILON * max[i].abs();
                if (below && dir[i] > 0.) || (above && dir[i] < 0.) {
                    // A surface in the pad hid the selection. Retry once at the
                    // inclusive entrance, clamping roundoff back onto the box.
                    let next = std::array::from_fn(|j| {
                        dir[j].mul_add(near, origin[j]).clamp(min[j], max[j])
                    });
                    if dot(sub(next, entry), dir) <= 0. {
                        return Ok(None);
                    }
                    entry = next;
                    continue 'cast;
                }
                if below || above {
                    return Ok(None);
                }
            }
            hit.distance += dot(sub(entry, origin), dir);
            return Ok(Some(hit));
        }
        Ok(None)
    }
}
