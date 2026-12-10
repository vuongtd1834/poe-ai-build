//! Worker pool size (audit A1): `min(cores - 1, (available RAM - 2 GB) / rss_est, 8)`, at least 1.
//! Constants, not settings. `rss_est` from phase 1 measurements (peak ~0.5 GB + margin).

pub const RSS_EST_BYTES: u64 = 600 << 20;
pub const RAM_RESERVE_BYTES: u64 = 2 << 30;
pub const MAX_WORKERS: usize = 8;
/// Recycle a worker above this RSS (Linux/macOS cap; Windows also has the Job Object limit).
pub const RECYCLE_RSS_MB: f64 = 1500.0;

pub fn pool_size(cores: usize, available_bytes: Option<u64>) -> usize {
    let by_cpu = cores.saturating_sub(1).max(1);
    let by_ram = available_bytes
        .map(|b| (b.saturating_sub(RAM_RESERVE_BYTES) / RSS_EST_BYTES) as usize)
        .unwrap_or(by_cpu);
    by_cpu.min(by_ram).clamp(1, MAX_WORKERS)
}

/// Pool size for this machine right now.
pub fn current_pool_size() -> usize {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2);
    pool_size(cores, available_memory_bytes())
}

/// Physical memory available to new processes, if the platform tells us.
pub fn available_memory_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
        let line = meminfo.lines().find(|l| l.starts_with("MemAvailable:"))?;
        let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb * 1024)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: zeroed struct with dwLength set, as the API requires.
        unsafe {
            let mut st: MEMORYSTATUSEX = std::mem::zeroed();
            st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            (GlobalMemoryStatusEx(&mut st) != 0).then_some(st.ullAvailPhys)
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_is_bounded_by_cpu_ram_and_cap() {
        const GB: u64 = 1 << 30;
        assert_eq!(pool_size(12, Some(16 * GB)), 8, "cap");
        assert_eq!(pool_size(12, Some(4 * GB)), 3, "ram: (4-2)/0.6");
        assert_eq!(pool_size(4, Some(64 * GB)), 3, "cpu: cores-1");
        assert_eq!(pool_size(1, Some(GB)), 1, "never zero");
        assert_eq!(pool_size(6, None), 5);
    }
}
