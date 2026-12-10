//! Resident memory of the current process (RSS / peak RSS in MB), for pool sizing and benches.

#[derive(Debug, Default, serde::Serialize)]
pub struct MemoryUsage {
    pub rss_mb: f64,
    pub peak_rss_mb: f64,
}

#[cfg(target_os = "linux")]
pub fn current_memory_usage() -> MemoryUsage {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let kb = |key: &str| -> f64 {
        status
            .lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    MemoryUsage {
        rss_mb: kb("VmRSS:") / 1024.0,
        peak_rss_mb: kb("VmHWM:") / 1024.0,
    }
}

#[cfg(windows)]
pub fn current_memory_usage() -> MemoryUsage {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: plain FFI call with a correctly sized, zeroed out-struct for the current process.
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) == 0 {
            return MemoryUsage::default();
        }
        let mb = |b: usize| b as f64 / (1024.0 * 1024.0);
        MemoryUsage {
            rss_mb: mb(c.WorkingSetSize),
            peak_rss_mb: mb(c.PeakWorkingSetSize),
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn current_memory_usage() -> MemoryUsage {
    MemoryUsage::default()
}

#[cfg(test)]
mod tests {
    use super::current_memory_usage;

    #[test]
    #[cfg(any(target_os = "linux", windows))]
    fn current_process_reports_sane_rss() {
        let m = current_memory_usage();
        // A running test binary always has resident pages; peak can never be below current RSS.
        assert!(m.rss_mb > 0.0, "rss_mb={}", m.rss_mb);
        assert!(
            m.peak_rss_mb >= m.rss_mb,
            "peak {} < rss {}",
            m.peak_rss_mb,
            m.rss_mb
        );
    }
}
