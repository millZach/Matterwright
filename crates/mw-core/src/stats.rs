use crate::Id;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CacheSource {
    Memory,
    Disk,
    Measurements,
    Computed,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub struct OperationStats {
    pub operation: String,
    pub node: Id,
    pub source: CacheSource,
    pub elapsed_ns: u64,
}

#[derive(Default, Clone, Debug, Serialize)]
pub struct RunStats {
    pub peak_memory_bytes: Option<u64>,
    pub cache_hits: usize,
    pub computed: usize,
    pub operations: Vec<OperationStats>,
}

impl RunStats {
    pub(crate) fn record(&mut self, op: OperationStats) {
        match op.source {
            CacheSource::Computed => self.computed += 1,
            CacheSource::Memory | CacheSource::Disk | CacheSource::Measurements => {
                self.cache_hits += 1
            }
            CacheSource::Failed => {}
        }
        self.operations.push(op);
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn peak_memory() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|s| s.strip_prefix("VmHWM:"))?;
    line.split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn peak_memory() -> Option<u64> {
    use windows_sys::Win32::System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: the current process pseudo-handle is valid and the writable buffer
    // has exactly the size passed to the system call. No handle needs closing.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (ok != 0).then_some(counters.PeakWorkingSetSize as u64)
}

#[cfg(not(any(target_os = "linux", windows)))]
pub(crate) fn peak_memory() -> Option<u64> {
    None
}
