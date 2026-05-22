//! Worker thread: single STA, runs all Win32/COM calls.
//! See spec §3.1 + ADR-0002.

pub mod commands;
pub mod state;
pub mod supervisor;
pub mod thread;

pub use commands::WorkerCmd;
pub use supervisor::{spawn_supervised_worker, Supervisor, SupervisorError, SupervisorEvent};
