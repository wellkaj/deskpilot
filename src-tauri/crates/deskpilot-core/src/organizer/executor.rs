//! Plan execution and undo.
//!
//! Invariant: every operation is written to the journal as `pending` *before*
//! the filesystem is touched, and marked `done` right after. Undo walks the
//! operations in reverse order and refuses to overwrite existing files or
//! restore files that changed since they were moved.

use super::journal::{Journal, JournalError, OpRecord};
use super::planner::{OrganizerPlan, PlanKind};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, thiserror::Error)]
pub enum OrganizerError {
    #[error("journal error: {0}")]
    Journal(#[from] JournalError),
    #[error("batch not found: {0}")]
    BatchNotFound(String),
    #[error("batch {0} is not in a state that can be undone (status: {1})")]
    BatchNotUndoable(String, String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpResult {
    pub seq: usize,
    pub src: String,
    pub dst: String,
    pub kind: String,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchResult {
    pub batch_id: String,
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub ops: Vec<OpResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoResult {
    pub batch_id: String,
    pub restored: usize,
    pub skipped: Vec<UndoSkip>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoSkip {
    pub src: String,
    pub dst: String,
    pub reason: String,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn file_mtime_unix(p: &Path) -> Option<i64> {
    fs::metadata(p)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs() as i64)
}

fn file_size(p: &Path) -> Option<u64> {
    fs::metadata(p).ok().map(|m| m.len())
}

/// Move a file, falling back to copy+remove across volumes.
fn move_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(e) => {
            // Cross-device moves (and some sharing violations) fail on rename.
            if e.kind() == std::io::ErrorKind::CrossesDevices {
                if let Some(parent) = dst.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(src, dst)?;
                fs::remove_file(src)?;
                Ok(())
            } else {
                Err(e)
            }
        }
    }
}

/// Execute a dry-run plan. Each row's `dst` is used as-is, except that
/// `Trash` rows are redirected into `<quarantine>/<batch_id>/<file_name>` so
/// every batch has its own quarantine folder.
pub fn execute(
    plan: &OrganizerPlan,
    journal: &Journal,
    quarantine_root: &Path,
) -> Result<BatchResult, OrganizerError> {
    let batch_id = uuid::Uuid::new_v4().to_string();
    let desktop = Path::new(&plan.desktop);
    journal.create_batch(&batch_id, desktop, plan.rows.len(), now_unix())?;

    let mut ops_out = Vec::with_capacity(plan.rows.len());
    let mut succeeded = 0usize;

    for row in &plan.rows {
        let src = PathBuf::from(&row.src);
        let dst = if row.kind == PlanKind::Trash {
            quarantine_root.join(&batch_id).join(
                src.file_name()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("file")),
            )
        } else {
            PathBuf::from(&row.dst)
        };

        // Read actual metadata for the journal (undo compares against this).
        let (size, mtime) = match (file_size(&src), file_mtime_unix(&src)) {
            (Some(s), Some(m)) => (s, m),
            _ => {
                ops_out.push(OpResult {
                    seq: row.seq,
                    src: row.src.clone(),
                    dst: dst.to_string_lossy().into_owned(),
                    kind: row.kind.as_str().into(),
                    status: "failed".into(),
                    error: Some("源文件不存在或无法读取".into()),
                });
                continue;
            }
        };

        // Final conflict check right before moving.
        let mut final_dst = dst;
        if final_dst.exists() {
            if let Some(uniq) = unique_destination(&final_dst) {
                final_dst = uniq;
            } else {
                ops_out.push(OpResult {
                    seq: row.seq,
                    src: row.src.clone(),
                    dst: final_dst.to_string_lossy().into_owned(),
                    kind: row.kind.as_str().into(),
                    status: "failed".into(),
                    error: Some("目标文件已存在".into()),
                });
                continue;
            }
        }

        if let Some(parent) = final_dst.parent()
            && let Err(e) = fs::create_dir_all(parent)
        {
            ops_out.push(OpResult {
                seq: row.seq,
                src: row.src.clone(),
                dst: final_dst.to_string_lossy().into_owned(),
                kind: row.kind.as_str().into(),
                status: "failed".into(),
                error: Some(format!("创建目录失败: {e}")),
            });
            continue;
        }

        // 1) journal first, 2) move, 3) mark done.
        let op_id = journal.insert_op(&super::journal::NewOp {
            batch_id: &batch_id,
            seq: row.seq as i64,
            kind: row.kind.as_str(),
            src: &src,
            dst: &final_dst,
            size,
            mtime,
        })?;

        match move_file(&src, &final_dst) {
            Ok(()) => {
                journal.mark_op_done(op_id)?;
                succeeded += 1;
                ops_out.push(OpResult {
                    seq: row.seq,
                    src: row.src.clone(),
                    dst: final_dst.to_string_lossy().into_owned(),
                    kind: row.kind.as_str().into(),
                    status: "done".into(),
                    error: None,
                });
            }
            Err(e) => {
                let msg = format!("移动失败: {e}");
                journal.mark_op_failed(op_id, &msg)?;
                ops_out.push(OpResult {
                    seq: row.seq,
                    src: row.src.clone(),
                    dst: final_dst.to_string_lossy().into_owned(),
                    kind: row.kind.as_str().into(),
                    status: "failed".into(),
                    error: Some(msg),
                });
            }
        }
    }

    journal.finish_batch(&batch_id, succeeded as i64)?;
    Ok(BatchResult {
        batch_id,
        total: plan.rows.len(),
        succeeded,
        failed: plan.rows.len() - succeeded,
        ops: ops_out,
    })
}

fn unique_destination(dst: &Path) -> Option<PathBuf> {
    let dir = dst.parent()?;
    let name = dst.file_name()?.to_string_lossy().into_owned();
    let p = Path::new(&name);
    let stem = p.file_stem()?.to_string_lossy().into_owned();
    let ext = p.extension().map(|s| s.to_string_lossy().into_owned());
    for n in 2..10_000 {
        let candidate = match &ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        let cand = dir.join(candidate);
        if !cand.exists() {
            return Some(cand);
        }
    }
    None
}

/// Undo a completed (or interrupted) batch.
///
/// * Completed ops are restored in reverse order when their destination is
///   unchanged (same size and mtime as recorded) and the original path is free.
/// * `pending` ops from an interrupted batch are rolled back if the file
///   already reached the destination.
pub fn undo(journal: &Journal, batch_id: &str) -> Result<UndoResult, OrganizerError> {
    let batch = journal
        .get_batch(batch_id)?
        .ok_or_else(|| OrganizerError::BatchNotFound(batch_id.to_string()))?;
    if batch.status == "undone" {
        return Err(OrganizerError::BatchNotUndoable(
            batch_id.to_string(),
            batch.status.clone(),
        ));
    }

    let ops = journal.list_ops(batch_id)?;
    let mut restored = 0usize;
    let mut skipped = Vec::new();

    for op in ops.iter().rev() {
        let status = op.status.as_str();
        if status != "done" && status != "pending" {
            continue;
        }
        if let Some(reason) = undo_one(journal, op)? {
            skipped.push(UndoSkip {
                src: op.src.clone(),
                dst: op.dst.clone(),
                reason,
            });
        } else {
            restored += 1;
        }
    }

    journal.mark_batch_undone(batch_id, now_unix())?;
    Ok(UndoResult {
        batch_id: batch_id.to_string(),
        restored,
        skipped,
    })
}

/// Returns `Ok(None)` when restored, `Ok(Some(reason))` when skipped.
fn undo_one(journal: &Journal, op: &OpRecord) -> Result<Option<String>, OrganizerError> {
    let src = PathBuf::from(&op.src);
    let dst = PathBuf::from(&op.dst);

    if op.status == "pending" {
        // Interrupted batch: the op never completed. If the source is still
        // there, nothing to do; if it reached the destination, put it back.
        if src.exists() {
            journal.mark_op_undone(op.id)?;
            return Ok(None);
        }
        if !dst.exists() {
            return Ok(Some("源文件和目标文件都不存在".into()));
        }
    } else {
        if !dst.exists() {
            return Ok(Some("目标文件已不存在（可能被移动或删除）".into()));
        }
        // Refuse to restore a file that changed after the move.
        let size_now = file_size(&dst).unwrap_or(u64::MAX);
        let mtime_now = file_mtime_unix(&dst).unwrap_or(i64::MIN);
        if size_now != op.size as u64 || mtime_now != op.mtime {
            return Ok(Some("目标文件在整理后被修改过".into()));
        }
        if src.exists() {
            return Ok(Some("原位置已有同名文件，拒绝覆盖".into()));
        }
    }

    if let Some(parent) = src.parent() {
        fs::create_dir_all(parent)?;
    }
    match move_file(&dst, &src) {
        Ok(()) => {
            journal.mark_op_undone(op.id)?;
            Ok(None)
        }
        Err(e) => Ok(Some(format!("恢复失败: {e}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::organizer::planner::plan;
    use crate::organizer::rules::default_rules;

    struct Fixture {
        root: PathBuf,
        desktop: PathBuf,
        trash: PathBuf,
        journal: Journal,
    }

    fn fixture() -> Fixture {
        let root = std::env::temp_dir().join(format!("deskpilot-exec-{}", uuid::Uuid::new_v4()));
        let desktop = root.join("Desktop");
        let trash = root.join("Trash");
        fs::create_dir_all(&desktop).unwrap();
        fs::create_dir_all(&trash).unwrap();
        let journal = Journal::open(&root.join("journal.db")).unwrap();
        fs::write(desktop.join("a.png"), b"png-bytes").unwrap();
        fs::write(desktop.join("b.pdf"), b"pdf-bytes").unwrap();
        fs::write(desktop.join("c.txt"), b"txt-bytes").unwrap();
        Fixture {
            root,
            desktop,
            trash,
            journal,
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn execute_applies_plan_and_undo_restores_in_reverse() {
        let fx = fixture();
        let rules = default_rules();
        let p = plan(&fx.desktop, &rules, &fx.trash).unwrap();
        assert_eq!(p.rows.len(), 3);

        let result = execute(&p, &fx.journal, &fx.trash).unwrap();
        assert_eq!(result.succeeded, 3, "ops: {:?}", result.ops);
        assert_eq!(result.failed, 0);
        assert!(fx.desktop.join("图片").join("a.png").exists());
        assert!(fx.desktop.join("文档").join("b.pdf").exists());
        assert!(fx.desktop.join("文档").join("c.txt").exists());
        assert!(!fx.desktop.join("a.png").exists());

        let undo_res = undo(&fx.journal, &result.batch_id).unwrap();
        assert_eq!(undo_res.restored, 3);
        assert!(undo_res.skipped.is_empty());
        assert!(fx.desktop.join("a.png").exists());
        assert!(fx.desktop.join("b.pdf").exists());
        assert!(fx.desktop.join("c.txt").exists());
        assert!(!fx.desktop.join("图片").join("a.png").exists());

        // Second undo is refused.
        assert!(matches!(
            undo(&fx.journal, &result.batch_id),
            Err(OrganizerError::BatchNotUndoable(_, _))
        ));
    }

    #[test]
    fn undo_skips_modified_file() {
        let fx = fixture();
        let rules = default_rules();
        let p = plan(&fx.desktop, &rules, &fx.trash).unwrap();
        let result = execute(&p, &fx.journal, &fx.trash).unwrap();
        assert_eq!(result.succeeded, 3);

        // Modify one moved file after the fact (different size, bump mtime).
        let moved = fx.desktop.join("图片").join("a.png");
        fs::write(&moved, b"changed-content-that-is-longer").unwrap();
        let future = SystemTime::now() + std::time::Duration::from_secs(30);
        fs::File::options()
            .write(true)
            .open(&moved)
            .unwrap()
            .set_modified(future)
            .unwrap();

        let undo_res = undo(&fx.journal, &result.batch_id).unwrap();
        assert_eq!(undo_res.restored, 2);
        assert_eq!(undo_res.skipped.len(), 1);
        assert!(undo_res.skipped[0].reason.contains("修改"));
        assert!(moved.exists(), "modified file must stay where it is");
        assert!(fx.desktop.join("b.pdf").exists());
    }

    #[test]
    fn trash_goes_to_per_batch_quarantine_and_can_be_restored() {
        let fx = fixture();
        use crate::organizer::rules::{Action, Condition, Field, Op, Rule};
        let mut rule = Rule::new("trash-txt", "清理 txt", 1);
        rule.conditions.push(Condition {
            field: Field::Extension,
            op: Op::In,
            value: serde_json::json!(["txt"]),
        });
        rule.actions = vec![Action::Trash];
        let p = plan(&fx.desktop, &[rule], &fx.trash).unwrap();
        assert_eq!(p.rows.len(), 1);

        let result = execute(&p, &fx.journal, &fx.trash).unwrap();
        assert_eq!(result.succeeded, 1);
        let quarantined = fx.trash.join(&result.batch_id).join("c.txt");
        assert!(quarantined.exists());
        assert!(!fx.desktop.join("c.txt").exists());

        let undo_res = undo(&fx.journal, &result.batch_id).unwrap();
        assert_eq!(undo_res.restored, 1);
        assert!(fx.desktop.join("c.txt").exists());
        assert!(!quarantined.exists());
    }

    #[test]
    fn unfinished_batch_is_detected_and_rolled_back() {
        let fx = fixture();
        // Simulate a crash: batch running, one op pending whose file was moved.
        fx.journal
            .create_batch("crash-1", &fx.desktop, 2, now_unix())
            .unwrap();
        let moved_dir = fx.desktop.join("图片");
        fs::create_dir_all(&moved_dir).unwrap();
        let src = fx.desktop.join("a.png");
        let dst = moved_dir.join("a.png");
        let mtime = file_mtime_unix(&src).unwrap();
        let op = fx
            .journal
            .insert_op(&super::super::journal::NewOp {
                batch_id: "crash-1",
                seq: 0,
                kind: "move",
                src: &src,
                dst: &dst,
                size: 9,
                mtime,
            })
            .unwrap();
        fs::rename(&src, &dst).unwrap();
        // Note: mark_op_done was never called (simulated crash).
        let _ = op;

        let unfinished = fx.journal.unfinished_batches().unwrap();
        assert_eq!(unfinished.len(), 1);

        let undo_res = undo(&fx.journal, "crash-1").unwrap();
        assert_eq!(undo_res.restored, 1);
        assert!(fx.desktop.join("a.png").exists());
        assert!(!dst.exists());
    }

    #[test]
    fn undo_refuses_to_overwrite_recreated_source() {
        let fx = fixture();
        let rules = default_rules();
        let p = plan(&fx.desktop, &rules, &fx.trash).unwrap();
        let result = execute(&p, &fx.journal, &fx.trash).unwrap();
        // User creates a new file with the same name at the original spot.
        fs::write(fx.desktop.join("a.png"), b"new file").unwrap();

        let undo_res = undo(&fx.journal, &result.batch_id).unwrap();
        assert_eq!(undo_res.skipped.len(), 1);
        assert!(undo_res.skipped[0].reason.contains("拒绝覆盖"));
        assert_eq!(fs::read(fx.desktop.join("a.png")).unwrap(), b"new file");
        assert!(fx.desktop.join("图片").join("a.png").exists());
    }
}
