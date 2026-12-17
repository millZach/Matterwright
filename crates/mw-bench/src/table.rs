use crate::{Blender, EngineIdentity, FORMAT, Result, Results, Series, Trial, Workload};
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

fn each_part_once(b: &Blender, expected: &[&str]) -> bool {
    b.checks.len() == expected.len()
        && expected
            .iter()
            .all(|&part| b.checks.iter().any(|c| c.part == part))
}

fn complete_checks(series: &Series, tolerance: f64) -> bool {
    let expected = series.workload.parts();
    series.samples.iter().all(|s| {
        [s.data.as_ref(), s.copy.as_ref()].into_iter().all(|path| {
            path.is_some_and(|b| {
                each_part_once(b, expected) && b.checks.iter().all(|c| c.matches(tolerance))
            })
        })
    })
}

struct Peaks {
    name: Workload,
    server: f64,
    blender: Option<f64>,
    incomplete: bool,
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
        let mark = if p.incomplete { " (incomplete)" } else { "" };
        writeln!(
            out,
            "| {:?} | {:.2}{mark} | {blender} |",
            p.name,
            p.server - idle.server
        )?;
    }
    Ok(())
}

pub fn render(r: &Results) -> Result<String> {
    let legacy = match r.format {
        None => true,
        Some(FORMAT) => false,
        Some(n) => return Err(format!("unsupported benchmark format {n}").into()),
    };
    if r.series.is_empty() || r.repeats == 0 {
        return Err("empty benchmark".into());
    }
    let engine = match (r.engine_version_profile_revision, legacy) {
        (Some(EngineIdentity::AssumedMatchingBenchmark), _) => "assumed to match the benchmark",
        (Some(EngineIdentity::Unknown), _) | (None, true) => "unknown",
        (None, false) => return Err("missing engine identity".into()),
    };
    let mut out = format!(
        "{} · {} · benchmark build {} {} · benchmark checkout {} · mw version, profile and revision {} · repetitions {} · scale {} · {}\n\n",
        r.date_utc,
        r.platform,
        r.benchmark_version,
        r.benchmark_profile,
        r.benchmark_checkout,
        engine,
        r.repeats,
        r.scale,
        r.blender_version.as_ref().map_or_else(
            || "engine only (Blender unavailable)".into(),
            |s| format!("Blender {s}")
        )
    );
    writeln!(
        out,
        "Median (minimum–maximum). Start is cold to ready. Build and edit use warm processes except for **mw run**, which includes launch and exit on every call. Its start cell is OS spawn time only. Edit pools all revisions.\n\nEvery peak includes idle memory. Modeled **mw serve** peaks are tree estimates. Each modeling request in mw (a fresh helper for serve) saves a revision, measures changed selected parts and answers unchanged ones from stored measurements without loading them, while Blender retains unchanged evaluated meshes in memory.\n"
    )?;
    if legacy {
        writeln!(
            out,
            "Unversioned results count as incomplete for modeled mw peaks. Comparisons cover the server and Blender only.\n"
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
        if !legacy {
            for (i, sample) in series.samples.iter().enumerate() {
                let error = |reason: &str| format!("{reason} for {name:?}, repetition {}", i + 1);
                let serve = &sample.serve;
                if serve.requests.len()
                    != usize::from(serve.build_ms.is_some()) + serve.edits_ms.len()
                {
                    return Err(error("wrong mw serve request count").into());
                }
                if serve.peak_incomplete != Some(serve.server_peak_incomplete(&r.platform)) {
                    return Err(error("inconsistent mw serve peak mark").into());
                }
                if serve.startup_ms.is_none() || serve.resident_bytes.is_none() {
                    return Err(error("missing mw serve start time or waiting memory").into());
                }
                if serve.parts != name.parts() {
                    return Err(error("unexpected evaluated parts").into());
                }
                if let Some(run) = &sample.run {
                    if run.peak_incomplete != Some(r.platform == "linux") {
                        return Err(error("inconsistent mw run peak mark").into());
                    }
                    if sample.artifacts_match.is_none() {
                        return Err(error("missing artifact byte comparison").into());
                    }
                    if run.parts != name.parts() {
                        return Err(error("unexpected evaluated parts").into());
                    }
                    if run.spawn_ms.len() != 1 + run.edits_ms.len() {
                        return Err(error("wrong mw run spawn count").into());
                    }
                }
                for path in sample.data.iter().chain(&sample.copy) {
                    let trial = &path.trial;
                    if trial.startup_ms.is_none() || idle && trial.resident_bytes.is_none() {
                        return Err(error("missing Blender start time or waiting memory").into());
                    }
                    if !each_part_once(path, name.parts()) {
                        return Err(error("missing or duplicated geometry check").into());
                    }
                }
            }
        }
        let incomplete =
            |i: usize| !idle && (legacy || cols[i].iter().any(|t| t.peak_incomplete == Some(true)));
        let mut row = |label: &str, get: fn(&Trial) -> Vec<f64>| -> Result<[Option<Summary>; 4]> {
            let cells = cols
                .each_ref()
                .map(|col| summarize(col.iter().flat_map(|t| get(t)).collect()));
            let mut formatted = cells.each_ref().map(format_cell);
            if label == "Peak MiB" {
                for (i, cell) in formatted[..2].iter_mut().enumerate() {
                    if incomplete(i) {
                        cell.push_str(" (incomplete)");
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
            incomplete: incomplete(0),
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
        let mismatch = !legacy
            && series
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
        if incomplete(0) {
            write!(
                notes,
                "Server tree estimate {:.1}% of Blender peak based on incomplete readings. Half-RAM verdict withheld.",
                ratio * 100.
            )?;
        } else {
            write!(
                notes,
                "Server tree estimate {:.1}% of Blender peak, half-RAM target **{}**.",
                ratio * 100.,
                verdict(ratio <= 0.5)
            )?;
        }
        // The plan does not say which revisions are routine, so judge every workload.
        let edit = edits[0].as_ref().ok_or("missing revision times")?;
        writeln!(
            notes,
            " Median revision under 100 ms **{}**.",
            verdict(edit.median < 100.)
        )?;
    }
    above_idle(&mut out, &peaks)?;
    writeln!(out, "\n{notes}\n{}", r.memory_method)?;
    out.push_str(&coverage);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Sample, geometry::Check};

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
        let mw = || Trial {
            peak_incomplete: Some(false),
            parts: workload.parts().iter().map(|&s| s.into()).collect(),
            ..trial()
        };
        let blender = || Blender {
            trial: Trial {
                startup_ms: Some(1.),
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
            format: Some(FORMAT),
            date_utc: String::new(),
            processor: String::new(),
            ram_class_gib: 0,
            platform: "windows".into(),
            benchmark_checkout: String::new(),
            benchmark_version: String::new(),
            benchmark_profile: String::new(),
            engine_version_profile_revision: Some(EngineIdentity::Unknown),
            blender_version: Some("test".into()),
            memory_method: String::new(),
            tolerance: crate::geometry::TOLERANCE,
            repeats: 1,
            scale: 1.,
            series: vec![Series {
                workload,
                samples: vec![Sample {
                    serve: Trial {
                        startup_ms: Some(1.),
                        resident_bytes: Some(1 << 20),
                        requests: (0..=workload.edits(1.))
                            .map(|_| crate::memory::Tree {
                                sampled_peak: 60,
                                live_samples: 1,
                                helper_peak: 95,
                                server_min: 20,
                                exit_peak: Some(100),
                            })
                            .collect(),
                        ..mw()
                    },
                    run: Some(Trial {
                        spawn_ms: vec![1.; 1 + workload.edits(1.)],
                        ..mw()
                    }),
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
        let refused = |r: &Results| {
            let message = render(r).unwrap_err().to_string();
            assert!(message.contains("geometry check for Four, repetition 2"));
        };
        r.series[0].samples[1].copy.as_mut().unwrap().checks[0].part = "p0".into();
        refused(&r);
        let s = &mut r.series[0].samples[1];
        let copy = &mut s.copy.as_mut().unwrap().checks;
        copy[0].part = "p3".into();
        s.data.as_mut().unwrap().checks.append(copy);
        refused(&r);
        // An unversioned file keeps its measurements and loses the comparison.
        r.format = None;
        withheld(&r);
    }

    #[test]
    fn every_workload_with_edits_gets_the_revision_verdict() {
        let mut r = measured(Workload::Four);
        let met = "Median revision under 100 ms **met**";
        assert!(render(&r).unwrap().contains(met));
        r.series[0].samples[0].serve.edits_ms = vec![150.];
        let table = render(&r).unwrap();
        assert!(table.contains("Median revision under 100 ms **missed**") && !table.contains(met));
    }

    #[test]
    fn current_results_require_identity_times_and_waiting_memory() {
        let rejected = |change: fn(&mut Sample), reason: &str| {
            let mut r = measured(Workload::One);
            change(&mut r.series[0].samples[0]);
            assert!(render(&r).unwrap_err().to_string().contains(reason));
        };
        rejected(|s| s.serve.startup_ms = None, "mw serve start");
        rejected(|s| s.serve.resident_bytes = None, "mw serve start");
        rejected(|s| s.run.as_mut().unwrap().spawn_ms.clear(), "spawn count");
        rejected(
            |s| s.copy.as_mut().unwrap().trial.startup_ms = None,
            "Blender start",
        );
        let mut r = measured(Workload::One);
        r.engine_version_profile_revision = None;
        let message = render(&r).unwrap_err().to_string();
        assert!(message.contains("engine identity"));
    }

    #[test]
    fn timing_counts_apply_per_trial_at_the_requested_scale() {
        let mut r = measured(Workload::Small);
        r.series[0].samples[0].serve.edits_ms.clear();
        assert!(render(&r).is_err());
        r.scale = 0.4;
        let s = &mut r.series[0].samples[0];
        s.serve.edits_ms = vec![1.; 8];
        s.serve.requests.truncate(9);
        let run = s.run.as_mut().unwrap();
        run.edits_ms.truncate(8);
        run.spawn_ms.truncate(9);
        s.data.as_mut().unwrap().trial.edits_ms.truncate(8);
        s.copy.as_mut().unwrap().trial.edits_ms.truncate(8);
        assert!(render(&r).unwrap().contains("Scaled trial only"));
        r.series[0].samples[0].data.as_mut().unwrap().trial.build_ms = None;
        assert!(render(&r).is_err());
    }

    #[test]
    fn current_results_require_matching_request_records_and_marks() {
        let mut r = measured(Workload::One);
        let rejected = |r: &Results, reason: &str| {
            let message = render(r).unwrap_err().to_string();
            assert!(message.contains(reason) && message.contains("One, repetition 1"));
        };
        r.series[0].samples[0].serve.requests[0].exit_peak = None;
        rejected(&r, "peak mark");
        let request = &mut r.series[0].samples[0].serve.requests[0];
        request.exit_peak = Some(100);
        request.live_samples = 0;
        request.sampled_peak = 0;
        rejected(&r, "peak mark");
        r.series[0].samples[0].serve.peak_incomplete = Some(true);
        assert!(render(&r).unwrap().contains("Half-RAM verdict withheld"));
        r.series[0].samples[0].serve.requests.pop();
        rejected(&r, "request count");
        r.series[0].samples[0].serve.requests.clear();
        rejected(&r, "request count");
    }

    #[test]
    fn current_results_require_byte_checks_and_both_part_lists() {
        let mut r = measured(Workload::One);
        r.format = Some(FORMAT + 1);
        assert!(render(&r).unwrap_err().to_string().contains("unsupported"));
        r.format = Some(FORMAT);
        r.series[0].samples[0].artifacts_match = None;
        assert!(
            render(&r)
                .unwrap_err()
                .to_string()
                .contains("byte comparison")
        );
        r.series[0].samples[0].artifacts_match = Some(true);
        r.series[0].samples[0].serve.parts.clear();
        assert!(render(&r).unwrap_err().to_string().contains("parts"));
        let sample = &mut r.series[0].samples[0];
        sample.serve.parts.push("p0".into());
        sample.run.as_mut().unwrap().parts[0] = "p3".into();
        assert!(render(&r).unwrap_err().to_string().contains("parts"));
    }

    #[test]
    fn linux_modeling_peaks_are_incomplete_even_with_live_samples() {
        let mut r = measured(Workload::One);
        r.platform = "linux".into();
        let sample = &mut r.series[0].samples[0];
        for request in &mut sample.serve.requests {
            request.exit_peak = None;
        }
        sample.serve.peak_incomplete = Some(true);
        sample.run.as_mut().unwrap().peak_incomplete = Some(true);
        let table = render(&r).unwrap();
        assert_eq!(table.matches("(incomplete)").count(), 2);
        assert!(table.contains("Half-RAM verdict withheld"));
    }

    #[test]
    fn unseen_helpers_are_distinct_from_exit_only_readings() {
        let mut r = measured(Workload::One);
        let trial = &mut r.series[0].samples[0].serve;
        trial.peak_incomplete = Some(true);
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
        assert!(table.contains("based on incomplete readings"));
        assert!(table.contains("Half-RAM verdict withheld"));
        assert!(table.contains("Server tree estimate"));
        assert!(!table.contains("lower bound"));
    }

    #[test]
    fn old_peaks_cannot_establish_the_memory_target() {
        let mut json = serde_json::to_value(measured(Workload::Small)).unwrap();
        json.as_object_mut().unwrap().remove("format");
        json.as_object_mut()
            .unwrap()
            .remove("engine_version_profile_revision");
        // Even unversioned files with exit counters cannot establish the target.
        let table = render(&serde_json::from_value(json.clone()).unwrap()).unwrap();
        assert_eq!(table.matches("(incomplete)").count(), 2);
        assert!(table.contains("Half-RAM verdict withheld"));
        let sample = &mut json["series"][0]["samples"][0];
        for mode in ["serve", "run"] {
            let trial = sample[mode].as_object_mut().unwrap();
            trial.remove("peak_incomplete");
            trial.remove("parts");
        }
        sample.as_object_mut().unwrap().remove("artifacts_match");
        let table = render(&serde_json::from_value(json).unwrap()).unwrap();
        assert_eq!(table.matches("(incomplete)").count(), 2);
        assert!(table.contains("based on incomplete readings"));
        assert!(table.contains("server and Blender only"));
        assert!(!table.contains("half-RAM target **met**"));
        assert!(table.contains("Median revision under 100 ms **met**"));
    }

    #[test]
    fn estimates_use_the_lower_blender_median_and_idle_peaks() {
        let mut r = measured(Workload::One);
        r.repeats = 2;
        let mut other = measured(Workload::One);
        r.series[0].samples.append(&mut other.series[0].samples);
        // The lower path median is 40, the median of the two winners is 25.
        for (sample, (server, data, copy)) in r.series[0]
            .samples
            .iter_mut()
            .zip([(8_u64, 30_u64, 60_u64), (12, 70, 20)])
        {
            sample.serve.peak_bytes = server << 20;
            sample.data.as_mut().unwrap().trial.peak_bytes = data << 20;
            sample.copy.as_mut().unwrap().trial.peak_bytes = copy << 20;
        }
        let idle = |peak: u64| Trial {
            startup_ms: Some(1.),
            peak_bytes: peak << 20,
            resident_bytes: Some(1 << 20),
            peak_incomplete: Some(false),
            ..Default::default()
        };
        r.series.push(Series {
            workload: Workload::Idle,
            samples: (0..2)
                .map(|_| Sample {
                    serve: idle(4),
                    run: None,
                    artifacts_match: None,
                    data: Some(Blender {
                        trial: idle(15),
                        checks: vec![],
                    }),
                    copy: None,
                })
                .collect(),
        });
        let table = render(&r).unwrap();
        assert!(table.contains("| One | 6.00 | 25.00 |"));
        assert!(table.contains("25.0% of Blender peak"));
        let serve = &mut r.series[0].samples[1].serve;
        serve.requests[0].exit_peak = None;
        serve.peak_incomplete = Some(true);
        let table = render(&r).unwrap();
        assert!(table.contains("| One | 6.00 (incomplete) | 25.00 |"));
        assert!(table.contains("25.0% of Blender peak based on incomplete readings"));
        assert!(!table.contains("half-RAM target **met**"));
    }
}
