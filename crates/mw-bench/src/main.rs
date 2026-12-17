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
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};
use workload::{ALL, Job, Workload};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const FORMAT: u32 = 1;

const USAGE: &str = "mw-bench run [--mw PATH] [--blender PATH] [--repeats N] [--scale FRACTION] [--only idle|one|four|selective|small]... --out FOLDER\nmw-bench report RESULT.json";

struct Options {
    mw: PathBuf,
    engine_identity: EngineIdentity,
    blender: Option<PathBuf>,
    scale: f64,
    repeats: usize,
    only: Vec<Workload>,
    out: PathBuf,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Options> {
    let mut mw = env::current_exe()?.with_file_name(format!("mw{}", env::consts::EXE_SUFFIX));
    let mut engine_identity = EngineIdentity::AssumedMatchingBenchmark;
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
            "--mw" => {
                mw = value.into();
                engine_identity = EngineIdentity::Unknown;
            }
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
        engine_identity,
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

#[derive(Default, Serialize, Deserialize)]
struct Sample {
    serve: Trial,
    run: Option<Trial>,
    artifacts_match: Option<bool>,
    data: Option<Blender>,
    copy: Option<Blender>,
}

impl Sample {
    fn add_run(
        &mut self,
        root: &Path,
        outputs: &runner::Outputs,
        trial: Trial,
        oneshot: &runner::Outputs,
    ) -> Result<()> {
        if outputs != oneshot {
            return Err("mw serve and mw run produced different node IDs".into());
        }
        self.artifacts_match = Some(artifacts_match(root, outputs)?);
        self.run = Some(trial);
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct Series {
    workload: Workload,
    samples: Vec<Sample>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EngineIdentity {
    AssumedMatchingBenchmark,
    #[default]
    Unknown,
}

#[derive(Serialize, Deserialize)]
struct Results {
    format: Option<u32>,
    date_utc: String,
    processor: String,
    ram_class_gib: u64,
    platform: String,
    #[serde(alias = "commit")]
    benchmark_checkout: String,
    #[serde(alias = "workspace_version")]
    benchmark_version: String,
    #[serde(alias = "profile")]
    benchmark_profile: String,
    #[serde(default)]
    engine_version_profile_revision: EngineIdentity,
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
            format: Some(FORMAT),
            date_utc,
            processor,
            ram_class_gib: bytes.div_ceil(4 << 30) * 4,
            platform: env::consts::OS.into(),
            benchmark_checkout: commit,
            benchmark_version: env!("CARGO_PKG_VERSION").into(),
            benchmark_profile: if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
            .into(),
            engine_version_profile_revision: options.engine_identity,
            blender_version: None,
            memory_method: format!(
                "{}. Read persistent hosts through the last workload reply. Tree estimates use simultaneous working sets (1 ms requested interval) and helper peak plus the smallest concurrent server sample. Without a concurrent sample, pair the exit counter or the engine's earlier peak with pre-request server memory.",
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

// Node IDs describe the recipe. Compare the stored bytes in bounded chunks too.
fn artifacts_match(root: &Path, outputs: &runner::Outputs) -> Result<bool> {
    let mut left = [0; 16 * 1024];
    let mut right = [0; 16 * 1024];
    for id in outputs.values() {
        let path = Path::new("store/objects").join(id.to_string());
        let mut server = fs::File::open(root.join("serve").join(&path))?;
        let mut run = fs::File::open(root.join("run").join(&path))?;
        if server.metadata()?.len() != run.metadata()?.len() {
            return Ok(false);
        }
        loop {
            let n = server.read(&mut left)?;
            if n == 0 {
                break;
            }
            run.read_exact(&mut right[..n])?;
            if left[..n] != right[..n] {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn sample(options: &Options, job: &Job, version: &mut Option<String>) -> Result<Sample> {
    let root = options.out.join(format!(".trial-{}", std::process::id()));
    fs::create_dir(&root)?;
    let _scratch = Scratch(root.clone());
    let (serve, outputs) = runner::matterwright(&options.mw, &root.join("serve"), job, true)?;
    let mut sample = Sample {
        serve,
        ..Sample::default()
    };
    if job.name != Workload::Idle {
        let (trial, oneshot) = runner::matterwright(&options.mw, &root.join("run"), job, false)?;
        sample.add_run(&root, &outputs, trial, &oneshot)?;
    }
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
            let measured = sample(&options, &job, &mut results.blender_version)?;
            if measured.serve.parts != workload.parts() {
                return Err(format!("unexpected evaluated parts for {workload:?}").into());
            }
            samples.push(measured);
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
fn equal_ids_require_equal_artifact_bytes() -> Result<()> {
    let root = env::temp_dir().join(format!("mw-bench-bytes-{}", std::process::id()));
    fs::create_dir(&root)?;
    let _scratch = Scratch(root.clone());
    let first = mw_core::Id::try_from("0".repeat(64)).unwrap();
    let second = mw_core::Id::try_from("1".repeat(64)).unwrap();
    let outputs = runner::Outputs::from([("p0".into(), first), ("p1".into(), second)]);
    let mut bytes = vec![1; 32 * 1024 + 1];
    for mode in ["serve", "run"] {
        let dir = root.join(mode).join("store/objects");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join(first.to_string()), b"unchanged")?;
        fs::write(dir.join(second.to_string()), &bytes)?;
    }
    let mut sample = Sample::default();
    sample.add_run(&root, &outputs, Trial::default(), &outputs)?;
    assert_eq!(sample.artifacts_match, Some(true));
    *bytes.last_mut().unwrap() = 0;
    fs::write(
        root.join("run/store/objects").join(second.to_string()),
        bytes,
    )?;
    sample.add_run(&root, &outputs, Trial::default(), &outputs)?;
    assert_eq!(sample.artifacts_match, Some(false));
    Ok(())
}

#[test]
fn engine_override_has_unknown_identity() {
    let options = parse(
        ["--mw", "external", "--out", "x"]
            .into_iter()
            .map(String::from),
    )
    .unwrap();
    let results = Results::new(&options).unwrap();
    let json = serde_json::to_value(results).unwrap();
    assert_eq!(json["engine_version_profile_revision"], "unknown");
    assert!(json["benchmark_profile"].is_string());
    assert!(json["benchmark_version"].is_string());
    assert!(json["benchmark_checkout"].is_string());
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
