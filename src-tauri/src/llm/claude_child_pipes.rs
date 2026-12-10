//! Pipe threads for a Claude CLI child: stderr drained to EOF (tail logged), stdout split into
//! bounded lines on a channel, and the prompt written to stdin on its own thread, so no pipe
//! can block the session loop's timeout and cancel checks (phase 7 review M1/M2).

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{ChildStderr, ChildStdin, ChildStdout};
use std::sync::mpsc::{self, Receiver};

/// Stderr bytes kept for the debug log (the rest is read and dropped).
const STDERR_TAIL_BYTES: usize = 16 << 10;

/// Read stderr until EOF: a closed pipe could crash the CLI. Logs the last bytes.
pub fn drain_stderr(mut err: ChildStderr) {
    std::thread::spawn(move || {
        let mut tail = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) = err.read(&mut buf) {
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&buf[..n]);
            let excess = tail.len().saturating_sub(STDERR_TAIL_BYTES);
            tail.drain(..excess);
        }
        if !tail.is_empty() {
            log::debug!("claude stderr tail: {}", String::from_utf8_lossy(&tail));
        }
    });
}

/// Stdout lines (each at most `max_line` bytes) on a channel; `Err` ends the stream.
pub fn read_lines(out: ChildStdout, max_line: u64) -> Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(out);
        loop {
            let mut buf = Vec::new();
            match (&mut reader).take(max_line).read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(_) if !buf.ends_with(b"\n") && buf.len() as u64 >= max_line => {
                    let _ = tx.send(Err("stream-json line too long".into()));
                    break;
                }
                Ok(_) => {
                    if tx
                        .send(Ok(String::from_utf8_lossy(&buf).into_owned()))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                    break;
                }
            }
        }
    });
    rx
}

/// Write the prompt and close stdin (the CLI starts once the prompt is complete).
pub fn write_prompt(mut stdin: ChildStdin, prompt: String) {
    std::thread::spawn(move || {
        if let Err(e) = stdin.write_all(prompt.as_bytes()) {
            log::warn!("write prompt: {e}");
        }
    });
}
