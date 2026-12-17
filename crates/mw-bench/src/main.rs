//! Compare real modeling processes, including their steady-state revision paths.
mod geometry;
mod memory;
mod runner;
mod table;
mod workload;

use mw_core::Store;
use runner::Trial;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use workload::{ALL, Job, Workload};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "mw-bench run [--mw PATH] [--blender PATH] [--repeats N] [--scale FRACTION] [--only idle|one|four|selective|small]... --out FOLDER\nmw-bench report RESULT.json";

struct Options {
    mw: PathBuf,
    blender: Option<PathBuf>,
    scale: f64,
    repeats: usize,
    only: Vec<Workload>,
    out: PathBuf,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Options> {
    let mut mw = env::current_exe()?.with_file_name(format!("mw{}", env::consts::EXE_SUFFIX));
    let mut blender = env::var_os("BLENDER")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let mut scale = 1.;
    let mut repeats = 5;
    let mut only = vec![];
    let mut out = None;
    while let Some(key) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match key.as_str() {
            "--mw" => mw = value.into(),
            "--blender" => blender = Some(value.into()),
            "--repeats" => repeats = value.parse()?,
            "--scale" => scale = value.parse()?,
            "--only" => {
                let workload = serde_json::from_value(serde_json::Value::String(value))?;
                if !only.contains(&workload) {
                    only.push(workload);
                }
            }
            "--out" => out = Some(PathBuf::from(value)),
            _ => return Err(format!("unknown option {key}\n{USAGE}").into()),
        }
    }
    if !(scale > 0. && scale <= 1.) {
        return Err("--scale must be greater than zero and at most 1".into());
    }
    if repeats == 0 {
        return Err("--repeats must be positive".into());
    }
    if only.is_empty() {
        only.extend(ALL);
    }
    if let Some(path) = &mut blender
        && path.components().count() > 1
    {
        *path = env::current_dir()?.join(&*path);
    }
    Ok(Options {
        mw,
        blender,
        scale,
        repeats,
        only,
        out: out.ok_or("--out is required")?,
    })
}

#[derive(Serialize, Deserialize)]
struct Blender {
    trial: Trial,
    checks: Vec<geometry::Check>,
}

#[derive(Serialize, Deserialize)]
struct Sample {
    serve: Trial,
    run: Option<Trial>,
    data: Option<Blender>,
    copy: Option<Blender>,
}

#[derive(Serialize, Deserialize)]
struct Series {
    workload: Workload,
    samples: Vec<Sample>,
}

#[derive(Serialize, Deserialize)]
struct Results {
    date_utc: String,
    processor: String,
    ram_class_gib: u64,
    platform: String,
    commit: String,
    workspace_version: String,
    profile: String,
    blender_version: Option<String>,
    memory_method: String,
    tolerance: f64,
    repeats: usize,
    scale: f64,
    series: Vec<Series>,
}

impl Results {
    fn new(options: &Options) -> Result<Self> {
        let (date_utc, processor, bytes) = memory::host()?;
        let commit = Command::new("git")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .args(["rev-parse", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map_or_else(
                || "unknown".into(),
                |o| String::from_utf8_lossy(&o.stdout).trim().to_string(),
            );
        Ok(Self {
            date_utc,
            processor,
            ram_class_gib: bytes.div_ceil(4 << 30) * 4,
            platform: env::consts::OS.into(),
            commit,
            workspace_version: env!("CARGO_PKG_VERSION").into(),
            profile: if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
            .into(),
            blender_version: None,
            memory_method: format!(
                "{}. Single-process peak through evaluation. Tree estimates use simultaneous working sets (1 ms requested interval) and helper peak plus the smallest concurrent server sample, or pre-request server if the helper escaped sampling.",
                memory::METHOD
            ),
            tolerance: geometry::TOLERANCE,
            repeats: options.repeats,
            scale: options.scale,
            series: vec![],
        })
    }
}

// Remove only the fresh directory this trial successfully created.
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.0) {
            eprintln!("cleaning {}: {e}", self.0.display());
        }
    }
}

fn sample(options: &Options, job: &Job, version: &mut Option<String>) -> Result<Sample> {
    let root = options.out.join(format!(".trial-{}", std::process::id()));
    fs::create_dir(&root)?;
    let _scratch = Scratch(root.clone());
    let (serve, outputs) = runner::matterwright(&options.mw, &root.join("serve"), job, true)?;
    let run = if job.name == Workload::Idle {
        None
    } else {
        let (trial, oneshot) = runner::matterwright(&options.mw, &root.join("run"), job, false)?;
        if outputs != oneshot {
            return Err("mw serve and mw run produced different node IDs".into());
        }
        Some(trial)
    };
    let expected = match job.name {
        Workload::Idle => 0,
        Workload::Small => 3,
        Workload::Four => 4,
        _ => 1,
    };
    if outputs.len() != expected {
        return Err("wrong evaluated part count".into());
    }
    let mut sample = Sample {
        serve,
        run,
        data: None,
        copy: None,
    };
    if let Some(exe) = &options.blender {
        let store = Store::open(root.join("serve/store"))?;
        let mut measure = |copy: bool| -> Result<Blender> {
            let dir = root.join(if copy { "copy" } else { "data" });
            let (trial, v, dump) = runner::blender(exe, &dir, job, copy)?;
            if version.as_ref().is_some_and(|old| *old != v) {
                return Err("Blender version changed".into());
            }
            *version = Some(v);
            let checks = geometry::check(job, &store, &outputs, &dir, &dump)?;
            Ok(Blender { trial, checks })
        };
        sample.data = Some(measure(false)?);
        if job.name != Workload::Idle {
            sample.copy = Some(measure(true)?);
        }
    }
    Ok(sample)
}

fn run(options: Options) -> Result<()> {
    fs::create_dir_all(&options.out)?;
    let path = options.out.join("result.json");
    let markdown = options.out.join("table.md");
    if path.try_exists()? || markdown.try_exists()? {
        return Err("choose a fresh --out folder to preserve existing results".into());
    }
    let mut results = Results::new(&options)?;
    for &workload in &options.only {
        let job = Job::new(workload, options.scale);
        let mut samples = vec![];
        for i in 1..=options.repeats {
            eprintln!("{workload:?} {i}/{}", options.repeats);
            samples.push(sample(&options, &job, &mut results.blender_version)?);
        }
        results.series.push(Series { workload, samples });
    }
    serde_json::to_writer_pretty(fs::File::create_new(&path)?, &results)?;
    let text = render(&path)?;
    std::io::Write::write_all(&mut fs::File::create_new(markdown)?, text.as_bytes())?;
    print!("{text}");
    Ok(())
}

fn render(path: &Path) -> Result<String> {
    let results: Results = serde_json::from_slice(&fs::read(path)?)?;
    table::render(&results)
}

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("run") => run(parse(args)?),
        Some("report") => {
            let path = args.next().ok_or(USAGE)?;
            if args.next().is_some() {
                return Err(USAGE.into());
            }
            print!("{}", render(Path::new(&path))?);
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

#[test]
fn invalid_scale_explains_the_range() {
    let e = parse(
        ["--scale", "NaN", "--out", "x"]
            .into_iter()
            .map(String::from),
    )
    .err()
    .unwrap();
    assert!(e.to_string().contains("greater than zero"));
}
