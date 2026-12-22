//! DeskPilot core: UI-independent system logic.
//!
//! Everything in this crate is plain Rust so it can be unit-tested without a
//! Tauri runtime and reused by a future CLI.

pub mod collector;
pub mod process;

pub use collector::{MetricsSnapshot, SystemInfo};
pub use process::{ProcessError, ProcessInfo, ProcessKillOutcome};
