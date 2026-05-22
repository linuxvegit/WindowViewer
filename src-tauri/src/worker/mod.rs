//! Worker thread: single STA, runs all Win32/COM calls.
//! See spec §3.1 + ADR-0002.
//!
//! Phase 1 task 1.6 only declares `state`. Submodules `commands`, `supervisor`,
//! and `thread` arrive in tasks 1.7–1.9; re-exports are finalized in task 1.10.

pub mod state;
