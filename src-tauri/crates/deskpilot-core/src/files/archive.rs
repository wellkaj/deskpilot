//! ZIP compression and extraction with Zip-Slip protection.

use super::FileToolError;
use super::size::parse_size;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZipCompressOptions {
    /// 0 = store, 1-9 = deflate level.
    pub level: u8,
    /// Optional target size; when set, level is tried first and the archive is
    /// split into volumes of about this size when it cannot fit.
    pub target_bytes: Option<serde_json::Value>,
    pub output_dir: Option<String>,
}

impl Default for ZipCompressOptions {
    fn default() -> Self {
        Self {
            level: 6,
            target_bytes: None,
            output_dir: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZipResult {
    pub src: String,
    pub dst: String,
    pub src_bytes: u64,
    pub dst_bytes: u64,
    pub entries: usize,
    pub volumes: Vec<String>,
    pub note: Option<String>,
}

/// Compress one file or directory into a `.zip` archive.
pub fn zip_compress(src: &Path, opts: &ZipCompressOptions) -> Result<ZipResult, FileToolError> {
    let meta = fs::metadata(src)?;
    let base_dir = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".into());
    let out_dir = opts
        .output_dir
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| base_dir.to_path_buf());
    fs::create_dir_all(&out_dir)?;

    let target = match &opts.target_bytes {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Number(n)) => n.as_u64().filter(|v| *v > 0),
        Some(serde_json::Value::String(s)) if s.trim().is_empty() => None,
        Some(serde_json::Value::String(s)) => Some(
            parse_size(s)
                .ok_or_else(|| FileToolError::InvalidTarget(format!("无法解析目标大小: {s}")))?,
        ),
        Some(_) => return Err(FileToolError::InvalidTarget("目标大小格式错误".into())),
    };

    let dst = unique_path(&out_dir, &format!("{stem}.zip"));
    let file = File::create(&dst)?;
    let mut zip = zip::ZipWriter::new(file);
    let level = opts.level.clamp(0, 9);
    let method = if level == 0 {
        zip::CompressionMethod::Stored
    } else {
        zip::CompressionMethod::Deflated
    };
    let zopts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
        .compression_method(method)
        .compression_level(Some(level as i64));

    let entries = if meta.is_dir() {
        add_dir_to_zip(&mut zip, src, &stem, zopts)?
    } else {
        add_file_to_zip(
            &mut zip,
            src,
            &format!(
                "{stem}.{}",
                src.extension().and_then(|e| e.to_str()).unwrap_or("")
            ),
            zopts,
        )?;
        1
    };
    zip.finish()
        .map_err(|e| FileToolError::Encode(e.to_string()))?;

    let dst_bytes = fs::metadata(&dst)?.len();
    let src_bytes = if meta.is_dir() {
        dir_size(src)?
    } else {
        meta.len()
    };

    // If the archive is still over the target, split it into volumes of the
    // requested size (simple byte split; each volume can be re-joined by hand).
    let mut volumes = Vec::new();
    let mut note = None;
    if let Some(limit) = target
        && dst_bytes > limit
    {
        volumes = split_file(&dst, &out_dir, &stem, limit)?;
        note = Some(format!(
            "压缩后仍超过目标大小，已拆分为 {} 个分卷（每卷 ≤ {} 字节）",
            volumes.len(),
            limit
        ));
    }

    Ok(ZipResult {
        src: src.to_string_lossy().into_owned(),
        dst: dst.to_string_lossy().into_owned(),
        src_bytes,
        dst_bytes,
        entries,
        volumes,
        note,
    })
}

fn add_file_to_zip<W: Write + io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    path: &Path,
    archive_name: &str,
    opts: zip::write::SimpleFileOptions,
) -> Result<(), FileToolError> {
    zip.start_file(archive_name, opts)
        .map_err(|e| FileToolError::Encode(e.to_string()))?;
    let mut f = File::open(path)?;
    io::copy(&mut f, zip).map_err(|e| FileToolError::Encode(e.to_string()))?;
    Ok(())
}

fn add_dir_to_zip<W: Write + io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    dir: &Path,
    prefix: &str,
    opts: zip::write::SimpleFileOptions,
) -> Result<usize, FileToolError> {
    let mut count = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let archive_name = format!("{prefix}/{name}");
        if path.is_dir() {
            zip.add_directory(format!("{archive_name}/"), opts)
                .map_err(|e| FileToolError::Encode(e.to_string()))?;
            count += add_dir_to_zip(zip, &path, &archive_name, opts)?;
        } else {
            add_file_to_zip(zip, &path, &archive_name, opts)?;
            count += 1;
        }
    }
    Ok(count)
}

fn dir_size(dir: &Path) -> io::Result<u64> {
    let mut total = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if meta.is_dir() {
            total += dir_size(&entry.path())?;
        } else {
            total += meta.len();
        }
    }
    Ok(total)
}

/// Byte-split a file into volumes named `<stem>.z01`, `<stem>.z02`, ... and a
/// final `<stem>.zip` part, keeping each file ≤ `limit` bytes.
fn split_file(
    src: &Path,
    out_dir: &Path,
    stem: &str,
    limit: u64,
) -> Result<Vec<String>, FileToolError> {
    let mut input = File::open(src)?;
    let mut volumes = Vec::new();
    let mut index = 1;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let part_name = format!("{stem}.part{index:03}");
        let part_path = unique_path(out_dir, &part_name);
        let mut out = File::create(&part_path)?;
        let mut written = 0u64;
        let mut eof = false;
        while written < limit {
            let want = ((limit - written).min(buf.len() as u64)) as usize;
            let n = input.read(&mut buf[..want])?;
            if n == 0 {
                eof = true;
                break;
            }
            out.write_all(&buf[..n])?;
            written += n as u64;
        }
        drop(out);
        if written == 0 {
            let _ = fs::remove_file(&part_path);
            break;
        }
        volumes.push(part_path.to_string_lossy().into_owned());
        if eof {
            break;
        }
        index += 1;
    }
    // Remove the monolithic archive since it was split.
    let _ = fs::remove_file(src);
    Ok(volumes)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZipExtractResult {
    pub src: String,
    pub dst_dir: String,
    pub files: usize,
    pub bytes: u64,
}

/// Extract a zip archive into `dst_dir` (created if missing), rejecting any
/// entry whose path escapes `dst_dir` (Zip-Slip).
pub fn zip_extract(src: &Path, dst_dir: &Path) -> Result<ZipExtractResult, FileToolError> {
    let file = File::open(src)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| FileToolError::Decode(format!("无效的 ZIP: {e}")))?;
    fs::create_dir_all(dst_dir)?;
    let canonical_dst = fs::canonicalize(dst_dir)?;

    let mut files = 0usize;
    let mut bytes = 0u64;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| FileToolError::Decode(e.to_string()))?;
        let raw_name = entry
            .name()
            .map_err(|e| FileToolError::Decode(e.to_string()))?
            .into_owned();
        let Some(rel) = safe_entry_path(&raw_name) else {
            return Err(FileToolError::UnsafeEntry(raw_name));
        };
        let out_path = canonical_dst.join(&rel);
        // Double-check the resolved path stays inside the destination.
        if !out_path.starts_with(&canonical_dst) {
            return Err(FileToolError::UnsafeEntry(raw_name));
        }
        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&out_path)?;
        let n = io::copy(&mut entry, &mut out)?;
        bytes += n;
        files += 1;
    }
    Ok(ZipExtractResult {
        src: src.to_string_lossy().into_owned(),
        dst_dir: canonical_dst.to_string_lossy().into_owned(),
        files,
        bytes,
    })
}

/// Validate an archive entry name: only normal relative components allowed.
pub fn safe_entry_path(name: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') || normalized.contains(':') {
        return None;
    }
    let mut out = PathBuf::new();
    for comp in normalized.split('/') {
        if comp.is_empty() || comp == "." {
            continue;
        }
        match Path::new(comp).components().next() {
            Some(Component::Normal(c)) => out.push(c),
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn unique_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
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
    for n in 2..10_000 {
        let name = if ext.is_empty() {
            format!("{stem} ({n})")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        let c = dir.join(name);
        if !c.exists() {
            return c;
        }
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("deskpilot-zip-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn zip_then_extract_roundtrip() {
        let dir = tmp();
        let src_dir = dir.join("data");
        fs::create_dir_all(src_dir.join("sub")).unwrap();
        fs::write(src_dir.join("a.txt"), b"hello world").unwrap();
        fs::write(src_dir.join("sub/b.bin"), vec![7u8; 50_000]).unwrap();

        let res = zip_compress(&src_dir, &ZipCompressOptions::default()).unwrap();
        assert_eq!(res.entries, 2);
        assert!(Path::new(&res.dst).exists());

        let out = dir.join("out");
        let ex = zip_extract(Path::new(&res.dst), &out).unwrap();
        assert_eq!(ex.files, 2);
        assert_eq!(fs::read(out.join("data/a.txt")).unwrap(), b"hello world");
        assert_eq!(fs::read(out.join("data/sub/b.bin")).unwrap().len(), 50_000);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn target_size_splits_when_archive_too_big() {
        let dir = tmp();
        let src = dir.join("blob.bin");
        // Incompressible data: concatenated UUID bytes.
        let mut data = Vec::with_capacity(60_000);
        while data.len() < 60_000 {
            data.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
        }
        data.truncate(60_000);
        fs::write(&src, &data).unwrap();
        let opts = ZipCompressOptions {
            target_bytes: Some(serde_json::json!("20KB")),
            ..Default::default()
        };
        let res = zip_compress(&src, &opts).unwrap();
        assert!(!res.volumes.is_empty());
        assert!(res.note.is_some());
        for v in &res.volumes {
            assert!(fs::metadata(v).unwrap().len() <= 20 * 1024);
        }
        let total: u64 = res
            .volumes
            .iter()
            .map(|v| fs::metadata(v).unwrap().len())
            .sum();
        // Volumes hold the whole zip archive (data + zip overhead).
        assert!(total >= data.len() as u64);
        assert!(total < data.len() as u64 + 1024);
        assert!(!Path::new(&res.dst).exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn zip_slip_entries_are_rejected() {
        assert!(safe_entry_path("../evil.txt").is_none());
        assert!(safe_entry_path("a/../../evil.txt").is_none());
        assert!(safe_entry_path("/abs/path").is_none());
        assert!(safe_entry_path("C:\\Windows\\evil.dll").is_none());
        assert!(safe_entry_path("ok/name.txt").is_some());
        assert!(safe_entry_path("ok\\name.txt").is_some());
    }

    #[test]
    fn malicious_archive_is_rejected_on_extract() {
        let dir = tmp();
        let evil = dir.join("evil.zip");
        {
            let f = File::create(&evil).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let o = zip::write::SimpleFileOptions::default();
            zw.start_file("../outside.txt", o).unwrap();
            zw.write_all(b"pwned").unwrap();
            zw.finish().unwrap();
        }
        let out = dir.join("out");
        let err = zip_extract(&evil, &out).unwrap_err();
        assert!(matches!(err, FileToolError::UnsafeEntry(_)));
        assert!(!dir.join("outside.txt").exists());
        let _ = fs::remove_dir_all(dir);
    }
}
