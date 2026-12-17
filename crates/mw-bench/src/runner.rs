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
    io::{BufRead, BufReader, Write},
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
    #[serde(default = "legacy_lower_bound")]
    pub peak_lower_bound: bool,
    pub resident_bytes: Option<u64>,
    pub requests: Vec<memory::Tree>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
}

// Older files never had exit counters for the one-shots or helpers.
fn legacy_lower_bound() -> bool {
    true
}

impl Trial {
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
        reply_line(&mut self.stdout, "mw", "", start)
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
            trial.peak_lower_bound |= tree.exit_peak.is_none() || tree.live_samples == 0;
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
                .arg("--stats")
                .stdout(Stdio::piped());
            if let Some(id) = &parent {
                cmd.arg("--parent").arg(id);
            }
            if selective {
                cmd.args(["--part", "p0"]);
            }
            let start = Instant::now();
            let child = cmd.spawn()?;
            trial.spawn_ms.push(elapsed(start));
            let process = memory::Process::open(child.id())?;
            let output = child.wait_with_output()?;
            trial.record(elapsed(start));
            if !output.status.success() {
                return Err(format!("mw run failed: {}", output.status).into());
            }
            let reply: Reply = serde_json::from_slice(&output.stdout)?;
            let peak = process.exit_peak()?;
            trial.peak_lower_bound |= peak.is_none();
            trial.peak_bytes = trial
                .peak_bytes
                .max(peak.unwrap_or(reply.stats.peak_memory_bytes));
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
    start: Instant,
) -> Result<(String, f64)> {
    let mut last = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let ms = elapsed(start);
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

fn blender_reply(reader: &mut impl BufRead, start: Instant) -> Result<(Value, f64)> {
    let (line, ms) = reply_line(reader, "Blender", "MW_BENCH ", start)?;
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
    let (version, ms) = blender_reply(&mut worker.stdout, start)?;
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
            let (reply, ms) = blender_reply(&mut worker.stdout, start)?;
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
        let (dump, _) = blender_reply(&mut worker.stdout, Instant::now())?;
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
fn read_blender_messages_amid_startup_noise() {
    let mut input = &b"Blender 5.2.0 LTS\r\nMW_BENCH \"5.2.0 LTS\"\r\nMW_BENCH {\"frame\": [16, 12], \"plug\": [8, 6], \"grip\": [8, 6]}\r\nBlender quit\r\n"[..];
    assert_eq!(
        blender_reply(&mut input, Instant::now()).unwrap().0,
        "5.2.0 LTS"
    );
    assert_eq!(
        blender_reply(&mut input, Instant::now()).unwrap().0["frame"],
        json!([16, 12])
    );
    assert!(
        blender_reply(&mut input, Instant::now())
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
        let (line, _) = reply_line(&mut reader, "test", prefix, Instant::now()).unwrap();
        assert_eq!(line, "invalid JSON\n");
        assert!(reply_line(&mut reader, "test", prefix, Instant::now()).is_err());
    }
}
