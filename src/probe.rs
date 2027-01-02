//! Bounded-timeout subprocess execution and validation for CLI Usage spec probing and `usage` delegation.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Cap captured stdout at 16 MiB so a misbehaving executable cannot exhaust memory.
pub(crate) const MAX_STDOUT_BYTES: usize = 16 * 1024 * 1024;
/// Cap retained stderr at 64 KiB while still draining the pipe.
const MAX_STDERR_BYTES: usize = 64 * 1024;
/// Truncate single-line stderr excerpts in error diagnostics to keep output readable.
const MAX_STDERR_SNIPPET_CHARS: usize = 160;
/// Polling cadence for bounded-timeout child exit checks.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaptureLimit {
    Complete,
    Truncated,
}

pub(crate) struct BoundedCapture {
    pub(crate) bytes: Vec<u8>,
    pub(crate) limit: CaptureLimit,
}

impl BoundedCapture {
    const fn empty() -> Self {
        Self {
            bytes: Vec::new(),
            limit: CaptureLimit::Complete,
        }
    }
}

pub(crate) struct CapturedProcess {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: BoundedCapture,
    pub(crate) stderr: BoundedCapture,
}

pub(crate) struct CommandSpec<'a> {
    pub(crate) program: &'a OsStr,
    pub(crate) args: &'a [OsString],
    pub(crate) stdin: Option<&'a [u8]>,
    pub(crate) env: Option<(&'a str, &'a str)>,
    pub(crate) timeout: Duration,
}

pub(crate) enum CommandRunError {
    NotFound(io::Error),
    PermissionDenied(io::Error),
    Spawn(io::Error),
    TimedOut(Duration),
    Wait(io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AbortProbing {
    Continue,
    Stop,
}

pub(crate) enum ProbeStep {
    Matched {
        spec: Box<usage::Spec>,
        raw_kdl: String,
    },
    Failed {
        reason: String,
        abort_remaining: AbortProbing,
    },
}

pub(crate) fn run_command_captured(
    spec: &CommandSpec<'_>,
) -> Result<CapturedProcess, CommandRunError> {
    let mut command = Command::new(spec.program);
    command
        .args(spec.args)
        .stdin(if spec.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some((key, value)) = spec.env {
        command.env(key, value);
    }

    let mut child = command.spawn().map_err(|err| match err.kind() {
        io::ErrorKind::NotFound => CommandRunError::NotFound(err),
        io::ErrorKind::PermissionDenied => CommandRunError::PermissionDenied(err),
        _ => CommandRunError::Spawn(err),
    })?;

    // Drain stdout and stderr on dedicated threads so large specs cannot fill the OS pipe buffer.
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_reader = thread::spawn(move || {
        stdout_pipe.map_or_else(BoundedCapture::empty, |pipe| {
            read_bounded(pipe, MAX_STDOUT_BYTES)
        })
    });
    let stderr_reader = thread::spawn(move || {
        stderr_pipe.map_or_else(BoundedCapture::empty, |pipe| {
            read_bounded(pipe, MAX_STDERR_BYTES)
        })
    });

    let stdin_writer = match (child.stdin.take(), spec.stdin) {
        (Some(mut pipe), Some(payload)) => {
            let owned = payload.to_vec();
            Some(thread::spawn(move || match pipe.write_all(&owned) {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
                Err(err) => Err(err),
            }))
        }
        _ => None,
    };

    let status = wait_with_timeout(&mut child, spec.timeout)?;
    if let Some(writer) = stdin_writer
        && let Ok(Err(err)) = writer.join()
    {
        return Err(CommandRunError::Spawn(err));
    }
    let stdout = stdout_reader
        .join()
        .unwrap_or_else(|_| BoundedCapture::empty());
    let stderr = stderr_reader
        .join()
        .unwrap_or_else(|_| BoundedCapture::empty());

    Ok(CapturedProcess {
        status,
        stdout,
        stderr,
    })
}

pub(crate) fn run_probe(program: &OsStr, probe_args: &[String], timeout: Duration) -> ProbeStep {
    let os_args: Vec<OsString> = probe_args.iter().map(OsString::from).collect();
    let spec = CommandSpec {
        program,
        args: &os_args,
        stdin: None,
        env: None,
        timeout,
    };
    let captured = match run_command_captured(&spec) {
        Ok(captured) => captured,
        Err(CommandRunError::NotFound(err) | CommandRunError::PermissionDenied(err)) => {
            return ProbeStep::Failed {
                reason: format!("failed to spawn executable: {err}"),
                abort_remaining: AbortProbing::Stop,
            };
        }
        Err(CommandRunError::Spawn(err)) => {
            return ProbeStep::Failed {
                reason: format!("failed to spawn executable: {err}"),
                abort_remaining: AbortProbing::Continue,
            };
        }
        Err(CommandRunError::TimedOut(limit)) => {
            return ProbeStep::Failed {
                reason: format!("timed out after {}ms", limit.as_millis()),
                abort_remaining: AbortProbing::Continue,
            };
        }
        Err(CommandRunError::Wait(err)) => {
            return ProbeStep::Failed {
                reason: format!("failed waiting for process: {err}"),
                abort_remaining: AbortProbing::Continue,
            };
        }
    };

    validate_probe_output(captured.status, captured.stdout, &captured.stderr.bytes)
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Result<ExitStatus, CommandRunError> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                let elapsed = start.elapsed();
                if elapsed >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(CommandRunError::TimedOut(timeout));
                }
                let remaining = timeout.saturating_sub(elapsed);
                thread::sleep(POLL_INTERVAL.min(remaining));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(CommandRunError::Wait(err));
            }
        }
    }
}

fn read_bounded<R: Read>(mut reader: R, limit: usize) -> BoundedCapture {
    let mut bytes = Vec::new();
    let mut capture_limit = CaptureLimit::Complete;
    let mut chunk = [0_u8; 8192];

    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                let remaining = limit.saturating_sub(bytes.len());
                if remaining > 0 {
                    let take = read.min(remaining);
                    if let Some(slice) = chunk.get(..take) {
                        bytes.extend_from_slice(slice);
                    }
                }
                if read > remaining {
                    capture_limit = CaptureLimit::Truncated;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }

    BoundedCapture {
        bytes,
        limit: capture_limit,
    }
}

fn validate_probe_output(
    status: ExitStatus,
    stdout_cap: BoundedCapture,
    stderr_bytes: &[u8],
) -> ProbeStep {
    if !status.success() {
        return ProbeStep::Failed {
            reason: format_exit_failure(status, stderr_bytes),
            abort_remaining: AbortProbing::Continue,
        };
    }

    if stdout_cap.limit == CaptureLimit::Truncated {
        return ProbeStep::Failed {
            reason: format!("stdout exceeded maximum size of {MAX_STDOUT_BYTES} bytes"),
            abort_remaining: AbortProbing::Continue,
        };
    }

    let Ok(raw_kdl) = String::from_utf8(stdout_cap.bytes) else {
        return ProbeStep::Failed {
            reason: "stdout was not valid UTF-8".to_owned(),
            abort_remaining: AbortProbing::Continue,
        };
    };

    if raw_kdl.trim().is_empty() {
        return ProbeStep::Failed {
            reason: "exited 0 with empty stdout".to_owned(),
            abort_remaining: AbortProbing::Continue,
        };
    }

    match raw_kdl.parse::<usage::Spec>() {
        Ok(spec) if !spec.is_empty() => ProbeStep::Matched {
            spec: Box::new(spec),
            raw_kdl,
        },
        Ok(_) => ProbeStep::Failed {
            reason: "stdout parsed as an empty Usage spec".to_owned(),
            abort_remaining: AbortProbing::Continue,
        },
        Err(err) => ProbeStep::Failed {
            reason: format!("stdout was not valid Usage KDL: {err}"),
            abort_remaining: AbortProbing::Continue,
        },
    }
}

pub(crate) fn format_exit_failure(status: ExitStatus, stderr_bytes: &[u8]) -> String {
    let status_desc = match status.code() {
        Some(code) => format!("exited with status {code}"),
        None => "terminated by signal".to_owned(),
    };
    match first_non_empty_line(stderr_bytes) {
        Some(note) => format!("{status_desc} ({note})"),
        None => status_desc,
    }
}

fn first_non_empty_line(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    let mut clipped = String::new();
    for (idx, ch) in line.chars().enumerate() {
        if idx >= MAX_STDERR_SNIPPET_CHARS {
            clipped.push_str("...");
            break;
        }
        clipped.push(ch);
    }
    Some(clipped)
}
