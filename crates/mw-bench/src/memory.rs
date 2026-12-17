//! The server has at most one direct child and waits for it before replying.
use crate::Result;
use serde::{Deserialize, Serialize};
use std::{sync::mpsc, thread, time::Duration};

pub struct Memory {
    pub current: u64,
    pub peak: u64,
}

#[cfg(windows)]
mod os {
    use super::*;
    use winsafe::{HPROCESS, HPROCESSLIST, co, guard::CloseHandleGuard};

    pub const METHOD: &str = "Windows WorkingSetSize and PeakWorkingSetSize, Toolhelp child lookup. Read mw run and observed helper peaks after exit";

    pub struct Process(CloseHandleGuard<HPROCESS>);

    impl Process {
        pub fn open(pid: u32) -> Result<Self> {
            Ok(Self(HPROCESS::OpenProcess(
                co::PROCESS::QUERY_INFORMATION | co::PROCESS::VM_READ | co::PROCESS::SYNCHRONIZE,
                false,
                pid,
            )?))
        }

        pub fn read(&self) -> Result<Memory> {
            let m = self.0.GetProcessMemoryInfo()?;
            Ok(Memory {
                current: m.WorkingSetSize as u64,
                peak: m.PeakWorkingSetSize as u64,
            })
        }

        pub fn live(&self) -> Result<Option<Memory>> {
            let m = self.read()?;
            Ok((self.0.WaitForSingleObject(Some(0))? == co::WAIT::TIMEOUT).then_some(m))
        }

        pub fn exit_peak(&self) -> Result<Option<u64>> {
            if self.0.WaitForSingleObject(Some(0))? == co::WAIT::TIMEOUT {
                return Err("cannot read a final peak before process exit".into());
            }
            Ok(Some(self.read()?.peak))
        }
    }

    pub fn child(pid: u32) -> Result<Option<u32>> {
        let mut list = HPROCESSLIST::CreateToolhelp32Snapshot(co::TH32CS::SNAPPROCESS, None)?;
        for entry in list.iter_processes() {
            let e = entry?;
            if e.th32ParentProcessID == pid {
                return Ok(Some(e.th32ProcessID));
            }
        }
        Ok(None)
    }

    pub fn host() -> Result<(String, String, u64)> {
        let d = winsafe::GetSystemTime();
        let date = format!("{:04}-{:02}-{:02}", d.wYear, d.wMonth, d.wDay);
        let output = std::process::Command::new("reg.exe")
            .args([
                "query",
                r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0",
                "/v",
                "ProcessorNameString",
            ])
            .output()?;
        let cpu = String::from_utf8_lossy(&output.stdout)
            .split_once("REG_SZ")
            .ok_or("missing processor name")?
            .1
            .trim()
            .to_owned();
        Ok((date, cpu, winsafe::GlobalMemoryStatusEx()?.ullTotalPhys))
    }
}

#[cfg(target_os = "linux")]
mod os {
    use super::*;
    use std::fs;

    pub const METHOD: &str =
        "Linux VmRSS and VmHWM, procfs children. No post-exit counters for mw run or helpers";

    fn bytes(text: &str, name: &str) -> Result<u64> {
        let kb = text
            .lines()
            .find_map(|s| s.strip_prefix(name))
            .and_then(|s| s.split_whitespace().next())
            .ok_or_else(|| format!("missing {name} in procfs"))?;
        Ok(kb.parse::<u64>()? * 1024)
    }

    pub struct Process(u32);

    impl Process {
        pub fn open(pid: u32) -> Result<Self> {
            Ok(Self(pid))
        }

        pub fn read(&self) -> Result<Memory> {
            let s = fs::read_to_string(format!("/proc/{}/status", self.0))?;
            Ok(Memory {
                current: bytes(&s, "VmRSS:")?,
                peak: bytes(&s, "VmHWM:")?,
            })
        }

        pub fn live(&self) -> Result<Option<Memory>> {
            // A helper can exit and lose its procfs counters between polls.
            Ok(self.read().ok())
        }

        pub fn exit_peak(&self) -> Result<Option<u64>> {
            Ok(None)
        }
    }

    pub fn child(pid: u32) -> Result<Option<u32>> {
        let children = fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))?;
        Ok(children
            .split_whitespace()
            .next()
            .map(str::parse)
            .transpose()?)
    }

    pub fn host() -> Result<(String, String, u64)> {
        let d = std::process::Command::new("date")
            .args(["-u", "+%F"])
            .output()?;
        let cpuinfo = fs::read_to_string("/proc/cpuinfo")?;
        let cpu = cpuinfo
            .lines()
            .filter_map(|s| s.split_once(':'))
            .find(|(key, _)| key.trim() == "model name")
            .map_or(std::env::consts::ARCH, |(_, s)| s.trim());
        Ok((
            String::from_utf8(d.stdout)?.trim().to_owned(),
            cpu.to_owned(),
            bytes(&fs::read_to_string("/proc/meminfo")?, "MemTotal:")?,
        ))
    }
}
pub use os::{METHOD, Process, host};

pub fn read(pid: u32) -> Result<Memory> {
    Process::open(pid)?.read()
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Tree {
    pub sampled_peak: u64,
    pub live_samples: usize,
    pub helper_peak: u64,
    pub exit_peak: Option<u64>,
    pub server_min: u64,
}

impl Tree {
    // The helper may finish between polls. Bound its contribution with the
    // smallest server sample for this request, never the server's lifetime peak.
    pub fn estimate(&self) -> u64 {
        self.sampled_peak
            .max(self.server_min + self.exit_peak.unwrap_or(self.helper_peak))
    }
}

#[test]
#[cfg(windows)]
fn retained_handle_reads_peak_after_wait() -> Result<()> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--list")
        .stdout(Stdio::null())
        .spawn()?;
    let process = Process::open(child.id())?;
    assert!(child.wait()?.success());
    drop(child);
    assert!(process.exit_peak()?.is_some_and(|peak| peak > 0));
    Ok(())
}

#[test]
fn exit_counter_keeps_the_same_concurrent_server_sample() {
    let mut tree = Tree {
        sampled_peak: 90,
        live_samples: 2,
        helper_peak: 65,
        exit_peak: Some(100),
        server_min: 20,
    };
    assert_eq!(tree.estimate(), 120);
    tree.exit_peak = None;
    assert_eq!(tree.estimate(), 90);
    tree.live_samples = 0;
    tree.sampled_peak = 0;
    assert_eq!(tree.estimate(), 85);
}

pub fn during<T>(pid: u32, send: impl FnOnce() -> Result<T>) -> Result<(T, Tree)> {
    let mut tree = Tree {
        sampled_peak: 0,
        live_samples: 0,
        helper_peak: 0,
        exit_peak: None,
        server_min: read(pid)?.current,
    };
    let (stop, rx) = mpsc::channel();
    thread::scope(|scope| {
        let samples = scope.spawn(move || -> std::result::Result<Tree, String> {
            let server = Process::open(pid).map_err(|e| e.to_string())?;
            let mut child = None;
            loop {
                if child.is_none() {
                    // A short-lived helper may be gone by the time we open it.
                    child = os::child(pid)
                        .map_err(|e| e.to_string())?
                        .and_then(|id| Process::open(id).ok());
                }
                if let Some(helper) = &child {
                    let current = server.read().map_err(|e| e.to_string())?.current;
                    if let Some(mem) = helper.live().map_err(|e| e.to_string())? {
                        // Prefer the server footprint while the helper is alive.
                        // For a missed child, retain the pre-request reading.
                        tree.server_min = if tree.live_samples == 0 {
                            current
                        } else {
                            tree.server_min.min(current)
                        };
                        tree.live_samples += 1;
                        tree.sampled_peak = tree.sampled_peak.max(mem.current + current);
                        tree.helper_peak = tree.helper_peak.max(mem.peak);
                    }
                }
                if !matches!(
                    rx.recv_timeout(Duration::from_millis(1)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    // The server waits for its helper before sending the reply.
                    if let Some(helper) = child {
                        tree.exit_peak = helper.exit_peak().map_err(|e| e.to_string())?;
                    }
                    return Ok(tree);
                }
            }
        });
        let result = send();
        let _ = stop.send(());
        let tree = samples.join().map_err(|_| "memory sampler panicked")?;
        Ok((result?, tree?))
    })
}
