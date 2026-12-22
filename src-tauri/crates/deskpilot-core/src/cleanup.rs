//! Disk space cleanup: large-file ranking, directory sizes, duplicate detection.
//!
//! Everything here is read-only: the scan never deletes or moves anything.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Files smaller than this are ignored by the duplicate finder (they are rarely
/// worth deduplicating and the hash pass would be noisy).
const MIN_DUPLICATE_SIZE: u64 = 1024;
const MAX_DEPTH: usize = 8;
const MAX_FILES: usize = 200_000;

#[derive(Debug, thiserror::Error)]
pub enum CleanupError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("path does not exist: {0}")]
    NotFound(String),
    #[error("not a directory: {0}")]
    NotDir(String),
    #[error("invalid options: {0}")]
    Invalid(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LargeFile {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub size: u64,
    pub modified: i64,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirEntry {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub files: usize,
    /// True for a single file entry, false for a directory.
    pub is_file: bool,
    pub modified: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    pub root: String,
    pub scanned_files: usize,
    pub scanned_bytes: u64,
    pub elapsed_ms: u64,
    pub large_files: Vec<LargeFile>,
    pub top_dirs: Vec<DirEntry>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub hash: String,
    pub size: u64,
    /// One representative path used as the "keep" candidate.
    pub keep: String,
    /// Paths considered duplicates (excluding `keep`).
    pub copies: Vec<String>,
    pub wasted_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateReport {
    pub root: String,
    pub scanned_files: usize,
    pub groups: Vec<DuplicateGroup>,
    pub total_wasted: u64,
    pub elapsed_ms: u64,
}

fn to_unix(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Recursively collect files under `root` up to `MAX_FILES`, skipping
/// symlinks/reparse points to avoid cycles.
fn walk_files(root: &Path, max_depth: usize, out: &mut Vec<PathBuf>) -> bool {
    fn inner(dir: &Path, depth: usize, out: &mut Vec<PathBuf>, max_depth: usize) -> bool {
        if out.len() >= MAX_FILES {
            return false;
        }
        let rd = match fs::read_dir(dir) {
            Ok(r) => r,
            Err(_) => return true,
        };
        for entry in rd.flatten() {
            if out.len() >= MAX_FILES {
                return false;
            }
            let path = entry.path();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                if depth < max_depth && !inner(&path, depth + 1, out, max_depth) {
                    return false;
                }
            } else if ft.is_file() {
                out.push(path);
            }
        }
        true
    }
    inner(root, 0, out, max_depth)
}

/// Scan `root` for the largest files and largest top-level entries.
pub fn scan_disk(
    root: &Path,
    large_limit: usize,
    dir_limit: usize,
) -> Result<ScanReport, CleanupError> {
    if !root.exists() {
        return Err(CleanupError::NotFound(root.to_string_lossy().into_owned()));
    }
    if !root.is_dir() {
        return Err(CleanupError::NotDir(root.to_string_lossy().into_owned()));
    }
    let start = std::time::Instant::now();

    // Collect per top-level child totals while walking.
    let mut top: Vec<(PathBuf, bool, u64, usize, i64)> = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let is_file = ft.is_file();
        let (size, files, modified) = if is_file {
            let meta = entry.metadata().ok();
            (
                meta.as_ref().map(|m| m.len()).unwrap_or(0),
                1,
                meta.and_then(|m| m.modified().ok())
                    .map(to_unix)
                    .unwrap_or(0),
            )
        } else if ft.is_dir() {
            let mut files_buf = Vec::new();
            walk_files(&path, MAX_DEPTH, &mut files_buf);
            let mut size = 0u64;
            for f in &files_buf {
                if let Ok(m) = fs::metadata(f) {
                    size += m.len();
                }
            }
            (size, files_buf.len(), 0)
        } else {
            continue;
        };
        top.push((path, is_file, size, files, modified));
    }

    let mut all_files = Vec::new();
    walk_files(root, MAX_DEPTH, &mut all_files);
    let truncated = all_files.len() >= MAX_FILES;

    let mut scanned_bytes = 0u64;
    let mut metas: Vec<(PathBuf, u64, i64)> = Vec::with_capacity(all_files.len());
    for f in &all_files {
        if let Ok(m) = fs::metadata(f) {
            scanned_bytes += m.len();
            let modified = m.modified().ok().map(to_unix).unwrap_or(0);
            metas.push((f.clone(), m.len(), modified));
        }
    }

    metas.sort_by_key(|(_, size, _)| std::cmp::Reverse(*size));
    let large_files = metas
        .iter()
        .take(large_limit)
        .map(|(p, size, modified)| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let ext = ext_of(p);
            LargeFile {
                path: p.to_string_lossy().into_owned(),
                name,
                ext: ext.clone(),
                size: *size,
                modified: *modified,
                category: crate::organizer::category_of(&ext).to_string(),
            }
        })
        .collect();

    top.sort_by_key(|(_, _, size, _, _)| std::cmp::Reverse(*size));
    let top_dirs = top
        .iter()
        .take(dir_limit)
        .map(|(p, is_file, size, files, modified)| DirEntry {
            path: p.to_string_lossy().into_owned(),
            name: p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size: *size,
            files: *files,
            is_file: *is_file,
            modified: *modified,
        })
        .collect();

    Ok(ScanReport {
        root: root.to_string_lossy().into_owned(),
        scanned_files: metas.len(),
        scanned_bytes,
        elapsed_ms: start.elapsed().as_millis() as u64,
        large_files,
        top_dirs,
        truncated,
    })
}

/// Find duplicate files under `root`: group by size first, then hash only
/// candidates with the same size (SHA-256 over the full content).
pub fn find_duplicates(root: &Path) -> Result<DuplicateReport, CleanupError> {
    if !root.exists() {
        return Err(CleanupError::NotFound(root.to_string_lossy().into_owned()));
    }
    if !root.is_dir() {
        return Err(CleanupError::NotDir(root.to_string_lossy().into_owned()));
    }
    let start = std::time::Instant::now();

    let mut files = Vec::new();
    walk_files(root, MAX_DEPTH, &mut files);

    // Stage 1: group by size.
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for f in &files {
        if let Ok(m) = fs::metadata(f)
            && m.is_file()
            && m.len() >= MIN_DUPLICATE_SIZE
        {
            by_size.entry(m.len()).or_default().push(f.clone());
        }
    }

    // Stage 2: hash files whose size occurs more than once.
    let mut by_hash: HashMap<(u64, String), Vec<PathBuf>> = HashMap::new();
    for (size, group) in by_size.into_iter().filter(|(_, v)| v.len() > 1) {
        for path in group {
            if let Ok(hash) = sha256_file(&path) {
                by_hash.entry((size, hash)).or_default().push(path);
            }
        }
    }

    let mut groups: Vec<DuplicateGroup> = by_hash
        .into_iter()
        .filter(|(_, paths)| paths.len() > 1)
        .map(|((size, hash), mut paths)| {
            paths.sort();
            let keep = paths.remove(0);
            let wasted = size * paths.len() as u64;
            DuplicateGroup {
                hash,
                size,
                keep: keep.to_string_lossy().into_owned(),
                copies: paths
                    .into_iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
                wasted_bytes: wasted,
            }
        })
        .collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.wasted_bytes));
    let total_wasted = groups.iter().map(|g| g.wasted_bytes).sum();

    Ok(DuplicateReport {
        root: root.to_string_lossy().into_owned(),
        scanned_files: files.len(),
        groups,
        total_wasted,
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    let file = fs::File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrashResult {
    pub batch_id: String,
    pub moved: usize,
    pub failed: usize,
    pub freed_bytes: u64,
    pub errors: Vec<String>,
}

/// Move the given files into the quarantine folder (`<quarantine>/<batch_id>/`),
/// journaling each move so it can be restored via `organizer::executor::undo`.
///
/// This never deletes anything: files are only moved, and the journal keeps
/// the original path so undo can put them back.
pub fn trash_files(
    paths: &[String],
    journal: &crate::organizer::Journal,
    quarantine_root: &Path,
) -> Result<TrashResult, crate::organizer::OrganizerError> {
    use crate::organizer::journal::NewOp;
    let batch_id = uuid::Uuid::new_v4().to_string();
    let first_dir = paths
        .first()
        .and_then(|p| Path::new(p).parent())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    journal.create_batch(&batch_id, &first_dir, paths.len(), now_unix())?;

    let mut moved = 0usize;
    let mut failed = 0usize;
    let mut freed = 0u64;
    let mut errors = Vec::new();
    let mut seq = 0i64;
    let qdir = quarantine_root.join(&batch_id);
    let _ = fs::create_dir_all(&qdir);

    for p in paths {
        let src = PathBuf::from(p);
        let meta = match fs::metadata(&src) {
            Ok(m) if m.is_file() => m,
            Ok(_) => {
                failed += 1;
                errors.push(format!("不是普通文件: {p}"));
                continue;
            }
            Err(e) => {
                failed += 1;
                errors.push(format!("无法读取: {p} ({e})"));
                continue;
            }
        };
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into());
        let mut dst = qdir.join(&name);
        if dst.exists() {
            let stem = src
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.clone());
            let ext = src
                .extension()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            for n in 2..10_000 {
                let cand = qdir.join(if ext.is_empty() {
                    format!("{stem} ({n})")
                } else {
                    format!("{stem} ({n}).{ext}")
                });
                if !cand.exists() {
                    dst = cand;
                    break;
                }
            }
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let op_id = journal.insert_op(&NewOp {
            batch_id: &batch_id,
            seq,
            kind: "trash",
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
                freed += meta.len();
            }
            Err(e) => {
                let msg = format!("{e}");
                journal.mark_op_failed(op_id, &msg)?;
                failed += 1;
                errors.push(format!("移动失败: {p} ({msg})"));
            }
        }
    }
    journal.finish_batch(&batch_id, moved as i64)?;
    Ok(TrashResult {
        batch_id,
        moved,
        failed,
        freed_bytes: freed,
        errors,
    })
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Reveal a path in Explorer / Finder / file manager.
pub fn reveal_in_dir(path: &Path) -> Result<(), CleanupError> {
    let target = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.to_path_buf())
    };
    if !target.exists() {
        return Err(CleanupError::NotFound(
            target.to_string_lossy().into_owned(),
        ));
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path.to_string_lossy()))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(&target).spawn();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn sandbox() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("deskpilot-clean-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut f = fs::File::create(path).unwrap();
        f.write_all(bytes).unwrap();
    }

    #[test]
    fn scan_finds_large_files_and_top_dirs() {
        let root = sandbox();
        write(&root.join("small.txt"), b"hi");
        write(&root.join("dirA/big.bin"), &vec![1u8; 50_000]);
        write(&root.join("dirA/mid.bin"), &vec![2u8; 20_000]);
        write(&root.join("dirB/tiny.txt"), b"x");
        write(&root.join("loose.zip"), &vec![3u8; 80_000]);

        let report = scan_disk(&root, 3, 10).unwrap();
        assert_eq!(report.scanned_files, 5);
        assert_eq!(report.large_files.len(), 3);
        assert_eq!(report.large_files[0].size, 80_000);
        assert!(report.large_files[0].path.ends_with("loose.zip"));
        // top dirs: loose.zip (file) 80000, dirA 70000, dirB 1, small.txt 2
        assert!(
            report
                .top_dirs
                .iter()
                .any(|d| d.name == "dirA" && d.size == 70_000 && !d.is_file)
        );
        assert!(
            report
                .top_dirs
                .iter()
                .any(|d| d.name == "loose.zip" && d.is_file)
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn scan_reports_missing_and_non_dir() {
        let root = sandbox();
        let missing = root.join("nope");
        assert!(matches!(
            scan_disk(&missing, 10, 10),
            Err(CleanupError::NotFound(_))
        ));
        let file = root.join("f.txt");
        write(&file, b"x");
        assert!(matches!(
            scan_disk(&file, 10, 10),
            Err(CleanupError::NotDir(_))
        ));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn duplicates_grouped_by_size_and_hash() {
        let root = sandbox();
        let payload: Vec<u8> = (0..5000u32).map(|i| (i * 31 % 251) as u8).collect();
        write(&root.join("a/x.bin"), &payload);
        write(&root.join("b/y.bin"), &payload);
        write(&root.join("c/z.bin"), &payload);
        // Same size, different content -> not a duplicate.
        let mut other = payload.clone();
        other[0] ^= 0xFF;
        write(&root.join("d/other.bin"), &other);
        write(&root.join("tiny1.txt"), b"tiny");
        write(&root.join("tiny2.txt"), b"tiny");

        let report = find_duplicates(&root).unwrap();
        assert_eq!(report.groups.len(), 1, "only the three identical files");
        let g = &report.groups[0];
        assert_eq!(g.size, 5000);
        assert_eq!(g.copies.len(), 2);
        assert_eq!(g.wasted_bytes, 10_000);
        assert_eq!(report.total_wasted, 10_000);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn duplicate_scan_skips_small_files() {
        let root = sandbox();
        write(&root.join("a.txt"), b"tiny");
        write(&root.join("b.txt"), b"tiny");
        let report = find_duplicates(&root).unwrap();
        assert!(report.groups.is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn sha256_matches_known_vector() {
        let root = sandbox();
        let f = root.join("hello.txt");
        write(&f, b"abc");
        let h = sha256_file(&f).unwrap();
        assert_eq!(
            h,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = fs::remove_dir_all(root);
    }
}
