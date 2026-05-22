//! Win32 thin wrappers + pure filter logic.
//!
//! `filters` is fully pure (table-driven tests).
//! Other modules wrap `unsafe` Win32 calls behind safe Rust and are intended
//! to be called from the single STA worker thread.

pub mod enumerate;
pub mod filters;
pub mod monitor;
pub mod window_ops;
