//! Worker supervisor: command timeout, retry-once, auto-restart with
//! 3/60s fatal cap. See spec §8.2.

use crate::error::AppError;
use crate::worker::commands::WorkerCmd;
use crate::worker::thread::{self, WorkerHandle};
use std::collections::VecDeque;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{timeout, Instant};
use tracing::{error, info, warn};

const DEFAULT_TIMEOUT_MS: u64 = 3000;
const RESTART_WINDOW_SECS: u64 = 60;
const RESTART_LIMIT: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupervisorEvent {
    WorkerRestarted,
    WorkerFatal,
}

pub struct Supervisor {
    handle: Option<WorkerHandle>,
    restart_times: VecDeque<Instant>,
    event_tx: mpsc::UnboundedSender<SupervisorEvent>,
    timeout_dur: Duration,
}

impl Supervisor {
    #[must_use]
    pub fn new(event_tx: mpsc::UnboundedSender<SupervisorEvent>) -> Self {
        Self {
            handle: Some(thread::spawn()),
            restart_times: VecDeque::new(),
            event_tx,
            timeout_dur: Duration::from_millis(DEFAULT_TIMEOUT_MS),
        }
    }

    /// Send a command and await its oneshot reply, with timeout/retry/restart.
    /// `make_cmd` is called once per attempt and returns the cmd + reply receiver.
    pub async fn run<T, F>(&mut self, mut make_cmd: F) -> Result<T, SupervisorError>
    where
        F: FnMut() -> (
            WorkerCmd,
            tokio::sync::oneshot::Receiver<Result<T, AppError>>,
        ),
    {
        for attempt in 0..2 {
            let Some(handle) = self.handle.as_ref() else {
                return Err(SupervisorError::Fatal);
            };

            let (cmd, rx) = make_cmd();
            if handle.tx.send(cmd).is_err() {
                self.restart()?;
                continue;
            }

            match timeout(self.timeout_dur, rx).await {
                Ok(Ok(Ok(value))) => return Ok(value),
                Ok(Ok(Err(app_err))) => return Err(SupervisorError::App(app_err)),
                Ok(Err(_recv)) => {
                    self.restart()?;
                }
                Err(_to) => {
                    if attempt == 0 {
                        warn!("worker command timeout (attempt 1), retrying");
                        continue;
                    }
                    error!("worker command timeout on retry, treating as crash");
                    self.restart()?;
                }
            }
        }

        Err(SupervisorError::Fatal)
    }

    fn restart(&mut self) -> Result<(), SupervisorError> {
        let now = Instant::now();
        while let Some(t) = self.restart_times.front() {
            if now.duration_since(*t) > Duration::from_secs(RESTART_WINDOW_SECS) {
                self.restart_times.pop_front();
            } else {
                break;
            }
        }

        if self.restart_times.len() >= RESTART_LIMIT {
            error!(
                "worker restart limit ({}/60s) exceeded — fatal",
                RESTART_LIMIT
            );
            let _ = self.event_tx.send(SupervisorEvent::WorkerFatal);
            self.handle = None;
            return Err(SupervisorError::Fatal);
        }

        if let Some(old) = self.handle.take() {
            old.request_shutdown();
            // Don't join — a wedged worker would hang the supervisor.
        }

        info!("respawning worker");
        self.handle = Some(thread::spawn());
        self.restart_times.push_back(now);
        let _ = self.event_tx.send(SupervisorEvent::WorkerRestarted);
        Ok(())
    }
}

#[derive(Debug)]
pub enum SupervisorError {
    App(AppError),
    Fatal,
}

impl From<SupervisorError> for String {
    fn from(e: SupervisorError) -> Self {
        match e {
            SupervisorError::App(a) => a.to_string(),
            SupervisorError::Fatal => "worker fatal".into(),
        }
    }
}

#[must_use]
pub fn spawn_supervised_worker() -> (Supervisor, mpsc::UnboundedReceiver<SupervisorEvent>) {
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    (Supervisor::new(event_tx), event_rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_pinned() {
        assert_eq!(RESTART_LIMIT, 3);
        assert_eq!(RESTART_WINDOW_SECS, 60);
        assert_eq!(DEFAULT_TIMEOUT_MS, 3000);
    }

    #[test]
    fn supervisor_error_app_converts_to_string() {
        let e = SupervisorError::App(AppError::WindowGone { hwnd: 7 });
        let s: String = e.into();
        assert_eq!(s, "window gone: hwnd=7");
    }

    #[test]
    fn supervisor_error_fatal_converts_to_string() {
        let s: String = SupervisorError::Fatal.into();
        assert_eq!(s, "worker fatal");
    }
}
