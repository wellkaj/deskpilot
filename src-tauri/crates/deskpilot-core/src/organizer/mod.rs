//! DeskOrganizer: rule-based desktop organization with dry-run, journal and undo.

pub mod categories;
pub mod classify;
pub mod executor;
pub mod journal;
pub mod planner;
pub mod rules;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub use categories::{CATEGORIES, CategoryDef, category_of, label_of};
pub use classify::{
    CategoryGroup, ClassifyPreview, ClassifyResult, classify_desktop, preview_desktop,
};
pub use executor::{BatchResult, OrganizerError, UndoResult, UndoSkip};
pub use journal::{Batch, Journal, JournalError, OpRecord};
pub use planner::{OrganizerPlan, PlanKind, PlanRow, ScanFile};
pub use rules::{Action, Condition, Field, MatchMode, Op, Rule, default_rules};

/// Load rules from a JSON file, falling back to the built-in defaults.
pub fn load_rules(path: &Path) -> Vec<Rule> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| default_rules()),
        Err(_) => default_rules(),
    }
}

/// Persist rules as pretty JSON.
pub fn save_rules(path: &Path, rules: &[Rule]) -> Result<(), OrganizerError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(rules)
        .map_err(|e| OrganizerError::Io(std::io::Error::other(e)))?;
    std::fs::write(path, text)?;
    Ok(())
}

/// Guess the user's desktop folder: `%USERPROFILE%\Desktop`, falling back to
/// `Desktop` under the current directory when it does not exist.
pub fn default_desktop_dir() -> PathBuf {
    // Explicit override, mainly for development and testing with a sandbox folder.
    if let Ok(dir) = std::env::var("DESKPILOT_DESKTOP")
        && !dir.trim().is_empty()
    {
        return PathBuf::from(dir);
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(profile).join("Desktop");
        if p.is_dir() {
            return p;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let p = PathBuf::from(home).join("Desktop");
        if p.is_dir() {
            return p;
        }
    }
    PathBuf::from("Desktop")
}

/// Result of a list of past batches, annotated with whether each can be undone.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchSummary {
    #[serde(flatten)]
    pub batch: Batch,
    pub can_undo: bool,
}

/// Validate a rule before saving: reject empty names and unsafe targets.
pub fn validate_rules(rules: &[Rule]) -> Result<(), String> {
    for r in rules {
        if r.name.trim().is_empty() {
            return Err("规则名称不能为空".into());
        }
        for a in &r.actions {
            match a {
                Action::Move { target } => {
                    if target.trim().is_empty() {
                        return Err(format!("规则「{}」的移动目标为空", r.name));
                    }
                    if target.contains("..") {
                        return Err(format!("规则「{}」的移动目标不能包含 ..", r.name));
                    }
                }
                Action::Rename { template } => {
                    if template.trim().is_empty() {
                        return Err(format!("规则「{}」的重命名模板为空", r.name));
                    }
                }
                Action::Trash => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_roundtrip_through_disk() {
        let dir = std::env::temp_dir().join(format!("deskpilot-rules-{}", uuid::Uuid::new_v4()));
        let path = dir.join("rules.json");
        let rules = default_rules();
        save_rules(&path, &rules).unwrap();
        let loaded = load_rules(&path);
        assert_eq!(loaded.len(), rules.len());
        assert_eq!(loaded[0].id, rules[0].id);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn load_rules_falls_back_to_defaults_when_missing() {
        let missing = std::env::temp_dir().join("deskpilot-no-such-file.json");
        let loaded = load_rules(&missing);
        assert!(!loaded.is_empty());
    }

    #[test]
    fn validation_rejects_unsafe_targets() {
        let mut r = Rule::new("x", "bad", 1);
        r.actions.push(Action::Move {
            target: "{desktop}/../evil".into(),
        });
        assert!(validate_rules(&[r]).is_err());
        assert!(validate_rules(&default_rules()).is_ok());
    }
}
