//! Desktop scanning and dry-run planning.
//!
//! `plan()` is pure with respect to the filesystem: it only reads metadata and
//! never modifies anything. `execute()` applies a plan produced here, so the
//! preview always matches what the executor will do.

use super::categories::{category_of, label_of};
use super::rules::{Action, FileFacts, Rule, render_template};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanFile {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub category: String,
    pub category_label: String,
    pub size: u64,
    pub modified: i64,
    pub created: i64,
    pub has_rule: bool,
    /// Shell icon as a PNG data URL (populated by the organizer preview).
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlanKind {
    Move,
    Rename,
    Trash,
}

impl PlanKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            PlanKind::Move => "move",
            PlanKind::Rename => "rename",
            PlanKind::Trash => "trash",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanRow {
    pub seq: usize,
    pub src: String,
    pub dst: String,
    pub kind: PlanKind,
    pub rule_id: String,
    pub rule_name: String,
    pub size: u64,
    /// Unix seconds of the source file's modification time (used to detect
    /// changes before undo).
    pub mtime: i64,
    /// True when the destination was adjusted to avoid an existing file.
    pub conflict_renamed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizerPlan {
    pub desktop: String,
    pub scanned: usize,
    pub matched: usize,
    pub skipped: usize,
    pub rows: Vec<PlanRow>,
}

fn to_unix(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// True when `name` should be ignored: hidden files, system metadata files.
fn is_ignored_name(name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    let lc = name.to_ascii_lowercase();
    matches!(
        lc.as_str(),
        "desktop.ini" | "thumbs.db" | "$recycle.bin" | "system volume information"
    )
}

/// List top-level regular files of the desktop.
pub fn scan_desktop(desktop: &Path, rules: &[Rule]) -> Vec<ScanFile> {
    let now = SystemTime::now();
    let rd = match std::fs::read_dir(desktop) {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        if is_ignored_name(&name) {
            continue;
        }
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let Some(facts) = FileFacts::from_path(&path, now) else {
            continue;
        };
        let has_rule = first_matching_rule(rules, &facts).is_some();
        out.push(ScanFile {
            path: path.to_string_lossy().into_owned(),
            name: facts.name,
            ext: facts.ext,
            category: facts.category.to_string(),
            category_label: label_of(facts.category).to_string(),
            size: facts.size,
            modified: to_unix(facts.modified),
            created: to_unix(facts.created),
            has_rule,
            icon: None,
        });
    }
    out.sort_by_key(|f| f.name.to_lowercase());
    out
}

fn first_matching_rule<'a>(rules: &'a [Rule], facts: &FileFacts) -> Option<&'a Rule> {
    let mut sorted: Vec<&Rule> = rules.iter().filter(|r| r.enabled).collect();
    sorted.sort_by_key(|r| r.priority);
    sorted.into_iter().find(|r| r.matches(facts))
}

/// Folders that must never be used as move targets.
fn is_forbidden_target(target: &Path) -> bool {
    let s = target
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    let trimmed = s.trim_end_matches('\\');
    if trimmed.len() <= 2 && trimmed.ends_with(':') {
        return true; // drive root like "c:"
    }
    const SYS: &[&str] = &[
        "\\windows",
        "\\program files",
        "\\program files (x86)",
        "\\programdata",
        "\\system32",
        "\\users\\default",
    ];
    SYS.iter()
        .any(|p| trimmed.ends_with(p) || trimmed.contains(&format!("{p}\\")))
}

/// Reject absolute or `..`-containing paths, and paths outside `desktop`.
fn resolve_target(desktop: &Path, target: &Path) -> Option<PathBuf> {
    if target
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    let full = if target.is_absolute() {
        target.to_path_buf()
    } else {
        desktop.join(target)
    };
    if !full.starts_with(desktop) {
        return None;
    }
    if is_forbidden_target(&full) {
        return None;
    }
    Some(full)
}

/// Append ` (n)` before the extension until the path is unused.
fn unique_path(dir: &Path, file_name: &str, claimed: &HashSet<PathBuf>) -> (PathBuf, bool) {
    let base = dir.join(file_name);
    let key = |p: &Path| p.to_string_lossy().to_lowercase();
    if !base.exists() && !claimed.contains(&PathBuf::from(key(&base))) {
        return (base, false);
    }
    let p = Path::new(file_name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| file_name.to_string());
    let ext = p
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    for n in 2..10_000 {
        let candidate_name = if ext.is_empty() {
            format!("{stem} ({n})")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        let cand = dir.join(&candidate_name);
        if !cand.exists() && !claimed.contains(&PathBuf::from(key(&cand))) {
            return (cand, true);
        }
    }
    (base, true)
}

/// Build a dry-run plan for the desktop.
///
/// `quarantine_root` is only used to render the destination of `Trash`
/// actions (`<quarantine_root>/<name>`); rows of kind `Trash` get a per-batch
/// subfolder assigned at execution time.
pub fn plan(
    desktop: &Path,
    rules: &[Rule],
    quarantine_root: &Path,
) -> Result<OrganizerPlan, std::io::Error> {
    let desktop = desktop.to_path_buf();
    let now = SystemTime::now();
    let files = scan_desktop(&desktop, rules);
    let scanned = files.len();

    let mut rows = Vec::new();
    let mut claimed: HashSet<PathBuf> = HashSet::new();
    let mut skipped = 0usize;

    let mut sorted_rules: Vec<&Rule> = rules.iter().filter(|r| r.enabled).collect();
    sorted_rules.sort_by_key(|r| r.priority);

    for file in &files {
        let src = PathBuf::from(&file.path);
        let Some(facts) = FileFacts::from_path(&src, now) else {
            skipped += 1;
            continue;
        };
        let Some(rule) = sorted_rules.iter().copied().find(|r| r.matches(&facts)) else {
            skipped += 1;
            continue;
        };

        let mut current = src.clone();
        let mut current_name = facts.name.clone();
        let mut kind: Option<PlanKind> = None;
        let mut conflict_renamed = false;

        for action in &rule.actions {
            match action {
                Action::Move { target } => {
                    let rendered = render_template(target, &facts, &desktop, &rule.name);
                    let target_path = PathBuf::from(&rendered);
                    let Some(dir) = resolve_target(&desktop, &target_path) else {
                        continue;
                    };
                    if dir == desktop || dir == current {
                        continue;
                    }
                    let (final_path, renamed) = unique_path(&dir, &current_name, &claimed);
                    if final_path == current {
                        continue;
                    }
                    claimed.insert(PathBuf::from(final_path.to_string_lossy().to_lowercase()));
                    current = final_path;
                    kind = Some(PlanKind::Move);
                    conflict_renamed |= renamed;
                }
                Action::Rename { template } => {
                    let rendered = render_template(template, &facts, &desktop, &rule.name);
                    let new_name = sanitize_file_name(&rendered);
                    if new_name.is_empty() || new_name == current_name {
                        continue;
                    }
                    let parent = current
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| desktop.clone());
                    let (final_path, renamed) = unique_path(&parent, &new_name, &claimed);
                    if final_path == current {
                        continue;
                    }
                    claimed.insert(PathBuf::from(final_path.to_string_lossy().to_lowercase()));
                    current = final_path;
                    current_name = new_name;
                    kind = Some(PlanKind::Rename);
                    conflict_renamed |= renamed;
                }
                Action::Trash => {
                    let qdir = quarantine_root.to_path_buf();
                    let (final_path, renamed) = unique_path(&qdir, &current_name, &claimed);
                    claimed.insert(PathBuf::from(final_path.to_string_lossy().to_lowercase()));
                    current = final_path;
                    kind = Some(PlanKind::Trash);
                    conflict_renamed |= renamed;
                }
            }
        }

        let Some(kind) = kind else {
            skipped += 1;
            continue;
        };
        if current == src {
            skipped += 1;
            continue;
        }

        rows.push(PlanRow {
            seq: rows.len(),
            src: src.to_string_lossy().into_owned(),
            dst: current.to_string_lossy().into_owned(),
            kind,
            rule_id: rule.id.clone(),
            rule_name: rule.name.clone(),
            size: facts.size,
            mtime: to_unix(facts.modified),
            conflict_renamed,
        });
    }

    Ok(OrganizerPlan {
        desktop: desktop.to_string_lossy().into_owned(),
        scanned,
        matched: rows.len(),
        skipped,
        rows,
    })
}

fn sanitize_file_name(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' | '/' | '\\' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect::<String>()
        .trim()
        .trim_end_matches(['.', ' '])
        .to_string()
}

/// Convenience: category lookup re-exported for scan consumers.
pub fn category_of_ext(ext: &str) -> &'static str {
    category_of(ext)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::organizer::rules::default_rules;
    use std::fs;

    fn setup_desktop() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("deskpilot-plan-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("photo.png"), b"png").unwrap();
        fs::write(dir.join("report.pdf"), b"pdf").unwrap();
        fs::write(dir.join("notes.txt"), b"txt").unwrap();
        fs::write(dir.join("mystery.zzz"), b"zzz").unwrap();
        dir
    }

    #[test]
    fn dry_run_does_not_touch_files() {
        let desktop = setup_desktop();
        let rules = default_rules();
        let quarantine = desktop.join("__q");
        let p = plan(&desktop, &rules, &quarantine).unwrap();
        assert_eq!(p.scanned, 4);
        assert_eq!(p.rows.len(), 3); // photo, report, notes; mystery has no rule
        for f in ["photo.png", "report.pdf", "notes.txt", "mystery.zzz"] {
            assert!(desktop.join(f).exists(), "dry-run must not move {f}");
        }
        assert!(!desktop.join("图片").exists());
        let _ = fs::remove_dir_all(desktop);
    }

    #[test]
    fn plan_targets_use_category_folders_and_no_overwrite() {
        let desktop = setup_desktop();
        // Pre-existing destination should get a conflict suffix.
        fs::create_dir_all(desktop.join("图片")).unwrap();
        fs::write(desktop.join("图片").join("photo.png"), b"existing").unwrap();

        let rules = default_rules();
        let quarantine = desktop.join("__q");
        let p = plan(&desktop, &rules, &quarantine).unwrap();
        let photo = p
            .rows
            .iter()
            .find(|r| r.src.ends_with("photo.png"))
            .unwrap();
        assert!(photo.conflict_renamed);
        assert!(photo.dst.replace('\\', "/").ends_with("图片/photo (2).png"));
        assert_eq!(photo.kind, PlanKind::Move);
        let _ = fs::remove_dir_all(desktop);
    }

    #[test]
    fn two_files_named_alike_get_distinct_plan_targets() {
        // Rename rule collapsing two files into the same name.
        let dir = std::env::temp_dir().join(format!("deskpilot-dup-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.txt"), b"1").unwrap();
        fs::write(dir.join("b.txt"), b"2").unwrap();
        let mut rule = Rule::new("r", "合并名", 1);
        rule.conditions.push(crate::organizer::rules::Condition {
            field: crate::organizer::rules::Field::Extension,
            op: crate::organizer::rules::Op::In,
            value: serde_json::json!(["txt"]),
        });
        rule.actions = vec![Action::Rename {
            template: "same.{ext}".into(),
        }];
        let p = plan(&dir, &[rule], &dir.join("__q")).unwrap();
        assert_eq!(p.rows.len(), 2);
        assert_ne!(p.rows[0].dst, p.rows[1].dst);
        assert!(p.rows.iter().any(|r| r.dst.ends_with("same (2).txt")));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn parent_dir_escape_is_rejected() {
        let desktop = Path::new("C:/Users/me/Desktop");
        assert!(resolve_target(desktop, Path::new("{desktop}/../evil")).is_none());
        assert!(resolve_target(desktop, Path::new("C:/Windows/System32")).is_none());
        assert!(resolve_target(desktop, Path::new("C:/")).is_none());
        assert!(resolve_target(desktop, Path::new("{desktop}/图片")).is_some());
        assert!(resolve_target(desktop, Path::new("图片")).is_some());
    }
}
