//! One operation against one sidecar, from the request to the death of its process tree.

use std::process::ExitStatus;
use std::time::Duration;

use lapis_transfers::{CancelSignal, Delivery, ProgressReporter, ProviderError};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::time::{Instant, sleep_until, timeout};

use crate::SidecarConfig;
use crate::lines::{Line, Lines, Overflow};
use crate::process::{SidecarPipes, SidecarProcess};
use crate::wire::{CANCEL_LINE, Incoming, MAX_STDOUT_LINE, MAX_TEXT, delivery, parse};

/// How long output is still read once the process has exited or closed stdout, in case
/// something it started holds the pipes open.
const DRAIN: Duration = Duration::from_millis(500);
/// How long a killed tree is waited for.
const REAP: Duration = Duration::from_secs(5);

type Outcome<T = Delivery> = Result<T, ProviderError>;
/// Reads the result of one method; the error says how it breaks the protocol.
pub(crate) type Decode<T> = fn(Value) -> Result<T, String>;
type Output = Box<dyn AsyncRead + Send + Unpin>;

/// Runs an `acquire` with [`drive_as`].
pub(crate) async fn drive(
    process: Box<dyn SidecarProcess>,
    request: Vec<u8>,
    config: SidecarConfig,
    progress: ProgressReporter,
    cancel: CancelSignal,
) -> Outcome {
    let line = MAX_STDOUT_LINE;
    drive_as(process, request, config, progress, cancel, line, delivery).await
}

/// Runs the operation to its end. The future owns the process, so dropping it kills the tree;
/// when it returns, the tree is already dead. `max_line` bounds each stdout line.
pub(crate) async fn drive_as<T>(
    mut process: Box<dyn SidecarProcess>,
    request: Vec<u8>,
    config: SidecarConfig,
    progress: ProgressReporter,
    cancel: CancelSignal,
    max_line: usize,
    decode: Decode<T>,
) -> Outcome<T> {
    let Some(pipes) = process.take_pipes() else {
        return Err(error("sidecar.spawn", "the sidecar has no pipes", true));
    };
    let state = State {
        outbox: request,
        stdin: None,
        response: None,
        exit: None,
        exited: false,
        cancelled: false,
        deadline: None,
    };
    let replies = Replies {
        max_line,
        decode,
        state,
    };
    let outcome = converse(&mut *process, pipes, replies, config, progress, cancel).await;
    // Nothing may still be writing into staging once the caller has the result. A tree
    // that is already gone is an error here; drop kills again in any case.
    let _ = process.kill_tree();
    let _ = timeout(REAP, process.wait_tree()).await;
    outcome
}

/// The method's part of a conversation.
struct Replies<T> {
    max_line: usize,
    decode: Decode<T>,
    state: State<T>,
}

/// Where the conversation stands.
struct State<T> {
    /// Bytes still to be written to stdin.
    outbox: Vec<u8>,
    stdin: Option<Box<dyn AsyncWrite + Send + Unpin>>,
    response: Option<Outcome<T>>,
    exit: Option<ExitStatus>,
    exited: bool,
    cancelled: bool,
    /// Set once the operation is winding down; until then the idle timeout applies.
    deadline: Option<Instant>,
}

impl<T> State<T> {
    fn end_within(&mut self, time: Duration) {
        let at = Instant::now() + time;
        self.deadline = Some(self.deadline.map_or(at, |d| d.min(at)));
    }

    /// The result when the conversation is over.
    fn conclude(&mut self) -> Outcome<T> {
        if let Some(response) = self.response.take() {
            return response;
        }
        if self.cancelled {
            return Err(error(
                "sidecar.cancelled",
                "the sidecar was cancelled",
                true,
            ));
        }
        let how = match self.exit {
            Some(status) => format!("exited ({status})"),
            None => "closed its output".to_owned(),
        };
        let message = format!("the sidecar {how} without a response");
        Err(error("sidecar.exited", message, true))
    }
}

async fn converse<T>(
    process: &mut dyn SidecarProcess,
    pipes: SidecarPipes,
    replies: Replies<T>,
    config: SidecarConfig,
    progress: ProgressReporter,
    mut cancel: CancelSignal,
) -> Outcome<T> {
    let Replies {
        max_line,
        decode,
        mut state,
    } = replies;
    let mut stdout: Lines<Output> = Lines::new(pipes.stdout, max_line, Overflow::Refuse);
    let mut stderr: Lines<Output> = Lines::new(pipes.stderr, MAX_TEXT, Overflow::Truncate);
    let (mut stdout_open, mut stderr_open) = (true, true);
    state.stdin = Some(pipes.stdin);
    let mut idle_at = Instant::now() + config.idle_timeout;

    loop {
        if state.exited && !stdout_open && !stderr_open {
            return state.conclude();
        }
        let wake = state.deadline.unwrap_or(idle_at);
        tokio::select! {
            written = write(&mut state.stdin, &state.outbox), if !state.outbox.is_empty() => {
                match written {
                    Ok(count) if count > 0 => {
                        state.outbox.drain(..count);
                    }
                    // It stopped listening; its exit or output says the rest.
                    _ => {
                        state.stdin = None;
                        state.outbox.clear();
                    }
                }
            }
            line = stdout.next(), if stdout_open => match line {
                Some(Line::Text(line)) => {
                    idle_at = Instant::now() + config.idle_timeout;
                    if let Err(broken) = receive(&line, &mut state, decode, &progress, config) {
                        return Err(error("sidecar.protocol", broken, false));
                    }
                }
                Some(Line::TooLong) => {
                    let mib = max_line / (1024 * 1024);
                    let message = format!("a line on stdout is longer than {mib} MiB");
                    return Err(error("sidecar.protocol", message, false));
                }
                None => {
                    stdout_open = false;
                    if state.response.is_none() {
                        state.end_within(DRAIN);
                    }
                }
            },
            line = stderr.next(), if stderr_open => match line {
                Some(Line::Text(line)) => {
                    idle_at = Instant::now() + config.idle_timeout;
                    progress.log(format!("[stderr] {}", String::from_utf8_lossy(&line)));
                }
                Some(Line::TooLong) => {}
                None => stderr_open = false,
            },
            status = process.wait(), if !state.exited => {
                state.exited = true;
                state.exit = status.ok();
                state.end_within(DRAIN);
            }
            () = cancel.cancelled(), if !state.cancelled && state.response.is_none() => {
                state.cancelled = true;
                if state.stdin.is_some() {
                    state.outbox.extend_from_slice(CANCEL_LINE);
                }
                state.end_within(config.cancel_grace);
            }
            () = sleep_until(wake) => {
                if state.deadline.is_some() {
                    return state.conclude();
                }
                let message = "the sidecar has been silent for too long";
                return Err(error("sidecar.timeout", message, true));
            }
        }
    }
}

async fn write(
    stdin: &mut Option<Box<dyn AsyncWrite + Send + Unpin>>,
    bytes: &[u8],
) -> std::io::Result<usize> {
    match stdin {
        Some(stdin) => stdin.write(bytes).await,
        None => Ok(0),
    }
}

/// Acts on one stdout line. The error says how it breaks the protocol.
fn receive<T>(
    line: &[u8],
    state: &mut State<T>,
    decode: Decode<T>,
    progress: &ProgressReporter,
    config: SidecarConfig,
) -> Result<(), String> {
    match parse(line)? {
        Incoming::Progress(p) => {
            progress.report(p.bytes_done, p.bytes_total, p.bytes_per_second);
        }
        Incoming::Log(line) => progress.log(line),
        Incoming::DriverState(driver_state) => progress.set_driver_state(driver_state),
        Incoming::Ignored => {}
        Incoming::Response(response) => {
            let response = match response {
                Ok(result) => Ok(decode(result)?),
                Err(error) => Err(error),
            };
            if state.response.is_some() {
                return Err("the sidecar responded twice".into());
            }
            state.response = Some(response);
            // Closing stdin tells it to exit; a cancel not yet sent no longer matters.
            state.stdin = None;
            state.outbox.clear();
            let grace = if state.exited {
                DRAIN
            } else {
                config.cancel_grace
            };
            state.deadline = Some(Instant::now() + grace);
        }
    }
    Ok(())
}

fn error(code: &str, message: impl Into<String>, retryable: bool) -> ProviderError {
    ProviderError {
        code: code.to_owned(),
        message: message.into(),
        retryable,
        action: None,
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
