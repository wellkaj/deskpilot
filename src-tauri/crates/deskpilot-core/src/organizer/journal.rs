//! SQLite journal for organizer batches and operations.
//!
//! Every file operation is written here as `pending` *before* touching the
//! filesystem and marked `done` afterwards, so an interrupted batch can be
//! detected and undone on the next launch.

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Batch {
    pub id: String,
    pub created_at: i64,
    /// `running` | `done` | `undone`
    pub status: String,
    pub desktop: String,
    pub total: i64,
    pub done: i64,
    pub undone_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpRecord {
    pub id: i64,
    pub batch_id: String,
    pub seq: i64,
    /// `move` | `rename` | `trash`
    pub kind: String,
    pub src: String,
    pub dst: String,
    pub size: i64,
    pub mtime: i64,
    /// `pending` | `done` | `failed` | `undone`
    pub status: String,
    pub error: Option<String>,
}

pub struct Journal {
    conn: Connection,
}

/// Parameters for [`Journal::insert_op`].
pub struct NewOp<'a> {
    pub batch_id: &'a str,
    pub seq: i64,
    pub kind: &'a str,
    pub src: &'a Path,
    pub dst: &'a Path,
    pub size: u64,
    pub mtime: i64,
}

impl Journal {
    pub fn open(path: &Path) -> Result<Self, JournalError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS batches(
               id TEXT PRIMARY KEY,
               created_at INTEGER NOT NULL,
               status TEXT NOT NULL,
               desktop TEXT NOT NULL,
               total INTEGER NOT NULL DEFAULT 0,
               done INTEGER NOT NULL DEFAULT 0,
               undone_at INTEGER
             );
             CREATE TABLE IF NOT EXISTS ops(
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               batch_id TEXT NOT NULL,
               seq INTEGER NOT NULL,
               kind TEXT NOT NULL,
               src TEXT NOT NULL,
               dst TEXT NOT NULL,
               size INTEGER NOT NULL,
               mtime INTEGER NOT NULL,
               status TEXT NOT NULL,
               error TEXT
             );
             CREATE INDEX IF NOT EXISTS idx_ops_batch ON ops(batch_id);",
        )?;
        Ok(Self { conn })
    }

    pub fn create_batch(
        &self,
        id: &str,
        desktop: &Path,
        total: usize,
        created_at: i64,
    ) -> Result<(), JournalError> {
        self.conn.execute(
            "INSERT INTO batches(id, created_at, status, desktop, total, done) VALUES (?1, ?2, 'running', ?3, ?4, 0)",
            params![id, created_at, desktop.to_string_lossy(), total as i64],
        )?;
        Ok(())
    }

    /// Insert a pending operation. Returns the row id.
    pub fn insert_op(&self, op: &NewOp<'_>) -> Result<i64, JournalError> {
        self.conn.execute(
            "INSERT INTO ops(batch_id, seq, kind, src, dst, size, mtime, status) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending')",
            params![
                op.batch_id,
                op.seq,
                op.kind,
                op.src.to_string_lossy(),
                op.dst.to_string_lossy(),
                op.size as i64,
                op.mtime
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn mark_op_done(&self, op_id: i64) -> Result<(), JournalError> {
        self.conn.execute(
            "UPDATE ops SET status = 'done' WHERE id = ?1",
            params![op_id],
        )?;
        Ok(())
    }

    pub fn mark_op_failed(&self, op_id: i64, error: &str) -> Result<(), JournalError> {
        self.conn.execute(
            "UPDATE ops SET status = 'failed', error = ?2 WHERE id = ?1",
            params![op_id, error],
        )?;
        Ok(())
    }

    pub fn mark_op_undone(&self, op_id: i64) -> Result<(), JournalError> {
        self.conn.execute(
            "UPDATE ops SET status = 'undone' WHERE id = ?1",
            params![op_id],
        )?;
        Ok(())
    }

    pub fn finish_batch(&self, id: &str, done: i64) -> Result<(), JournalError> {
        self.conn.execute(
            "UPDATE batches SET status = 'done', done = ?2 WHERE id = ?1",
            params![id, done],
        )?;
        Ok(())
    }

    pub fn mark_batch_undone(&self, id: &str, undone_at: i64) -> Result<(), JournalError> {
        self.conn.execute(
            "UPDATE batches SET status = 'undone', undone_at = ?2 WHERE id = ?1",
            params![id, undone_at],
        )?;
        Ok(())
    }

    pub fn get_batch(&self, id: &str) -> Result<Option<Batch>, JournalError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, created_at, status, desktop, total, done, undone_at FROM batches WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map(params![id], row_to_batch)?;
        Ok(rows.next().transpose()?)
    }

    /// Most recent batches first.
    pub fn list_batches(&self, limit: usize) -> Result<Vec<Batch>, JournalError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, created_at, status, desktop, total, done, undone_at FROM batches ORDER BY created_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], row_to_batch)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn list_ops(&self, batch_id: &str) -> Result<Vec<OpRecord>, JournalError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, batch_id, seq, kind, src, dst, size, mtime, status, error FROM ops WHERE batch_id = ?1 ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![batch_id], row_to_op)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Batches left in `running` state (the app was interrupted mid-batch).
    pub fn unfinished_batches(&self) -> Result<Vec<Batch>, JournalError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, created_at, status, desktop, total, done, undone_at FROM batches WHERE status = 'running' ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_batch)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }
}

fn row_to_batch(row: &rusqlite::Row<'_>) -> rusqlite::Result<Batch> {
    Ok(Batch {
        id: row.get(0)?,
        created_at: row.get(1)?,
        status: row.get(2)?,
        desktop: row.get(3)?,
        total: row.get(4)?,
        done: row.get(5)?,
        undone_at: row.get(6)?,
    })
}

fn row_to_op(row: &rusqlite::Row<'_>) -> rusqlite::Result<OpRecord> {
    Ok(OpRecord {
        id: row.get(0)?,
        batch_id: row.get(1)?,
        seq: row.get(2)?,
        kind: row.get(3)?,
        src: row.get(4)?,
        dst: row.get(5)?,
        size: row.get(6)?,
        mtime: row.get(7)?,
        status: row.get(8)?,
        error: row.get(9)?,
    })
}

pub fn path_from_str(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_db() -> (std::path::PathBuf, Journal) {
        let dir =
            std::env::temp_dir().join(format!("deskpilot-journal-test-{}", uuid::Uuid::new_v4()));
        let db = dir.join("journal.db");
        let j = Journal::open(&db).unwrap();
        (dir, j)
    }

    #[test]
    fn batch_and_ops_roundtrip() {
        let (dir, j) = tmp_db();
        j.create_batch("b1", Path::new("C:/Users/me/Desktop"), 1, 100)
            .unwrap();
        let op = j
            .insert_op(&NewOp {
                batch_id: "b1",
                seq: 0,
                kind: "move",
                src: Path::new("C:/d/a.txt"),
                dst: Path::new("C:/d/文档/a.txt"),
                size: 5,
                mtime: 123,
            })
            .unwrap();
        j.mark_op_done(op).unwrap();
        j.finish_batch("b1", 1).unwrap();

        let b = j.get_batch("b1").unwrap().unwrap();
        assert_eq!(b.status, "done");
        assert_eq!(b.done, 1);
        let ops = j.list_ops("b1").unwrap();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].status, "done");
        assert!(j.list_batches(10).unwrap().len() == 1);
        assert!(j.unfinished_batches().unwrap().is_empty());
        drop(j);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn running_batch_is_reported_as_unfinished() {
        let (dir, j) = tmp_db();
        j.create_batch("b2", Path::new("C:/d"), 3, 200).unwrap();
        let u = j.unfinished_batches().unwrap();
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].id, "b2");
        drop(j);
        let _ = std::fs::remove_dir_all(dir);
    }
}
