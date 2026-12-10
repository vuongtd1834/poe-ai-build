//! Worker process-tree containment (audit A8): no orphaned `--pob-worker` processes, ever.
//! - Unix: each worker leads its own process group; `kill_tree` signals the whole group, and the
//!   worker's watchdog exits when its parent dies (`spawn_parent_watchdog`).
//!   PR_SET_PDEATHSIG is avoided on purpose: it fires when the *spawning thread* exits.
//! - Windows: every worker joins one process-wide Job Object with KILL_ON_JOB_CLOSE (the OS
//!   kills all workers when the app exits or crashes) and a per-process memory cap.
use std::process::{Child, Command};

/// Per-worker memory cap enforced by the OS where available (Windows Job Object). Linux/macOS
/// use RSS polling in the pool instead (RLIMIT_AS breaks LuaJIT's allocator).
pub const WORKER_MEMORY_LIMIT_BYTES: usize = 2560 << 20;

/// Prepare the command before spawn.
pub fn configure(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = cmd;
}

/// Bind a freshly spawned child to the containment mechanism.
pub fn attach(child: &Child) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        windows_job::assign(child)
    }
    #[cfg(not(windows))]
    {
        let _ = child;
        Ok(())
    }
}

/// Kill the child and everything it spawned (Unix: its process group; Windows: the child only,
/// grandchildren die with the Job Object when the app exits), then reap it. Call once per
/// child: after the reap its group id may be reused (review L1, L7).
pub fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        // The child's pid is its process-group id (`process_group(0)`).
        if let Ok(pgid) = i32::try_from(child.id()) {
            // SAFETY: plain syscall; a negative pid addresses the process group.
            unsafe {
                libc::kill(-pgid, libc::SIGKILL);
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Exit when the parent dies (audit A8). Unix: the worker is reparented, so `getppid` no longer
/// equals the pid the parent passed (`--parent-pid`; also catches a parent that died before
/// this thread started, review L2). The parent-owned scratch dir is removed first (review L3).
/// Windows: the parent's Job Object (KILL_ON_JOB_CLOSE) already kills us; nothing to poll.
pub fn spawn_parent_watchdog(parent_pid: Option<u32>, scratch: Option<std::path::PathBuf>) {
    #[cfg(unix)]
    {
        // SAFETY: getppid has no preconditions.
        let parent = parent_pid
            .map(|p| p as i32)
            .unwrap_or_else(|| unsafe { libc::getppid() });
        let _ = std::thread::Builder::new()
            .name("parent-watchdog".into())
            .spawn(move || loop {
                // SAFETY: as above.
                if unsafe { libc::getppid() } != parent {
                    // Only a scratch dir this app created (review N7: never a real directory).
                    let ours = |d: &std::path::Path| {
                        d.file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with("pob-worker-"))
                    };
                    if let Some(dir) = scratch.as_deref().filter(|d| ours(d)) {
                        let _ = std::fs::remove_dir_all(dir);
                    }
                    std::process::exit(3);
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            });
    }
    #[cfg(not(unix))]
    let _ = (parent_pid, scratch);
}

#[cfg(windows)]
mod windows_job {
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use std::sync::OnceLock;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    };

    /// Job handle stored as usize (HANDLE is a raw pointer); never closed: closing happens when
    /// the app process exits, which is exactly when the workers must die.
    static JOB: OnceLock<Option<usize>> = OnceLock::new();

    fn job() -> Option<usize> {
        *JOB.get_or_init(|| {
            // SAFETY: documented Win32 calls with valid pointers to a zeroed, sized struct.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return None;
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags =
                    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
                info.ProcessMemoryLimit = super::WORKER_MEMORY_LIMIT_BYTES;
                let ok = SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const core::ffi::c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                (ok != 0).then_some(job as usize)
            }
        })
    }

    pub fn assign(child: &Child) -> std::io::Result<()> {
        let job = job().ok_or_else(|| std::io::Error::other("CreateJobObject failed"))?;
        // SAFETY: both handles are valid for the duration of the call.
        let ok = unsafe { AssignProcessToJobObject(job as _, child.as_raw_handle() as _) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}
