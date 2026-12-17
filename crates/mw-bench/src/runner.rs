use crate::{
    Result, memory,
    workload::{Job, Workload},
};
use mw_core::Id;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
    time::Instant,
};

#[derive(Default, Serialize, Deserialize)]
pub struct Trial {
    pub startup_ms: Option<f64>,
    pub spawn_ms: Vec<f64>,
    pub build_ms: Option<f64>,
    pub edits_ms: Vec<f64>,
    pub peak_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_incomplete: Option<bool>,
    pub resident_bytes: Option<u64>,
    #[serde(default)]
    pub requests: Vec<memory::Tree>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
}

impl Trial {
    pub fn server_peak_incomplete(&self, platform: &str) -> bool {
        self.requests
            .iter()
            .any(|r| platform == "linux" || r.live_samples == 0 || r.exit_peak.is_none())
    }

    fn record_one_shot_peak(&mut self, early: u64, exit: Option<u64>) {
        *self.peak_incomplete.get_or_insert(false) |= exit.is_none();
        self.peak_bytes = self.peak_bytes.max(exit.unwrap_or(early));
    }

    fn time_one_shot(&mut self, cmd: &mut Command) -> Result<(Child, Vec<u8>)> {
        cmd.stdout(Stdio::piped());
        let start = Instant::now();
        let mut child = cmd.spawn()?;
        let spawned = elapsed(start);
        let mut stdout = Vec::new();
        child.stdout.take().unwrap().read_to_end(&mut stdout)?;
        let status = child.wait()?;
        self.record(elapsed(start));
        self.spawn_ms.push(spawned);
        if !status.success() {
            return Err(format!("mw run failed: {status}").into());
        }
        Ok((child, stdout))
    }

    fn record(&mut self, ms: f64) {
        if self.build_ms.is_none() {
            self.build_ms = Some(ms);
        } else {
            self.edits_ms.push(ms);
        }
    }
}

struct Worker {
    process: Child,
    stdout: BufReader<ChildStdout>,
}

impl Worker {
    fn start(command: &mut Command) -> Result<Self> {
        let mut process = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("starting {:?}: {e}", command.get_program()))?;
        let stdout = BufReader::new(process.stdout.take().unwrap());
        Ok(Self { process, stdout })
    }

    fn write(&mut self, msg: &[u8]) -> Result<()> {
        let pipe = self.process.stdin.as_mut().unwrap();
        pipe.write_all(msg)?;
        pipe.write_all(b"\n")?;
        pipe.flush()?;
        Ok(())
    }

    fn mw(&mut self, msg: &[u8], start: Instant) -> Result<(String, f64)> {
        self.write(msg)?;
        reply_line(&mut self.stdout, "mw", "", || elapsed(start))
    }

    fn finish(mut self) -> Result<()> {
        drop(self.process.stdin.take());
        std::io::copy(&mut self.stdout, &mut std::io::sink())?;
        let status = self.process.wait()?;
        if !status.success() {
            return Err(format!("worker exited with {status}").into());
        }
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if self.process.stdin.is_some() {
            drop(self.process.stdin.take());
            let _ = self.process.wait();
        }
    }
}

fn elapsed(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

fn result(line: &str) -> Result<Value> {
    let mut reply: Value = serde_json::from_str(line)?;
    if reply["ok"] != true {
        return Err(format!("mw: {}", reply["error"]).into());
    }
    Ok(reply["result"].take())
}

#[derive(Deserialize)]
struct Part {
    id: Id,
}

#[derive(Deserialize)]
struct Stats {
    peak_memory_bytes: u64,
}

#[derive(Deserialize)]
struct Reply {
    revision: String,
    parts: BTreeMap<String, Part>,
    stats: Stats,
}

pub type Outputs = BTreeMap<String, Id>;

pub fn matterwright(mw: &Path, dir: &Path, job: &Job, serve: bool) -> Result<(Trial, Outputs)> {
    let mut trial = Trial::default();
    let project = dir.join("store");
    fs::create_dir(dir)?;
    let mut server = if serve {
        let mut cmd = Command::new(mw);
        cmd.arg("serve").arg("--project").arg(&project);
        let start = Instant::now();
        let mut server = Worker::start(&mut cmd)?;
        let (line, ms) = server.mw(br#"{"request":"reference"}"#, start)?;
        trial.startup_ms = Some(ms);
        result(&line)?;
        Some(server)
    } else {
        None
    };

    let mut parent = None;
    let mut outputs = Outputs::new();
    for script in &job.scripts {
        let selective = job.name == Workload::Selective;
        let reply: Reply = if let Some(worker) = &mut server {
            let mut msg = json!({"request":"run","script":script,"stats":true,"parent":parent});
            if selective {
                msg["parts"] = json!(["p0"]);
            }
            let bytes = serde_json::to_vec(&msg)?;
            let ((line, ms), mut tree) =
                memory::during(worker.process.id(), || worker.mw(&bytes, Instant::now()))?;
            trial.record(ms);
            let reply: Reply = serde_json::from_value(result(&line)?)?;
            tree.helper_peak = tree.helper_peak.max(reply.stats.peak_memory_bytes);
            trial.peak_bytes = trial.peak_bytes.max(tree.estimate());
            trial.requests.push(tree);
            reply
        } else {
            let input = dir.join("input.mw");
            fs::write(&input, script)?;
            let mut cmd = Command::new(mw);
            cmd.arg("run")
                .arg(input)
                .arg("--project")
                .arg(&project)
                .arg("--stats");
            if let Some(id) = &parent {
                cmd.arg("--parent").arg(id);
            }
            if selective {
                cmd.args(["--part", "p0"]);
            }
            let (child, stdout) = trial.time_one_shot(&mut cmd)?;
            // Child retains the Windows process handle and pins its ID after exit.
            let peak = memory::Process::open(child.id())?.exit_peak()?;
            let reply: Reply = serde_json::from_slice(&stdout)?;
            trial.record_one_shot_peak(reply.stats.peak_memory_bytes, peak);
            reply
        };
        parent = Some(reply.revision);
        let previous = outputs;
        outputs = reply
            .parts
            .into_iter()
            .map(|(name, part)| (name, part.id))
            .collect();
        if !previous.is_empty() {
            let edited = if job.name == Workload::Small {
                "grip"
            } else {
                "p0"
            };
            if previous.keys().ne(outputs.keys())
                || previous
                    .iter()
                    .any(|(k, v)| (outputs[k] != *v) != (k == edited))
            {
                return Err(format!("revision must change only {edited}").into());
            }
        }
    }
    if let Some(worker) = server {
        trial.peak_incomplete = Some(trial.server_peak_incomplete(std::env::consts::OS));
        let m = memory::read(worker.process.id())?;
        trial.peak_bytes = trial.peak_bytes.max(m.peak);
        trial.resident_bytes = Some(m.current);
        worker.finish()?;
    }
    trial.parts = outputs.keys().cloned().collect();
    Ok((trial, outputs))
}

fn reply_line(
    reader: &mut impl BufRead,
    source: &str,
    prefix: &str,
    mut elapsed_ms: impl FnMut() -> f64,
) -> Result<(String, f64)> {
    let mut last = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let ms = elapsed_ms();
        if !line.ends_with('\n') {
            return Err(format!(
                "{source} closed its output before a complete reply. Last line: {last}"
            )
            .into());
        }
        if line.starts_with(prefix) {
            line.drain(..prefix.len());
            return Ok((line, ms));
        }
        if !line.trim().is_empty() {
            last = line;
        }
    }
}

fn blender_reply(
    reader: &mut impl BufRead,
    mut elapsed_ms: impl FnMut() -> f64,
) -> Result<(Value, f64)> {
    let (line, ms) = reply_line(reader, "Blender", "MW_BENCH ", &mut elapsed_ms)?;
    Ok((serde_json::from_str(&line)?, ms))
}

pub fn blender(exe: &Path, dir: &Path, job: &Job, copy: bool) -> Result<(Trial, String, Value)> {
    fs::create_dir(dir)?;
    fs::write(dir.join("worker.py"), include_bytes!("../blender.py"))?;
    let mut cmd = Command::new(exe);
    cmd.current_dir(dir).args([
        "--background",
        "--factory-startup",
        "--python-exit-code",
        "1",
        "--python",
        "worker.py",
    ]);
    let start = Instant::now();
    let mut worker = Worker::start(&mut cmd)?;
    let (version, ms) = blender_reply(&mut worker.stdout, || elapsed(start))?;
    let mut trial = Trial {
        startup_ms: Some(ms),
        ..Trial::default()
    };
    let version = version
        .as_str()
        .ok_or("expected Blender version")?
        .to_owned();
    let mut geometry = Value::Null;
    if job.name != Workload::Idle {
        for step in 0..=job.steps {
            let msg = if step == 0 {
                json!({"build":job.build,"copy":copy})
            } else {
                json!({"edit":step})
            };
            let bytes = serde_json::to_vec(&msg)?;
            let start = Instant::now();
            worker.write(&bytes)?;
            let (reply, ms) = blender_reply(&mut worker.stdout, || elapsed(start))?;
            trial.record(ms);
            geometry = reply;
        }
    }
    let m = memory::read(worker.process.id())?;
    trial.peak_bytes = m.peak;
    if job.name == Workload::Idle {
        trial.resident_bytes = Some(m.current);
    } else {
        worker.write(br#"{"dump":true}"#)?;
        let (dump, _) = blender_reply(&mut worker.stdout, || 0.)?;
        if geometry
            .as_object()
            .is_none_or(|parts| parts.iter().any(|(name, v)| dump[name] != *v))
        {
            return Err("Blender mesh counts changed during verification".into());
        }
        geometry = dump;
    }
    worker.finish()?;
    Ok((trial, version, geometry))
}

#[test]
fn one_shot_finishes_timing_before_the_exit_query() -> Result<()> {
    let mut trial = Trial::default();
    let mut cmd = Command::new(std::env::current_exe()?);
    let (child, stdout) = trial.time_one_shot(cmd.arg("--list"))?;
    assert!(!stdout.is_empty());
    assert!(trial.build_ms.unwrap() >= trial.spawn_ms[0]);
    assert_eq!(trial.peak_incomplete, None);
    let peak = memory::Process::open(child.id())?.exit_peak()?;
    assert_eq!(peak.is_some_and(|p| p > 0), cfg!(windows));
    Ok(())
}

#[test]
fn one_shot_uses_the_largest_final_counter_and_marks_missing_readings() {
    let mut trial = Trial::default();
    trial.record_one_shot_peak(95, Some(120));
    trial.record_one_shot_peak(100, Some(110));
    assert_eq!(
        (trial.peak_bytes, trial.peak_incomplete),
        (120, Some(false))
    );
    trial.record_one_shot_peak(130, None);
    trial.record_one_shot_peak(90, Some(115));
    assert_eq!((trial.peak_bytes, trial.peak_incomplete), (130, Some(true)));
}

#[test]
fn read_blender_messages_amid_startup_noise() {
    let mut input = &b"Blender 5.2.0 LTS\r\nMW_BENCH \"5.2.0 LTS\"\r\nMW_BENCH {\"frame\": [16, 12], \"plug\": [8, 6], \"grip\": [8, 6]}\r\nBlender quit\r\n"[..];
    // Banner, complete reply, then a later clock reading after JSON decoding.
    let mut ticks = [1., 2., 30.].into_iter();
    let (version, ms) = blender_reply(&mut input, || ticks.next().unwrap()).unwrap();
    assert_eq!(version, "5.2.0 LTS");
    assert_eq!(ms, 2.);
    assert_eq!(
        blender_reply(&mut input, || 0.).unwrap().0["frame"],
        json!([16, 12])
    );
    assert!(
        blender_reply(&mut input, || 0.)
            .unwrap_err()
            .to_string()
            .contains("Blender quit")
    );
}

#[test]
fn stop_at_a_complete_line_before_decoding_either_reply() {
    for prefix in ["", "MW_BENCH "] {
        let input = format!("{prefix}invalid JSON\n{prefix}{{}}");
        let mut reader = input.as_bytes();
        let (line, ms) = reply_line(&mut reader, "test", prefix, || 2.).unwrap();
        assert_eq!(line, "invalid JSON\n");
        assert_eq!(ms, 2.);
        assert!(reply_line(&mut reader, "test", prefix, || 0.).is_err());
    }
}
