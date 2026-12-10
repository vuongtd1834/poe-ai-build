//! Child stdio pumps: a reader thread turns stdout lines into a channel so the parent can wait
//! with a timeout (audit A14), and stderr is always drained (a full stderr pipe would block the
//! worker) into the app log, or the console with `show_log`.
use std::io::{BufRead, BufReader, Read};
use std::process::ChildStdout;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

pub enum LineError {
    Timeout,
    Closed,
    Io(std::io::Error),
}

pub struct LineReader {
    rx: Receiver<std::io::Result<String>>,
}

impl LineReader {
    pub fn spawn(stdout: ChildStdout) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("pob-worker-stdout".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let stop = line.is_err();
                    if tx.send(line).is_err() || stop {
                        break;
                    }
                }
            })
            .expect("spawn stdout reader thread");
        Self { rx }
    }

    /// Next non-empty line within `timeout`.
    pub fn next(&self, timeout: Duration) -> Result<String, LineError> {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(Ok(line)) if line.trim().is_empty() => continue,
                Ok(Ok(line)) => return Ok(line),
                Ok(Err(e)) => return Err(LineError::Io(e)),
                Err(RecvTimeoutError::Timeout) => return Err(LineError::Timeout),
                Err(RecvTimeoutError::Disconnected) => return Err(LineError::Closed),
            }
        }
    }
}

/// Drain the worker's stderr (PoB's ConPrintf log) on a background thread.
pub fn drain_stderr(stderr: impl Read + Send + 'static, show_log: bool) {
    let _ = std::thread::Builder::new()
        .name("pob-worker-stderr".into())
        .spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if show_log {
                    eprintln!("{line}");
                } else {
                    log::debug!("pob-worker: {line}");
                }
            }
        });
}
