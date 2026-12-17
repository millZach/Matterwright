use crate::{
    Focus, Options, Parts, Pass, Rgb, Sample, Swatch,
    camera::Frame,
    draw::{ADDED, CHANGED, PAPER, REMOVED},
    focus::{self, Rays},
    surface::{GHOST, INK, Surface},
};
use mw_inspect::RayScene;
use std::{collections::BTreeMap, thread};

pub struct View {
    pub colors: Vec<Rgb>,
    pub samples: Vec<Sample>,
}

pub fn views(
    parts: Parts<'_>,
    o: &Options,
    ids: &BTreeMap<&str, u32>,
    legend: &[Swatch],
    frames: &[Frame],
) -> Result<Vec<View>, String> {
    let selected = focus::selected(o);
    let included = parts
        .iter()
        .copied()
        .filter(|(name, _)| selected.is_none_or(|s| s == *name));
    let subset = focus::subset(parts, o)?;
    let surfaces = included
        .clone()
        .map(|(name, m)| Ok((name, Surface::new(m, o, legend)?)))
        .collect::<Result<BTreeMap<_, _>, String>>()?;
    let scene = RayScene::build(
        included
            .clone()
            .map(|(name, m)| (name, subset.as_ref().map_or(m, |s| &s.mesh))),
    )?;
    let ghost_box = o.ghost && matches!(o.focus, Some(Focus::Box { .. }));
    let context = if !o.ghost || ghost_box || selected.is_none() {
        None
    } else if matches!(o.pass, Pass::Groups { .. }) {
        // Only a partial group can leave context within this isolated part.
        subset
            .as_ref()
            .map(|_| RayScene::build(included))
            .transpose()?
    } else {
        Some(RayScene::build(parts.iter().copied().filter(
            |(name, _)| subset.is_some() || Some(*name) != selected,
        ))?)
    };
    let rays = Rays {
        scene,
        context: context.as_ref(),
        ghost_box,
        subset: subset.as_ref(),
        focus: o.focus.as_ref(),
    };
    let cap = o
        .threads
        .min(thread::available_parallelism().map_or(1, usize::from));
    let mut views = Vec::new();
    for frame in frames {
        let [w, h] = frame.size;
        let mut view = View {
            colors: vec![PAPER; w * h],
            samples: vec![Sample::MISS; w * h],
        };
        // Workers own disjoint contiguous rows. No ordering or reduction
        // depends on which worker finishes first.
        let block = h.div_ceil(cap) * w;
        thread::scope(|scope| -> Result<(), String> {
            let mut workers = Vec::new();
            let (rays, surfaces) = (&rays, &surfaces);
            for (chunk, (pixels, samples)) in view
                .colors
                .chunks_mut(block)
                .zip(view.samples.chunks_mut(block))
                .enumerate()
            {
                workers.push(
                    thread::Builder::new()
                        .spawn_scoped(scope, move || -> Result<(), String> {
                            for (k, (pixel, sample)) in pixels.iter_mut().zip(samples).enumerate() {
                                let i = chunk * block + k;
                                let Some((origin, dir)) = frame.ray(i % w, i / w) else {
                                    continue;
                                };
                                let Some((hit, ghost)) = rays.cast(origin, dir)? else {
                                    continue;
                                };
                                let part = ids[hit.part];
                                *sample = Sample {
                                    depth: hit.distance,
                                    part,
                                    face: hit.face,
                                };
                                *pixel = if ghost {
                                    GHOST
                                } else {
                                    match o.pass {
                                        Pass::Parts => legend[part as usize].color,
                                        Pass::Depth => [0; 3],
                                        _ => surfaces[hit.part].shade(frame, &o.pass, &hit, dir),
                                    }
                                };
                            }
                            Ok(())
                        })
                        .map_err(|e| format!("cannot start preview worker: {e}"))?,
                );
            }
            for worker in workers {
                worker.join().map_err(|_| "preview worker panicked")??;
            }
            Ok(())
        })?;
        match o.pass {
            Pass::Depth => depth(&mut view),
            Pass::Lines => {
                outlines(&mut view, frame);
                for (&name, surface) in &surfaces {
                    surface.lines(frame, name, ids[name], &rays, &mut view)?;
                }
            }
            _ => {}
        }
        views.push(view);
    }
    Ok(views)
}

fn depth(view: &mut View) {
    let (mut near, mut far) = (f64::INFINITY, 0_f64);
    for (s, pixel) in view.samples.iter().zip(&view.colors) {
        if s.hit() && *pixel != GHOST {
            near = near.min(s.depth);
            far = far.max(s.depth);
        }
    }
    for (s, pixel) in view.samples.iter().zip(&mut view.colors) {
        if s.hit() && *pixel != GHOST {
            let t = if far - near > 32. * f64::EPSILON * far {
                (s.depth - near) / (far - near)
            } else {
                0.
            };
            *pixel = [(215. - 175. * t).round() as u8; 3];
        }
    }
}

fn outlines(view: &mut View, frame: &Frame) {
    let [w, h] = frame.size;
    for (i, &s) in view.samples.iter().enumerate() {
        if !s.hit() || view.colors[i] == GHOST {
            continue;
        }
        let pitch = if frame.perspective {
            frame.pitch * s.depth
        } else {
            frame.pitch
        };
        let silhouette = |j: usize, opposite: Option<usize>| {
            let other = view.samples[j];
            // Padding around a replayed camera is outside the image. A
            // surface crossing that border has no silhouette there.
            if !other.hit() && frame.ray(j % w, j / w).is_none() {
                return false;
            }
            // Grazing views of a continuous slope can span many pixel widths
            // in depth. Only outline a jump beyond the local slope.
            let jump = other.depth - s.depth;
            s.part != other.part
                || (s.face != other.face
                    && jump > 4. * pitch
                    && opposite.is_none_or(|k| {
                        let prev = view.samples[k];
                        prev.part != s.part || jump > 2. * (s.depth - prev.depth).abs()
                    }))
        };
        let left = (i % w > 0).then(|| i - 1);
        let right = (i % w + 1 < w).then_some(i + 1);
        let up = i.checked_sub(w);
        let down = (i + w < w * h).then_some(i + w);
        if left.is_some_and(|j| silhouette(j, right))
            || right.is_some_and(|j| silhouette(j, left))
            || up.is_some_and(|j| silhouette(j, down))
            || down.is_some_and(|j| silhouette(j, up))
        {
            view.colors[i] = INK;
        }
    }
}

pub fn changes(before: &View, after: &View) -> View {
    let n = before.samples.len();
    let mut out = View {
        colors: vec![PAPER; n],
        samples: vec![Sample::MISS; n],
    };
    for (i, (&a, &b)) in before.samples.iter().zip(&after.samples).enumerate() {
        // Re-triangulating the same plane can change the last few bits.
        let roundoff = 32. * f64::EPSILON * a.depth.max(b.depth);
        if a.part != b.part || (a.depth - b.depth).abs() > roundoff {
            out.samples[i] = if b.hit() { b } else { a };
            out.colors[i] = if !a.hit() {
                ADDED
            } else if !b.hit() {
                REMOVED
            } else {
                CHANGED
            };
        }
    }
    out
}
