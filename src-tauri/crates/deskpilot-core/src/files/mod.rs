//! File tools: batch image compression/conversion, ZIP archive, batch rename.

pub mod archive;
pub mod image;
pub mod rename;
pub mod size;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

pub use archive::{ZipCompressOptions, ZipExtractResult, ZipResult};
pub use image::{ImageOptions, ImageOutput, ImageResult};
pub use rename::{RenameMode, RenameOptions, RenamePreview, RenameResult, RenameRow};
pub use size::parse_size;

#[derive(Debug, thiserror::Error)]
pub enum FileToolError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("decode error: {0}")]
    Decode(String),
    #[error("encode error: {0}")]
    Encode(String),
    #[error("invalid options: {0}")]
    InvalidOptions(String),
    #[error("invalid target: {0}")]
    InvalidTarget(String),
    #[error("target size unreachable: {0}")]
    TargetUnreachable(String),
    #[error("unsafe archive entry: {0}")]
    UnsafeEntry(String),
    #[error("invalid media file: {0}")]
    InvalidMedia(String),
    #[error("ffmpeg not found: {0}")]
    FfmpegNotFound(String),
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

// ---------------------------------------------------------------------------
// Video processing via the system ffmpeg (best-effort, runtime resolved)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoOptions {
    /// Target size in bytes or string ("5MB", "500KB").
    pub target_bytes: Option<serde_json::Value>,
    /// Output format: mp4, mp3, gif, webm.
    pub format: String,
    /// Optional max dimension for video output (keeps aspect ratio).
    pub max_width: Option<u32>,
    pub output_dir: Option<String>,
    pub suffix: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoResult {
    pub src: String,
    pub dst: String,
    pub src_bytes: u64,
    pub dst_bytes: u64,
    pub target_bytes: Option<u64>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub duration_secs: f64,
    pub has_audio: bool,
}

/// Locate ffmpeg on PATH or via the `FFMPEG_PATH` environment variable.
pub fn find_ffmpeg() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("FFMPEG_PATH")
        && !p.trim().is_empty()
        && PathBuf::from(&p).exists()
    {
        return Some(PathBuf::from(p));
    }
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

#[cfg(windows)]
fn hidden_command(program: &std::path::Path) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(not(windows))]
fn hidden_command(program: &std::path::Path) -> Command {
    Command::new(program)
}

fn ffprobe_path() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    };
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn parse_target(v: &Option<serde_json::Value>) -> Result<Option<u64>, FileToolError> {
    match v {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(n)) => {
            let val = n
                .as_u64()
                .filter(|x| *x > 0)
                .ok_or_else(|| FileToolError::InvalidTarget("目标大小无效".into()))?;
            Ok(Some(val))
        }
        Some(serde_json::Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(serde_json::Value::String(s)) => parse_size(s)
            .filter(|x| *x > 0)
            .map(Some)
            .ok_or_else(|| FileToolError::InvalidTarget(format!("无法解析目标大小: {s}"))),
        Some(_) => Err(FileToolError::InvalidTarget("目标大小格式错误".into())),
    }
}

/// Probe a media file for dimensions/duration/audio presence.
pub fn probe_media(path: &Path) -> Result<VideoInfo, FileToolError> {
    let Some(probe) = ffprobe_path() else {
        return Err(FileToolError::FfmpegNotFound("未找到 ffprobe".into()));
    };
    let out = hidden_command(&probe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-show_entries",
            "format=duration",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|e| FileToolError::FfmpegNotFound(format!("无法运行 ffprobe: {e}")))?;
    if !out.status.success() {
        return Err(FileToolError::InvalidMedia(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| FileToolError::InvalidMedia(e.to_string()))?;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut has_audio = false;
    if let Some(streams) = json.get("streams").and_then(|s| s.as_array()) {
        for s in streams {
            if s.get("codec_type").and_then(|v| v.as_str()) == Some("audio") {
                has_audio = true;
            }
            if s.get("width").is_some() && width == 0 {
                width = s.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                height = s.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            }
        }
    }
    let duration_secs = json
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    if width == 0 && height == 0 && !has_audio {
        return Err(FileToolError::InvalidMedia("不是可识别的音视频文件".into()));
    }
    Ok(VideoInfo {
        width,
        height,
        duration_secs,
        has_audio,
    })
}

fn unique_output_path(dir: &Path, stem: &str, suffix: &str, ext: &str) -> PathBuf {
    let base = format!("{stem}{suffix}.{ext}");
    let first = dir.join(&base);
    if !first.exists() {
        return first;
    }
    for n in 2..10_000 {
        let cand = dir.join(format!("{stem}{suffix} ({n}).{ext}"));
        if !cand.exists() {
            return cand;
        }
    }
    first
}

/// Compress/convert one video/audio file with ffmpeg.
///
/// For video with a target size, a single-pass ABR is used (fast and usually
/// accurate to a few percent) and the result is verified against the limit; if
/// it is still over, it retries with a 5% lower bitrate.
pub fn process_video(src: &Path, opts: &VideoOptions) -> Result<VideoResult, FileToolError> {
    let ffmpeg = find_ffmpeg().ok_or_else(|| {
        FileToolError::FfmpegNotFound("未找到 ffmpeg，请安装并加入 PATH，或设置 FFMPEG_PATH".into())
    })?;
    let target = parse_target(&opts.target_bytes)?;
    let format = opts.format.to_ascii_lowercase();
    let (ext, audio_only) = match format.as_str() {
        "mp3" => ("mp3", true),
        "gif" => ("gif", false),
        "webm" => ("webm", false),
        "mp4" | "" => ("mp4", false),
        other => {
            return Err(FileToolError::InvalidOptions(format!(
                "不支持的输出格式: {other}"
            )));
        }
    };
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".into());
    let out_dir = opts
        .output_dir
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            src.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."))
        });
    std::fs::create_dir_all(&out_dir)?;
    let suffix = opts.suffix.clone().unwrap_or_else(|| {
        if target.is_some() {
            "_min".into()
        } else {
            String::new()
        }
    });
    let dst = unique_output_path(&out_dir, &stem, &suffix, ext);
    let src_bytes = std::fs::metadata(src)?.len();

    let info = if audio_only || format == "gif" || target.is_some() || opts.max_width.is_some() {
        probe_media(src).ok()
    } else {
        None
    };

    let mut attempt = 0;
    let mut last_size;
    let mut note = None;
    loop {
        attempt += 1;
        let mut args: Vec<String> = vec![
            "-y".into(),
            "-hide_banner".into(),
            "-loglevel".into(),
            "error".into(),
            "-i".into(),
            src.to_string_lossy().into_owned(),
        ];

        let duration = info.as_ref().map(|i| i.duration_secs).unwrap_or(0.0);
        if audio_only {
            if let Some(t) = target {
                let d = duration.max(1.0);
                let kbps = ((t as f64 * 8.0 / d) / 1000.0 * 0.95) as u32;
                let kbps = kbps.clamp(32, 320);
                args.extend(["-vn".into(), "-b:a".into(), format!("{kbps}k")]);
            } else {
                args.extend(["-vn".into(), "-b:a".into(), "192k".into()]);
            }
        } else if format == "gif" {
            let w = opts.max_width.unwrap_or(480).min(800);
            let fps = if target.is_some() { 10 } else { 15 };
            args.extend([
                "-vf".into(),
                format!("fps={fps},scale={w}:-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse"),
            ]);
        } else if let Some(t) = target {
            let d = duration.max(1.0);
            let total_kbps = ((t as f64 * 8.0 / d) / 1000.0 * 0.92) as u32;
            let audio_kbps = if info.as_ref().map(|i| i.has_audio).unwrap_or(true) {
                (total_kbps / 6).clamp(64, 192)
            } else {
                0
            };
            let video_kbps = total_kbps.saturating_sub(audio_kbps).max(50);
            let scale = opts
                .max_width
                .map(|w| format!(",scale='min({w},iw)':-2"))
                .unwrap_or_default();
            if format == "webm" {
                args.extend([
                    "-c:v".into(),
                    "libvpx".into(),
                    "-b:v".into(),
                    format!("{video_kbps}k"),
                ]);
            } else {
                args.extend([
                    "-c:v".into(),
                    "libx264".into(),
                    "-preset".into(),
                    "medium".into(),
                    "-b:v".into(),
                    format!("{video_kbps}k"),
                ]);
            }
            if !scale.is_empty() {
                args.extend(["-vf".into(), scale.trim_start_matches(',').to_string()]);
            }
            if audio_kbps > 0 {
                if format == "webm" {
                    args.extend([
                        "-c:a".into(),
                        "libvorbis".into(),
                        "-b:a".into(),
                        format!("{audio_kbps}k"),
                    ]);
                } else {
                    args.extend([
                        "-c:a".into(),
                        "aac".into(),
                        "-b:a".into(),
                        format!("{audio_kbps}k"),
                    ]);
                }
            } else {
                args.push("-an".into());
            }
        } else {
            if let Some(w) = opts.max_width {
                args.extend(["-vf".into(), format!("scale='min({w},iw)':-2")]);
            }
            if format == "webm" {
                args.extend(["-c:v".into(), "libvpx".into(), "-b:v".into(), "1M".into()]);
            } else {
                args.extend([
                    "-c:v".into(),
                    "libx264".into(),
                    "-preset".into(),
                    "medium".into(),
                    "-crf".into(),
                    "23".into(),
                ]);
            }
            args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "128k".into()]);
        }

        args.push(dst.to_string_lossy().into_owned());
        let out = hidden_command(&ffmpeg)
            .args(&args)
            .output()
            .map_err(|e| FileToolError::FfmpegNotFound(format!("无法运行 ffmpeg: {e}")))?;
        if !out.status.success() {
            let _ = std::fs::remove_file(&dst);
            return Err(FileToolError::Encode(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
        last_size = std::fs::metadata(&dst)?.len();
        match target {
            Some(limit) if last_size > limit && attempt < 3 => {
                note = Some(format!(
                    "输出 {} 字节仍超过目标 {} 字节，正在重试降低码率",
                    last_size, limit
                ));
                continue;
            }
            Some(limit) if last_size > limit => {
                note = Some(format!(
                    "已达到重试上限，输出仍超过目标大小（{} > {} 字节）",
                    last_size, limit
                ));
                break;
            }
            _ => {
                if target.is_some() {
                    note = Some(format!("已压缩到 {} 字节，符合目标", last_size));
                }
                break;
            }
        }
    }

    Ok(VideoResult {
        src: src.to_string_lossy().into_owned(),
        dst: dst.to_string_lossy().into_owned(),
        src_bytes,
        dst_bytes: last_size,
        target_bytes: target,
        note,
    })
}
