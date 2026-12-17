use crate::{EngineIdentity, Result, Results, Series, Trial, Workload};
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

fn complete_checks(series: &Series, tolerance: f64) -> bool {
    let expected = series.workload.parts();
    series.samples.iter().all(|s| {
        [s.data.as_ref(), s.copy.as_ref()].into_iter().all(|path| {
            path.is_some_and(|b| {
                b.checks.len() == expected.len()
                    && expected.iter().all(|&part| {
                        b.checks
                            .iter()
                            .any(|c| c.part == part && c.matches(tolerance))
                    })
            })
        })
    })
}

struct Peaks {
    name: Workload,
    server: f64,
    blender: Option<f64>,
    lower_bound: bool,
}

fn above_idle(out: &mut String, peaks: &[Peaks]) -> Result<()> {
    if peaks.iter().all(|p| p.name == Workload::Idle) {
        return Ok(());
    }
    let Some(idle) = peaks.iter().find(|p| p.name == Workload::Idle) else {
        writeln!(
            out,
            "\nAbove-idle estimates unavailable without the idle workload."
        )?;
        return Ok(());
    };
    writeln!(
        out,
        "\nPeak minus idle peak in MiB. These estimates use independent medians and change no target.\n"
    )?;
    writeln!(out, "| Work | mw serve | Lower Blender peak |")?;
    writeln!(out, "| --- | ---: | ---: |")?;
    for p in peaks.iter().filter(|p| p.name != Workload::Idle) {
        let blender = p
            .blender
            .zip(idle.blender)
            .map_or_else(|| "—".into(), |(peak, base)| format!("{:.2}", peak - base));
        let limit = if p.lower_bound { " (lower bound)" } else { "" };
        writeln!(
            out,
            "| {:?} | {:.2}{limit} | {blender} |",
            p.name,
            p.server - idle.server
        )?;
    }
    Ok(())
}

pub fn render(r: &Results) -> Result<String> {
    if r.series.is_empty() || r.repeats == 0 {
        return Err("empty benchmark".into());
    }
    let mut out = format!(
        "{} · {} · benchmark build {} {} · benchmark checkout {} · mw version, profile and revision {} · repetitions {} · scale {} · {}\n\n",
        r.date_utc,
        r.platform,
        r.benchmark_version,
        r.benchmark_profile,
        r.benchmark_checkout,
        match r.engine_version_profile_revision {
            EngineIdentity::AssumedMatchingBenchmark => "assumed to match the benchmark",
            EngineIdentity::Unknown => "unknown",
        },
        r.repeats,
        r.scale,
        r.blender_version.as_ref().map_or_else(
            || "engine only (Blender unavailable)".into(),
            |s| format!("Blender {s}")
        )
    );
    writeln!(
        out,
        "Median (minimum–maximum). Start is cold to ready. Build and edit use warm processes except for **mw run**, which includes launch and exit on every call. Its start cell is OS spawn time only. Edit pools all revisions.\n\nEvery peak includes idle memory, and each modeling request in mw (a fresh helper for serve) saves a revision, reloads unchanged outputs from disk and measures selected parts, while Blender retains unchanged evaluated meshes in memory.\n"
    )?;
    if r.series
        .iter()
        .flat_map(|s| &s.samples)
        .any(|s| s.run.is_some() && s.artifacts_match.is_none())
    {
        writeln!(
            out,
            "Earlier measurements lack one-shot byte checks and exit counters. Comparisons cover the server and Blender only.\n"
        )?;
    }
    writeln!(
        out,
        "| Work | Metric | mw serve | mw run | Blender data | Blender copy |"
    )?;
    writeln!(out, "| --- | --- | ---: | ---: | ---: | ---: |")?;
    let mut notes = String::new();
    let mut coverage = String::new();
    let mut peaks = Vec::new();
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
        for (col, mode) in cols
            .iter()
            .zip(["mw serve", "mw run", "Blender data", "Blender copy"])
        {
            for (i, trial) in col.iter().enumerate() {
                if trial.build_ms.is_some() == idle || trial.edits_ms.len() != name.edits(r.scale) {
                    return Err(format!(
                        "wrong build or edit count for {name:?}, {mode}, repetition {}",
                        i + 1
                    )
                    .into());
                }
            }
        }
        let lower_bound = |i: usize| !idle && cols[i].iter().any(|t| t.peak_lower_bound);
        let mut row = |label: &str, get: fn(&Trial) -> Vec<f64>| -> Result<[Option<Summary>; 4]> {
            let cells = cols
                .each_ref()
                .map(|col| summarize(col.iter().flat_map(|t| get(t)).collect()));
            let mut formatted = cells.each_ref().map(format_cell);
            if label == "Peak MiB" {
                for (i, cell) in formatted[..2].iter_mut().enumerate() {
                    if lower_bound(i) {
                        cell.push_str(" (lower bound)");
                    }
                }
            }
            let [a, b, c, d] = formatted;
            writeln!(out, "| {name:?} | {label} | {a} | {b} | {c} | {d} |")?;
            Ok(cells)
        };
        let peak = row("Peak MiB", |t| vec![t.peak_bytes as f64 / MIB])?;
        let medians = Peaks {
            name,
            server: peak[0].as_ref().unwrap().median,
            blender: peak[2..]
                .iter()
                .flatten()
                .map(|s| s.median)
                .reduce(f64::min),
            lower_bound: lower_bound(0),
        };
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
            peaks.push(medians);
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
        let unsampled = requests.clone().filter(|t| t.live_samples == 0);
        let unseen = unsampled.clone().filter(|t| t.exit_peak.is_none()).count();
        let exit_only = unsampled.count() - unseen;
        writeln!(
            coverage,
            "\n**{name:?}** · {} helpers · {unseen} unseen · {exit_only} with an exit counter but no concurrent sample.",
            requests.count()
        )?;
        let mismatch = series
            .samples
            .iter()
            .any(|s| s.artifacts_match == Some(false));
        let comparable = !mismatch && blender && complete_checks(series, r.tolerance);
        let mut checks = series
            .samples
            .iter()
            .flat_map(|s| s.data.iter().chain(&s.copy))
            .flat_map(|b| &b.checks);
        write!(notes, "- **{name:?}** ")?;
        if !comparable {
            writeln!(
                notes,
                "**not comparable** ({}).",
                if mismatch {
                    "mw run and mw serve artifact bytes differ"
                } else if blender {
                    "geometry check failed or missing"
                } else {
                    "no Blender"
                }
            )?;
            if let Some(bad) = checks.find(|c| !c.matches(r.tolerance)) {
                writeln!(
                    notes,
                    "  {} vertex and face counts {:?} in mw and {:?} in Blender, distance {:.3e} diagonals.",
                    bad.part, bad.mw_counts, bad.blender_counts, bad.fraction
                )?;
            }
            if !blender && !mismatch {
                peaks.push(medians);
            }
            continue;
        }
        let worst = checks.clone().map(|c| c.fraction).fold(0., f64::max);
        if name == Workload::One {
            let [v, f] = checks.next().unwrap().mw_counts;
            write!(notes, "Both engines produced {v} vertices and {f} faces. ")?;
        }
        write!(notes, "Worst distance {worst:.3e} diagonals. ")?;
        let ratio = medians.server / medians.blender.unwrap();
        peaks.push(medians);
        if r.scale != 1. {
            writeln!(notes, "Scaled trial only.")?;
            continue;
        }
        if lower_bound(0) {
            write!(
                notes,
                "Server tree {:.1}% of Blender peak based on lower bounds. Half-RAM verdict withheld.",
                ratio * 100.
            )?;
        } else {
            write!(
                notes,
                "Server tree {:.1}% of Blender peak, half-RAM target **{}**.",
                ratio * 100.,
                verdict(ratio <= 0.5)
            )?;
        }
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
    above_idle(&mut out, &peaks)?;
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

    fn measured(workload: Workload) -> Results {
        let trial = || Trial {
            build_ms: Some(4.),
            edits_ms: vec![1.; workload.edits(1.)],
            peak_bytes: 10 << 20,
            ..Default::default()
        };
        let blender = || Blender {
            trial: Trial {
                peak_bytes: 50 << 20,
                ..trial()
            },
            checks: workload
                .parts()
                .iter()
                .map(|&part| Check {
                    part: part.into(),
                    mw_counts: [4, 1],
                    blender_counts: [4, 1],
                    fraction: 0.,
                    frame_area_volume_match: None,
                })
                .collect(),
        };
        Results {
            date_utc: String::new(),
            processor: String::new(),
            ram_class_gib: 0,
            platform: String::new(),
            benchmark_checkout: String::new(),
            benchmark_version: String::new(),
            benchmark_profile: String::new(),
            engine_version_profile_revision: EngineIdentity::Unknown,
            blender_version: Some("test".into()),
            memory_method: String::new(),
            tolerance: crate::geometry::TOLERANCE,
            repeats: 1,
            scale: 1.,
            series: vec![Series {
                workload,
                samples: vec![Sample {
                    serve: trial(),
                    run: Some(trial()),
                    artifacts_match: Some(true),
                    data: Some(blender()),
                    copy: Some(blender()),
                }],
            }],
        }
    }

    fn withheld(r: &Results) {
        let table = render(r).unwrap();
        assert!(table.contains("not comparable"));
        assert!(!table.contains("**met**"));
    }

    #[test]
    fn unequal_geometry_never_passes_targets() {
        let mut r = measured(Workload::One);
        assert!(render(&r).unwrap().contains("half-RAM target **met**"));
        r.series[0].samples[0].artifacts_match = Some(false);
        withheld(&r);
        r.series[0].samples[0].artifacts_match = Some(true);
        r.series[0].samples[0].data.as_mut().unwrap().checks[0].blender_counts[1] = 2;
        withheld(&r);
    }

    #[test]
    fn every_repetition_and_path_needs_each_part_once() {
        let mut r = measured(Workload::Four);
        r.repeats = 2;
        let mut second = measured(Workload::Four);
        r.series[0].samples.append(&mut second.series[0].samples);
        r.series[0].samples[1]
            .copy
            .as_mut()
            .unwrap()
            .checks
            .reverse();
        assert!(render(&r).unwrap().contains("half-RAM target **met**"));
        r.series[0].samples[1].copy.as_mut().unwrap().checks[0].part = "p0".into();
        withheld(&r);
        let s = &mut r.series[0].samples[1];
        let copy = &mut s.copy.as_mut().unwrap().checks;
        copy[0].part = "p3".into();
        s.data.as_mut().unwrap().checks.append(copy);
        withheld(&r);
    }

    #[test]
    fn timing_counts_apply_per_trial_at_the_requested_scale() {
        let mut r = measured(Workload::Small);
        r.series[0].samples[0].serve.edits_ms.clear();
        assert!(render(&r).is_err());
        r.scale = 0.4;
        let s = &mut r.series[0].samples[0];
        s.serve.edits_ms = vec![1.; 8];
        s.run.as_mut().unwrap().edits_ms.truncate(8);
        s.data.as_mut().unwrap().trial.edits_ms.truncate(8);
        s.copy.as_mut().unwrap().trial.edits_ms.truncate(8);
        assert!(render(&r).unwrap().contains("Scaled trial only"));
        r.series[0].samples[0].data.as_mut().unwrap().trial.build_ms = None;
        assert!(render(&r).is_err());
    }

    #[test]
    fn unseen_helpers_are_distinct_from_exit_only_readings() {
        let mut r = measured(Workload::One);
        let trial = &mut r.series[0].samples[0].serve;
        trial.peak_lower_bound = true;
        trial.requests = [None, Some(150)]
            .map(|exit_peak| crate::memory::Tree {
                sampled_peak: 0,
                live_samples: 0,
                helper_peak: 100,
                server_min: 20,
                exit_peak,
            })
            .into();
        let table = render(&r).unwrap();
        assert!(table.contains("2 helpers · 1 unseen · 1 with an exit counter"));
        assert!(table.contains("based on lower bounds"));
    }

    #[test]
    fn old_peaks_cannot_establish_the_memory_target() {
        let mut json = serde_json::to_value(measured(Workload::Small)).unwrap();
        let sample = &mut json["series"][0]["samples"][0];
        for mode in ["serve", "run"] {
            sample[mode]
                .as_object_mut()
                .unwrap()
                .remove("peak_lower_bound");
        }
        sample.as_object_mut().unwrap().remove("artifacts_match");
        let table = render(&serde_json::from_value(json).unwrap()).unwrap();
        assert_eq!(table.matches("(lower bound)").count(), 2);
        assert!(table.contains("based on lower bounds"));
        assert!(!table.contains("half-RAM target **met**"));
        assert!(table.contains("Median revision under 100 ms **met**"));
    }

    #[test]
    fn estimates_use_the_lower_blender_median_and_idle_peaks() {
        let mut r = measured(Workload::One);
        r.series[0].samples[0]
            .copy
            .as_mut()
            .unwrap()
            .trial
            .peak_bytes = 40 << 20;
        let idle = |peak: u64| Trial {
            peak_bytes: peak << 20,
            resident_bytes: Some(1 << 20),
            ..Default::default()
        };
        r.series.push(Series {
            workload: Workload::Idle,
            samples: vec![Sample {
                serve: idle(4),
                run: None,
                artifacts_match: None,
                data: Some(Blender {
                    trial: idle(15),
                    checks: vec![],
                }),
                copy: None,
            }],
        });
        let table = render(&r).unwrap();
        assert!(table.contains("| One | 6.00 | 25.00 |"));
        assert!(table.contains("25.0% of Blender peak"));
    }
}
