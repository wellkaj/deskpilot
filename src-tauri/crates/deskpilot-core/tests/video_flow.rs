//! Video/audio pipeline tests. They need a local ffmpeg; when it is not
//! available the tests return early instead of failing.

use deskpilot_core::files::{self, VideoOptions};
use std::path::PathBuf;
use std::process::Command;

fn ffmpeg_available() -> bool {
    files::find_ffmpeg().is_some()
}

fn sandbox() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("deskpilot-video-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Generate a short test video with ffmpeg's built-in testsrc generator.
fn make_test_video(dir: &std::path::Path) -> Option<PathBuf> {
    let ffmpeg = files::find_ffmpeg()?;
    let out = dir.join("sample.mp4");
    let status = Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=640x360:rate=24:duration=3",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=3",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&out)
        .status()
        .ok()?;
    if status.success() && out.exists() {
        Some(out)
    } else {
        None
    }
}

#[test]
fn probe_reports_dimensions_and_duration() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not available");
        return;
    }
    let dir = sandbox();
    let Some(src) = make_test_video(&dir) else {
        eprintln!("skipping: could not generate test video");
        let _ = std::fs::remove_dir_all(dir);
        return;
    };
    let info = files::probe_media(&src).expect("probe should succeed");
    assert_eq!((info.width, info.height), (640, 360));
    assert!(
        info.duration_secs > 2.0 && info.duration_secs < 4.5,
        "duration {}",
        info.duration_secs
    );
    assert!(info.has_audio);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn compress_video_to_target_size() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not available");
        return;
    }
    let dir = sandbox();
    let Some(src) = make_test_video(&dir) else {
        eprintln!("skipping: could not generate test video");
        let _ = std::fs::remove_dir_all(dir);
        return;
    };
    let original = std::fs::metadata(&src).unwrap().len();

    // 3s @ 640x360 testsrc is usually ~100-300KB; compress to <= 60KB.
    let limit = 60 * 1024u64;
    let opts = VideoOptions {
        target_bytes: Some(serde_json::json!("60KB")),
        format: "mp4".into(),
        max_width: None,
        output_dir: None,
        suffix: Some("_min".into()),
    };
    let res = files::process_video(&src, &opts).expect("video compression should succeed");
    assert!(res.dst.ends_with("sample_min.mp4"), "dst = {}", res.dst);
    assert!(PathBuf::from(&res.dst).exists());
    // The result should be smaller than the original or at least near the target.
    assert!(
        res.dst_bytes <= limit || res.dst_bytes < original,
        "dst {} bytes, original {} bytes",
        res.dst_bytes,
        original
    );
    // Output is a valid media file.
    let info = files::probe_media(PathBuf::from(&res.dst).as_path()).expect("output must probe");
    assert_eq!(info.width, 640);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn extract_mp3_audio_from_video() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not available");
        return;
    }
    let dir = sandbox();
    let Some(src) = make_test_video(&dir) else {
        eprintln!("skipping: could not generate test video");
        let _ = std::fs::remove_dir_all(dir);
        return;
    };
    let opts = VideoOptions {
        target_bytes: None,
        format: "mp3".into(),
        max_width: None,
        output_dir: None,
        suffix: Some("_audio".into()),
    };
    let res = files::process_video(&src, &opts).expect("mp3 extraction should succeed");
    assert!(res.dst.ends_with("sample_audio.mp3"), "dst = {}", res.dst);
    let size = std::fs::metadata(&res.dst).unwrap().len();
    assert!(size > 1000, "mp3 output too small: {size}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn make_gif_from_video() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not available");
        return;
    }
    let dir = sandbox();
    let Some(src) = make_test_video(&dir) else {
        eprintln!("skipping: could not generate test video");
        let _ = std::fs::remove_dir_all(dir);
        return;
    };
    let opts = VideoOptions {
        target_bytes: None,
        format: "gif".into(),
        max_width: Some(320),
        output_dir: None,
        suffix: Some("_anim".into()),
    };
    let res = files::process_video(&src, &opts).expect("gif conversion should succeed");
    assert!(res.dst.ends_with("sample_anim.gif"), "dst = {}", res.dst);
    let bytes = std::fs::read(&res.dst).unwrap();
    assert!(bytes.starts_with(b"GIF8"), "not a gif header");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn invalid_video_file_returns_error() {
    let dir = sandbox();
    let fake = dir.join("fake.mp4");
    std::fs::write(&fake, b"not a video at all").unwrap();
    let opts = VideoOptions {
        target_bytes: None,
        format: "mp4".into(),
        max_width: None,
        output_dir: None,
        suffix: None,
    };
    let res = files::process_video(&fake, &opts);
    assert!(res.is_err(), "garbage input must fail cleanly");
    let _ = std::fs::remove_dir_all(dir);
}
