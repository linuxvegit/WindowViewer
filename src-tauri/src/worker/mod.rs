//! Worker thread: single STA, runs all Win32/COM calls.
//! See spec §3.1 + ADR-0002.
//!
//! Phase 1 task 1.7 adds `commands`; task 1.8 adds `thread`. Submodule
//! `supervisor` arrives in task 1.9; re-exports are finalized in task 1.10.

pub mod commands;
pub mod state;
pub mod supervisor;
pub mod thread;
