//! "Classify into category folders" — the simple one-click mode used by the
//! floating desktop island.
//!
//! Every desktop file is matched against the built-in category table (the
//! same table as the rule engine) and moved into `<desktop>/<label>/<name>`.
//! Files that already sit inside a category folder are never touched, and
//! every move goes through the shared [`Journal`] so it can be undone from the
//! history view.

use super::categories::CATEGORIES;
use super::journal::Journal;
use super::planner::ScanFile;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryGroup {
    /// Category id (e.g. `images`).
    pub id: String,
    /// Chinese display label, also the folder name on disk.
    pub label: String,
    /// Files currently on the desktop top level that belong to this category.
    pub files: Vec<ScanFile>,
    /// Number of files that would be moved if classification ran now.
    pub to_move: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassifyPreview {
    pub desktop: String,
    pub scanned: usize,
    pub to_move: usize,
    pub groups: Vec<CategoryGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassifyResult {
    pub batch_id: String,
    pub moved: usize,
    pub failed: usize,
    pub skipped: usize,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn to_unix(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn is_ignored(name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    matches!(
        name.to_ascii_lowercase().as_str(),
        "desktop.ini" | "thumbs.db" | "$recycle.bin" | "system volume information"
    )
}

fn category_label(id: &str) -> &'static str {
    CATEGORIES
        .iter()
        .find(|c| c.id == id)
        .map(|c| c.label)
        .unwrap_or("其他")
}

/// Scan the desktop top level and group files by built-in category.
///
/// Only files whose category folder is not the desktop root are returned:
/// files already inside a category folder are not on the top level anyway.
pub fn preview_desktop(desktop: &Path) -> ClassifyPreview {
    let mut files = Vec::new();
    if let Ok(rd) = fs::read_dir(desktop) {
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().map(|s| s.to_string_lossy().into_owned()) else {
                continue;
            };
            if is_ignored(&name) {
                continue;
            }
            if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let Some(meta) = fs::metadata(&path).ok() else {
                continue;
            };
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let category = super::categories::category_of(&ext);
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            let created = meta.created().unwrap_or(UNIX_EPOCH);
            files.push(ScanFile {
                path: path.to_string_lossy().into_owned(),
                name,
                ext,
                category: category.to_string(),
                category_label: category_label(category).to_string(),
                size: meta.len(),
                modified: to_unix(modified),
                created: to_unix(created),
                has_rule: category != "other",
                icon: crate::shell_icon::file_icon_data_url(&path),
            });
        }
    }
    files.sort_by_key(|f| f.name.to_lowercase());

    let mut groups: Vec<CategoryGroup> = Vec::new();
    for c in CATEGORIES {
        let cat_files: Vec<ScanFile> = files
            .iter()
            .filter(|f| f.category == c.id)
            .cloned()
            .collect();
        if cat_files.is_empty() {
            continue;
        }
        let to_move = if c.id == "other" { 0 } else { cat_files.len() };
        groups.push(CategoryGroup {
            id: c.id.to_string(),
            label: c.label.to_string(),
            files: cat_files,
            to_move,
        });
    }
    // Keep the built-in category order, then "other" at the end.
    groups.sort_by_key(|g| {
        CATEGORIES
            .iter()
            .position(|c| c.id == g.id)
            .unwrap_or(usize::MAX)
    });

    let to_move = groups.iter().map(|g| g.to_move).sum();
    ClassifyPreview {
        desktop: desktop.to_string_lossy().into_owned(),
        scanned: files.len(),
        to_move,
        groups,
    }
}

/// Move desktop top-level files into `<desktop>/<label>/`, journaling every
/// move so it can be undone. Returns the batch id and counts.
///
/// `skip_paths` lets the caller exclude files the user removed from the
/// floating island; those files stay where they are.
pub fn classify_desktop(
    desktop: &Path,
    journal: &Journal,
    skip_paths: &[String],
) -> Result<ClassifyResult, super::executor::OrganizerError> {
    let preview = preview_desktop(desktop);
    let skip: HashSet<String> = skip_paths.iter().map(|p| p.to_lowercase()).collect();
    let to_move: Vec<&ScanFile> = preview
        .groups
        .iter()
        .filter(|g| g.id != "other")
        .flat_map(|g| g.files.iter())
        .filter(|f| !skip.contains(&f.path.to_lowercase()))
        .collect();

    let batch_id = uuid::Uuid::new_v4().to_string();
    journal.create_batch(&batch_id, desktop, to_move.len(), now_unix())?;

    let mut claimed: HashSet<String> = HashSet::new();
    let mut moved = 0usize;
    let mut failed = 0usize;
    let mut seq = 0i64;

    for file in &to_move {
        let src = PathBuf::from(&file.path);
        let label = category_label(&file.category);
        let dir = desktop.join(label);
        let dst = unique_destination(&dir, &file.name, &claimed);
        claimed.insert(dst.to_string_lossy().to_lowercase());

        let meta = match fs::metadata(&src) {
            Ok(m) => m,
            Err(e) => {
                failed += 1;
                let _ = journal.mark_op_failed(
                    journal.insert_op(&super::journal::NewOp {
                        batch_id: &batch_id,
                        seq,
                        kind: "move",
                        src: &src,
                        dst: &dst,
                        size: 0,
                        mtime: 0,
                    })?,
                    &e.to_string(),
                );
                seq += 1;
                continue;
            }
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        if let Some(parent) = dst.parent()
            && let Err(e) = fs::create_dir_all(parent)
        {
            failed += 1;
            let _ = e;
            seq += 1;
            continue;
        }

        let op_id = journal.insert_op(&super::journal::NewOp {
            batch_id: &batch_id,
            seq,
            kind: "move",
            src: &src,
            dst: &dst,
            size: meta.len(),
            mtime,
        })?;
        seq += 1;

        match fs::rename(&src, &dst) {
            Ok(()) => {
                journal.mark_op_done(op_id)?;
                moved += 1;
            }
            Err(e) => {
                journal.mark_op_failed(op_id, &e.to_string())?;
                failed += 1;
            }
        }
    }

    journal.finish_batch(&batch_id, moved as i64)?;
    Ok(ClassifyResult {
        batch_id,
        moved,
        failed,
        skipped: preview.scanned - to_move.len(),
    })
}

/// Move arbitrary dropped files into `<desktop>/<label>/` (journaled, undoable).
/// Used when the user drags files onto the desktop island.
pub fn import_paths(
    desktop: &Path,
    paths: &[String],
    journal: &Journal,
) -> Result<ClassifyResult, super::executor::OrganizerError> {
    let batch_id = uuid::Uuid::new_v4().to_string();
    journal.create_batch(&batch_id, desktop, paths.len(), now_unix())?;
    let mut claimed: HashSet<String> = HashSet::new();
    let mut moved = 0usize;
    let mut failed = 0usize;
    let mut seq = 0i64;

    for p in paths {
        let src = PathBuf::from(p);
        let meta = match fs::metadata(&src) {
            Ok(m) if m.is_file() => m,
            Ok(_) => {
                failed += 1;
                continue;
            }
            Err(_) => {
                failed += 1;
                continue;
            }
        };
        let name = match src.file_name() {
            Some(n) => n.to_string_lossy().into_owned(),
            None => {
                failed += 1;
                continue;
            }
        };
        let ext = src
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let label = category_label(super::categories::category_of(&ext));
        let dir = desktop.join(label);
        let dst = unique_destination(&dir, &name, &claimed);
        claimed.insert(dst.to_string_lossy().to_lowercase());

        if let Some(parent) = dst.parent()
            && let Err(_e) = fs::create_dir_all(parent)
        {
            failed += 1;
            seq += 1;
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let op_id = journal.insert_op(&super::journal::NewOp {
            batch_id: &batch_id,
            seq,
            kind: "move",
            src: &src,
            dst: &dst,
            size: meta.len(),
            mtime,
        })?;
        seq += 1;
        match move_file(&src, &dst) {
            Ok(()) => {
                journal.mark_op_done(op_id)?;
                moved += 1;
            }
            Err(e) => {
                journal.mark_op_failed(op_id, &e.to_string())?;
                failed += 1;
            }
        }
    }
    journal.finish_batch(&batch_id, moved as i64)?;
    Ok(ClassifyResult {
        batch_id,
        moved,
        failed,
        skipped: 0,
    })
}

fn move_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            fs::copy(src, dst)?;
            fs::remove_file(src)?;
            Ok(())
        }
        Err(e) => Err(e),
    }
}

fn unique_destination(dir: &Path, file_name: &str, claimed: &HashSet<String>) -> PathBuf {
    let key = |p: &Path| p.to_string_lossy().to_lowercase();
    let base = dir.join(file_name);
    if !base.exists() && !claimed.contains(&key(&base)) {
        return base;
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
        let name = if ext.is_empty() {
            format!("{stem} ({n})")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        let cand = dir.join(&name);
        if !cand.exists() && !claimed.contains(&key(&cand)) {
            return cand;
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::organizer::executor;

    fn sandbox() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("deskpilot-classify-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        for (name, content) in [
            ("a.png", b"png".as_slice()),
            ("b.pdf", b"pdf".as_slice()),
            ("c.mp3", b"mp3".as_slice()),
            ("d.zip", b"zip".as_slice()),
            ("mystery.zzz", b"zzz".as_slice()),
            ("desktop.ini", b"ini".as_slice()),
        ] {
            fs::write(dir.join(name), content).unwrap();
        }
        fs::create_dir_all(dir.join("图片")).unwrap();
        fs::write(dir.join("图片").join("old.png"), b"old").unwrap();
        dir
    }

    #[test]
    fn preview_groups_files_and_counts_to_move() {
        let desktop = sandbox();
        let preview = preview_desktop(&desktop);
        assert_eq!(preview.scanned, 5, "desktop.ini ignored, folder ignored");
        // a.png -> 图片, b.pdf -> 文档, c.mp3 -> 音频, d.zip -> 压缩包; mystery -> other (not moved)
        assert_eq!(preview.to_move, 4);
        let images = preview.groups.iter().find(|g| g.id == "images").unwrap();
        assert_eq!(images.label, "图片");
        assert_eq!(images.files.len(), 1);
        let other = preview.groups.iter().find(|g| g.id == "other").unwrap();
        assert_eq!(other.to_move, 0);
        let _ = fs::remove_dir_all(desktop);
    }

    #[test]
    fn classify_moves_files_and_can_be_undone() {
        let desktop = sandbox();
        let journal = Journal::open(&desktop.join("j.db")).unwrap();
        let res = classify_desktop(&desktop, &journal, &[]).unwrap();
        assert_eq!(res.moved, 4);
        assert_eq!(res.failed, 0);
        assert!(desktop.join("图片").join("a.png").exists());
        assert!(desktop.join("文档").join("b.pdf").exists());
        assert!(desktop.join("音频").join("c.mp3").exists());
        assert!(desktop.join("压缩包").join("d.zip").exists());
        // Existing category folder content is untouched and no overwrite happens.
        assert!(desktop.join("图片").join("old.png").exists());
        assert!(desktop.join("mystery.zzz").exists());
        assert!(desktop.join("desktop.ini").exists());

        let undo = executor::undo(&journal, &res.batch_id).unwrap();
        assert_eq!(undo.restored, 4);
        assert!(desktop.join("a.png").exists());
        assert!(desktop.join("b.pdf").exists());
        assert!(desktop.join("c.mp3").exists());
        assert!(desktop.join("d.zip").exists());
        let _ = fs::remove_dir_all(desktop);
    }

    #[test]
    fn skip_paths_are_left_in_place() {
        let desktop = sandbox();
        let journal = Journal::open(&desktop.join("j.db")).unwrap();
        let skip = vec![desktop.join("a.png").to_string_lossy().into_owned()];
        let res = classify_desktop(&desktop, &journal, &skip).unwrap();
        assert_eq!(res.moved, 3);
        assert!(desktop.join("a.png").exists());
        assert!(!desktop.join("图片").join("a.png").exists());
        let _ = fs::remove_dir_all(desktop);
    }

    #[test]
    fn import_paths_moves_dropped_files_into_categories_and_undoes() {
        let desktop = sandbox();
        let other = std::env::temp_dir().join(format!("deskpilot-drop-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&other).unwrap();
        let dropped = other.join("dropped.png");
        fs::write(&dropped, b"dropped").unwrap();
        let journal = Journal::open(&desktop.join("j.db")).unwrap();
        let res = import_paths(
            &desktop,
            &[dropped.to_string_lossy().into_owned()],
            &journal,
        )
        .unwrap();
        assert_eq!(res.moved, 1);
        let moved = desktop.join("图片").join("dropped.png");
        assert!(moved.exists());
        assert!(!dropped.exists());
        let undo = executor::undo(&journal, &res.batch_id).unwrap();
        assert_eq!(undo.restored, 1);
        assert!(dropped.exists());
        let _ = fs::remove_dir_all(desktop);
        let _ = fs::remove_dir_all(other);
    }

    #[test]
    fn conflict_gets_suffix_and_never_overwrites() {
        let desktop = sandbox();
        // A file with the same name already exists in the category folder.
        fs::write(desktop.join("图片").join("a.png"), b"existing").unwrap();
        let journal = Journal::open(&desktop.join("j.db")).unwrap();
        let res = classify_desktop(&desktop, &journal, &[]).unwrap();
        assert_eq!(res.moved, 4);
        assert_eq!(
            fs::read(desktop.join("图片").join("a.png")).unwrap(),
            b"existing"
        );
        assert!(desktop.join("图片").join("a (2).png").exists());
        let _ = fs::remove_dir_all(desktop);
    }
}
