//! DeskPilot core: UI-independent system logic.
//!
//! Everything in this crate is plain Rust so it can be unit-tested without a
//! Tauri runtime and reused by a future CLI.

pub mod cleanup;
pub mod collector;
pub mod files;
pub mod organizer;
pub mod process;
pub mod shell_icon;

pub use collector::{MetricsSnapshot, SystemInfo};
pub use organizer::{
    Action, Batch, BatchResult, Condition, Field, Journal, MatchMode, Op, OrganizerError,
    OrganizerPlan, PlanKind, PlanRow, Rule, ScanFile, UndoResult,
};
pub use process::{ProcessError, ProcessInfo, ProcessKillOutcome};
