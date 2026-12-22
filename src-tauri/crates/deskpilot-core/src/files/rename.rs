//! Batch rename: template or regex based, with preview and journaled undo.

use super::FileToolError;
use crate::organizer::journal::{Journal, NewOp};
use crate::organizer::rules::{FileFacts, render_template};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameOptions {
    /// `template` (uses `{name} {ext} {yyyy} {MM} {dd} {index}`) or `regex`.
    pub mode: RenameMode,
    pub template: Option<String>,
    pub pattern: Option<String>,
    pub replacement: Option<String>,
    /// Start index for `{index}` (default 1).
    pub start_index: Option<u32>,
    /// Zero-pad width for `{index}` (default 2).
    pub pad: Option<u32>,
    pub dry_run: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RenameMode {
    Template,
    Regex,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameRow {
    pub src: String,
    pub dst: String,
    pub conflict: bool,
    pub skip_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenamePreview {
    pub rows: Vec<RenameRow>,
    pub changed: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameResult {
    pub batch_id: String,
    pub renamed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub rows: Vec<RenameRow>,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Build the preview without touching the filesystem.
pub fn rename_preview(
    files: &[PathBuf],
    opts: &RenameOptions,
) -> Result<RenamePreview, FileToolError> {
    let now = SystemTime::now();
    let mut claimed: HashSet<String> = HashSet::new();
    let sources: HashSet<String> = files
        .iter()
        .map(|p| p.to_string_lossy().to_lowercase())
        .collect();
    let mut rows = Vec::new();
    let mut index = opts.start_index.unwrap_or(1);
    let pad = opts.pad.unwrap_or(2) as usize;

    let regex = match opts.mode {
        RenameMode::Regex => {
            let pat = opts.pattern.as_deref().unwrap_or("");
            if pat.is_empty() {
                return Err(FileToolError::InvalidOptions("正则不能为空".into()));
            }
            Some(
                regex::Regex::new(pat)
                    .map_err(|e| FileToolError::InvalidOptions(format!("正则无效: {e}")))?,
            )
        }
        RenameMode::Template => None,
    };

    for path in files {
        let Some(facts) = FileFacts::from_path(path, now) else {
            rows.push(RenameRow {
                src: path.to_string_lossy().into_owned(),
                dst: String::new(),
                conflict: false,
                skip_reason: Some("不是可读取的普通文件".into()),
            });
            continue;
        };
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let new_name = match opts.mode {
            RenameMode::Template => {
                let tpl = opts.template.as_deref().unwrap_or("{name}_{index}.{ext}");
                let mut rendered = render_template(tpl, &facts, parent, "");
                // {index} is not part of render_template; substitute manually.
                let idx = format!("{:0width$}", index, width = pad);
                rendered = rendered.replace("{index}", &idx);
                let has_ext_var = tpl.contains("{ext}") || tpl.contains("{filename}");
                if !has_ext_var && !facts.ext.is_empty() && !rendered.ends_with(&facts.ext) {
                    rendered = format!("{rendered}.{}", facts.ext);
                }
                index += 1;
                rendered
            }
            RenameMode::Regex => {
                let re = regex.as_ref().unwrap();
                let rep = opts.replacement.as_deref().unwrap_or("");
                re.replace_all(&facts.name, rep).into_owned()
            }
        };

        let new_name = sanitize_component(&new_name);
        if new_name.is_empty() || new_name == facts.name {
            rows.push(RenameRow {
                src: facts.path.to_string_lossy().into_owned(),
                dst: facts.path.to_string_lossy().into_owned(),
                conflict: false,
                skip_reason: Some("名称无变化".into()),
            });
            continue;
        }

        let (final_path, conflict) = unique_planned(parent, &new_name, &claimed, &sources);
        claimed.insert(final_path.to_string_lossy().to_lowercase());
        // Skipping files whose target path is the same as the source is a no-op.
        rows.push(RenameRow {
            src: facts.path.to_string_lossy().into_owned(),
            dst: final_path.to_string_lossy().into_owned(),
            conflict,
            skip_reason: None,
        });
    }

    let changed = rows.iter().filter(|r| r.skip_reason.is_none()).count();
    let skipped = rows.len() - changed;
    Ok(RenamePreview {
        rows,
        changed,
        skipped,
    })
}

/// Apply the rename plan. Uses the shared organizer journal so the batch can be
/// undone from history.
pub fn rename_execute(
    files: &[PathBuf],
    opts: &RenameOptions,
    journal: &Journal,
) -> Result<RenameResult, FileToolError> {
    let preview = rename_preview(files, opts)?;
    let batch_id = uuid::Uuid::new_v4().to_string();
    let first_dir = files
        .first()
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    journal
        .create_batch(&batch_id, &first_dir, preview.changed, now_unix())
        .map_err(|e| FileToolError::Other(e.to_string()))?;

    let mut renamed = 0usize;
    let mut failed = 0usize;
    let mut rows = Vec::with_capacity(preview.rows.len());
    let mut seq = 0i64;

    for mut row in preview.rows {
        if row.skip_reason.is_some() {
            rows.push(row);
            continue;
        }
        let src = PathBuf::from(&row.src);
        let dst = PathBuf::from(&row.dst);

        // The final check right before the rename: never overwrite.
        if dst.exists() && dst != src {
            row.skip_reason = Some("目标文件已存在".into());
            rows.push(row);
            continue;
        }
        let meta = match std::fs::metadata(&src) {
            Ok(m) => m,
            Err(e) => {
                row.skip_reason = Some(format!("读取源文件失败: {e}"));
                failed += 1;
                rows.push(row);
                continue;
            }
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let op_id = journal
            .insert_op(&NewOp {
                batch_id: &batch_id,
                seq,
                kind: "rename",
                src: &src,
                dst: &dst,
                size: meta.len(),
                mtime,
            })
            .map_err(|e| FileToolError::Other(e.to_string()))?;
        seq += 1;

        match std::fs::rename(&src, &dst) {
            Ok(()) => {
                let _ = journal.mark_op_done(op_id);
                renamed += 1;
                rows.push(row);
            }
            Err(e) => {
                let msg = format!("重命名失败: {e}");
                let _ = journal.mark_op_failed(op_id, &msg);
                failed += 1;
                row.skip_reason = Some(msg);
                rows.push(row);
            }
        }
    }

    journal
        .finish_batch(&batch_id, renamed as i64)
        .map_err(|e| FileToolError::Other(e.to_string()))?;

    Ok(RenameResult {
        batch_id,
        renamed,
        failed,
        skipped: rows.iter().filter(|r| r.skip_reason.is_some()).count(),
        rows,
    })
}

fn sanitize_component(name: &str) -> String {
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

/// Ensure two planned renames never collide with each other or existing files.
///
/// `sources` holds the lowercased paths of every file in this batch: a target
/// that only collides with another batch *source* is fine, because that source
/// will be renamed away as well (unless it is skipped, which the executor
/// re-checks right before renaming).
fn unique_planned(
    dir: &Path,
    file_name: &str,
    claimed: &HashSet<String>,
    sources: &HashSet<String>,
) -> (PathBuf, bool) {
    let key = |p: &Path| p.to_string_lossy().to_lowercase();
    let first = dir.join(file_name);
    let first_key = key(&first);
    let occupied =
        |p: &Path| (p.exists() && !sources.contains(&key(p))) || claimed.contains(&key(p));
    if !occupied(&first) {
        return (first, false);
    }
    let p = Path::new(file_name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut n = 2;
    loop {
        let name = if ext.is_empty() {
            format!("{stem} ({n})")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        let cand = dir.join(&name);
        if !occupied(&cand) && !claimed.contains(&key(&cand)) {
            return (cand, true);
        }
        n += 1;
        if n >= 10_000 {
            return (dir.join(format!("{first_key}.renamed")), true);
        }
    }
}

/// Convenience wrapper to undo a rename batch through the shared executor.
pub fn rename_undo(
    journal: &Journal,
    batch_id: &str,
) -> Result<crate::organizer::UndoResult, FileToolError> {
    crate::organizer::executor::undo(journal, batch_id)
        .map_err(|e| FileToolError::Other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_files(names: &[&str]) -> (PathBuf, Vec<PathBuf>) {
        let dir = std::env::temp_dir().join(format!("deskpilot-ren-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = names
            .iter()
            .map(|n| {
                let p = dir.join(n);
                std::fs::write(&p, format!("content-{n}")).unwrap();
                p
            })
            .collect();
        (dir, files)
    }

    #[test]
    fn template_rename_preview_and_execute_with_undo() {
        let (dir, files) = tmp_files(&["a.jpg", "b.jpg"]);
        let opts = RenameOptions {
            mode: RenameMode::Template,
            template: Some("photo_{index}.{ext}".into()),
            pattern: None,
            replacement: None,
            start_index: Some(1),
            pad: Some(3),
            dry_run: true,
        };
        let preview = rename_preview(&files, &opts).unwrap();
        assert_eq!(preview.changed, 2);
        assert!(preview.rows[0].dst.ends_with("photo_001.jpg"));
        assert!(preview.rows[1].dst.ends_with("photo_002.jpg"));
        // Dry-run leaves files untouched.
        assert!(dir.join("a.jpg").exists());
        assert!(!dir.join("photo_001.jpg").exists());

        let journal = Journal::open(&dir.join("journal.db")).unwrap();
        let res = rename_execute(&files, &opts, &journal).unwrap();
        assert_eq!(res.renamed, 2);
        assert!(dir.join("photo_001.jpg").exists());
        assert!(dir.join("photo_002.jpg").exists());
        assert!(!dir.join("a.jpg").exists());

        let undo = rename_undo(&journal, &res.batch_id).unwrap();
        assert_eq!(undo.restored, 2);
        assert!(dir.join("a.jpg").exists());
        assert!(dir.join("b.jpg").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn regex_rename_replaces_matched_part() {
        let (dir, files) = tmp_files(&["IMG_20240101_001.png", "IMG_20240102_002.png"]);
        let opts = RenameOptions {
            mode: RenameMode::Regex,
            template: None,
            pattern: Some(r"^IMG_\d+_(\d+)".into()),
            replacement: Some("pic_$1".into()),
            start_index: None,
            pad: None,
            dry_run: true,
        };
        let preview = rename_preview(&files, &opts).unwrap();
        assert!(preview.rows[0].dst.ends_with("pic_001.png"));
        assert!(preview.rows[1].dst.ends_with("pic_002.png"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn collisions_get_suffix_and_unchanged_are_skipped() {
        let (dir, files) = tmp_files(&["a.txt", "b.txt"]);
        // Existing target should force a conflict suffix.
        std::fs::write(dir.join("same.txt"), b"existing").unwrap();
        let opts = RenameOptions {
            mode: RenameMode::Template,
            template: Some("same.{ext}".into()),
            pattern: None,
            replacement: None,
            start_index: None,
            pad: None,
            dry_run: true,
        };
        let preview = rename_preview(&files, &opts).unwrap();
        let dsts: Vec<_> = preview.rows.iter().map(|r| r.dst.clone()).collect();
        assert_ne!(dsts[0], dsts[1]);
        assert!(preview.rows.iter().any(|r| r.conflict));
        // "same.txt" itself is not in the input list so no unchanged rows here.
        assert_eq!(preview.changed, 2);

        let unchanged = RenameOptions {
            template: Some("{filename}".into()),
            ..opts
        };
        let preview2 = rename_preview(&files, &unchanged).unwrap();
        assert_eq!(preview2.changed, 0);
        assert_eq!(preview2.skipped, 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
