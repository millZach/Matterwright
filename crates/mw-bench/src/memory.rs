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
    use winsafe::{HPROCESS, HPROCESSLIST, co};

    pub const METHOD: &str = "Windows WorkingSetSize and PeakWorkingSetSize, Toolhelp child lookup";

    pub fn read(pid: u32) -> Result<Memory> {
        let p = HPROCESS::OpenProcess(
            co::PROCESS::QUERY_INFORMATION | co::PROCESS::VM_READ,
            false,
            pid,
        )?;
        let m = p.GetProcessMemoryInfo()?;
        Ok(Memory {
            current: m.WorkingSetSize as u64,
            peak: m.PeakWorkingSetSize as u64,
        })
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

    pub const METHOD: &str = "Linux VmRSS and VmHWM, procfs children";

    fn bytes(text: &str, name: &str) -> Result<u64> {
        let kb = text
            .lines()
            .find_map(|s| s.strip_prefix(name))
            .and_then(|s| s.split_whitespace().next())
            .ok_or_else(|| format!("missing {name} in procfs"))?;
        Ok(kb.parse::<u64>()? * 1024)
    }

    pub fn read(pid: u32) -> Result<Memory> {
        let s = fs::read_to_string(format!("/proc/{pid}/status"))?;
        Ok(Memory {
            current: bytes(&s, "VmRSS:")?,
            peak: bytes(&s, "VmHWM:")?,
        })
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
pub use os::{METHOD, host, read};

#[derive(Debug, Serialize, Deserialize)]
pub struct Tree {
    pub sampled_peak: u64,
    pub live_samples: usize,
    pub helper_peak: u64,
    pub server_min: u64,
}

impl Tree {
    // The helper may finish between polls. Bound its contribution with the
    // smallest server sample for this request, never the server's lifetime peak.
    pub fn estimate(&self) -> u64 {
        self.sampled_peak.max(self.server_min + self.helper_peak)
    }
}

pub fn during<T>(pid: u32, send: impl FnOnce() -> Result<T>) -> Result<(T, Tree)> {
    let mut tree = Tree {
        sampled_peak: 0,
        live_samples: 0,
        helper_peak: 0,
        server_min: read(pid)?.current,
    };
    let (stop, rx) = mpsc::channel();
    thread::scope(|scope| {
        let samples = scope.spawn(move || -> std::result::Result<Tree, String> {
            let mut child = None;
            loop {
                if child.is_none() {
                    child = os::child(pid).map_err(|e| e.to_string())?;
                }
                let server = read(pid).map_err(|e| e.to_string())?;
                if let Some(mem) = child.and_then(|id| read(id).ok()) {
                    // Prefer the server footprint while the helper is alive.
                    // For a missed child, retain the pre-request reading.
                    tree.server_min = if tree.live_samples == 0 {
                        server.current
                    } else {
                        tree.server_min.min(server.current)
                    };
                    tree.live_samples += 1;
                    tree.sampled_peak = tree.sampled_peak.max(mem.current + server.current);
                    tree.helper_peak = tree.helper_peak.max(mem.peak);
                }
                if !matches!(
                    rx.recv_timeout(Duration::from_millis(1)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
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
