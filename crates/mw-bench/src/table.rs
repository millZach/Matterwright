use crate::{Result, Results, Series, Trial, Workload};
use std::fmt::Write;

const MIB: f64 = 1_048_576.;

#[derive(Debug, PartialEq)]
struct Summary {
    median: f64,
    min: f64,
    max: f64,
}
fn summarize(mut values: Vec<f64>) -> Option<Summary> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable_by(f64::total_cmp);
    let n = values.len();
    Some(Summary {
        median: (values[(n - 1) / 2] + values[n / 2]) / 2.,
        min: values[0],
        max: values[n - 1],
    })
}

fn format_cell(s: &Option<Summary>) -> String {
    match s {
        Some(s) => format!("{:.2} ({:.2}–{:.2})", s.median, s.min, s.max),
        None => "—".into(),
    }
}

fn columns(series: &Series) -> [Vec<&Trial>; 4] {
    let mut cols: [Vec<_>; 4] = std::array::from_fn(|_| vec![]);
    for s in &series.samples {
        cols[0].push(&s.serve);
        if let Some(t) = &s.run {
            cols[1].push(t);
        }
        if let Some(t) = &s.data {
            cols[2].push(&t.trial);
        }
        if let Some(t) = &s.copy {
            cols[3].push(&t.trial);
        }
    }
    cols
}

fn verdict(ok: bool) -> &'static str {
    if ok { "met" } else { "missed" }
}

pub fn render(r: &Results) -> Result<String> {
    if r.series.is_empty() || r.repeats == 0 {
        return Err("empty benchmark".into());
    }
    let mut out = format!(
        "{} · {} · {} · mw {} · repetitions {} · scale {} · {}\n\n",
        r.date_utc,
        r.platform,
        r.profile,
        r.workspace_version,
        r.repeats,
        r.scale,
        r.blender_version.as_ref().map_or_else(
            || "engine only (Blender unavailable)".into(),
            |s| format!("Blender {s}")
        )
    );
    writeln!(
        out,
        "Median (minimum–maximum). Start is cold to ready. Build and edit use warm processes except for **mw run**, which includes launch and exit on every call. Its start cell is OS spawn time only. Edit pools all revisions.\n"
    )?;
    writeln!(
        out,
        "| Work | Metric | mw serve | mw run | Blender data | Blender copy |"
    )?;
    writeln!(out, "| --- | --- | ---: | ---: | ---: | ---: |")?;
    let mut notes = String::new();
    let mut coverage = String::new();
    for series in &r.series {
        let name = series.workload;
        let idle = name == Workload::Idle;
        let cols = columns(series);
        let complete =
            |col: usize, expected: bool| cols[col].len() == if expected { r.repeats } else { 0 };
        let blender = r.blender_version.is_some();
        if !complete(0, true)
            || !complete(1, !idle)
            || !complete(2, blender)
            || !complete(3, blender && !idle)
        {
            return Err(format!("missing or unexpected samples for {name:?}").into());
        }
        let mut row = |label: &str, get: fn(&Trial) -> Vec<f64>| -> Result<[Option<Summary>; 4]> {
            let cells = cols
                .each_ref()
                .map(|col| summarize(col.iter().flat_map(|t| get(t)).collect()));
            let [a, b, c, d] = cells.each_ref().map(format_cell);
            writeln!(out, "| {name:?} | {label} | {a} | {b} | {c} | {d} |")?;
            Ok(cells)
        };
        let peak = row("Peak MiB", |t| vec![t.peak_bytes as f64 / MIB])?;
        let resident = row("Waiting MiB", |t| {
            t.resident_bytes
                .map(|n| n as f64 / MIB)
                .into_iter()
                .collect()
        })?;
        row("Start ms", |t| {
            t.startup_ms
                .into_iter()
                .chain(t.spawn_ms.iter().copied())
                .collect()
        })?;
        if idle {
            let server = &resident[0]
                .as_ref()
                .ok_or("missing idle server measurement")?;
            writeln!(
                notes,
                "- Idle under 50 MiB **{}**.",
                verdict(server.median < 50.)
            )?;
            continue;
        }
        row("Build ms", |t| t.build_ms.into_iter().collect())?;
        let edits = row("Edit ms", |t| t.edits_ms.clone())?;
        let requests = cols[0].iter().flat_map(|t| &t.requests);
        let missed = requests.clone().filter(|t| t.live_samples == 0).count();
        if missed > 0 {
            writeln!(
                coverage,
                "\n{name:?} sampling missed {missed} of {} helpers. Their estimates pair each helper’s own peak with pre-request server memory.",
                requests.count()
            )?;
        }
        let checks: Vec<_> = series
            .samples
            .iter()
            .flat_map(|s| s.data.iter().chain(&s.copy))
            .flat_map(|b| &b.checks)
            .collect();
        let expected = match name {
            Workload::Small => 3,
            Workload::Four => 4,
            _ => 1,
        };
        let comparable = blender
            && checks.len() == 2 * r.repeats * expected
            && checks.iter().all(|c| c.matches(r.tolerance));
        write!(notes, "- **{name:?}** ")?;
        if !comparable {
            writeln!(
                notes,
                "**not comparable** ({}).",
                if blender {
                    "geometry check failed or missing"
                } else {
                    "no Blender"
                }
            )?;
            if let Some(bad) = checks.iter().find(|c| !c.matches(r.tolerance)) {
                writeln!(
                    notes,
                    "  {} vertex and face counts {:?} in mw and {:?} in Blender, distance {:.3e} diagonals.",
                    bad.part, bad.mw_counts, bad.blender_counts, bad.fraction
                )?;
            }
            continue;
        }
        let worst = checks.iter().map(|c| c.fraction).fold(0., f64::max);
        if name == Workload::One {
            let [v, f] = checks[0].mw_counts;
            write!(notes, "Both engines produced {v} vertices and {f} faces. ")?;
        }
        write!(notes, "Worst distance {worst:.3e} diagonals. ")?;
        if r.scale != 1. {
            writeln!(notes, "Scaled trial only.")?;
            continue;
        }
        let baseline = peak[2..]
            .iter()
            .flatten()
            .map(|s| s.median)
            .fold(f64::INFINITY, f64::min);
        let ratio = peak[0].as_ref().unwrap().median / baseline;
        write!(
            notes,
            "Server tree {:.1}% of Blender peak, half-RAM target **{}**.",
            ratio * 100.,
            verdict(ratio <= 0.5)
        )?;
        if name == Workload::Small {
            let edit = edits[0].as_ref().ok_or("missing revision times")?;
            write!(
                notes,
                " Median revision under 100 ms **{}**.",
                verdict(edit.median < 100.)
            )?;
        }
        writeln!(notes)?;
    }
    writeln!(out, "\n{notes}\n{}", r.memory_method)?;
    out.push_str(&coverage);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Blender, Sample, geometry::Check};

    #[test]
    fn median_and_range() {
        assert_eq!(
            summarize(vec![4., 2., 8., 3.]),
            Some(Summary {
                median: 3.5,
                min: 2.,
                max: 8.
            })
        );
        assert_eq!(
            format_cell(&summarize(vec![3., 2., 7.])),
            "3.00 (2.00–7.00)"
        );
    }

    #[test]
    fn unequal_geometry_never_passes_targets() {
        let blender = || Blender {
            trial: Trial {
                peak_bytes: 1000,
                ..Default::default()
            },
            checks: vec![Check {
                part: "p0".into(),
                mw_counts: [4, 1],
                blender_counts: [4, 2],
                fraction: 0.,
                frame_area_volume_match: None,
            }],
        };
        let r = Results {
            date_utc: String::new(),
            processor: String::new(),
            ram_class_gib: 0,
            platform: String::new(),
            commit: String::new(),
            workspace_version: String::new(),
            profile: String::new(),
            blender_version: Some("test".into()),
            memory_method: String::new(),
            tolerance: crate::geometry::TOLERANCE,
            repeats: 1,
            scale: 1.,
            series: vec![Series {
                workload: Workload::One,
                samples: vec![Sample {
                    serve: Trial::default(),
                    run: Some(Trial::default()),
                    data: Some(blender()),
                    copy: Some(blender()),
                }],
            }],
        };
        let table = render(&r).unwrap();
        assert!(table.contains("not comparable"));
        assert!(!table.contains("**met**"));
    }
}
