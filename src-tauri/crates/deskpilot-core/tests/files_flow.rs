//! Cross-module integration tests for the v0.4 file tools.

use deskpilot_core::files::{self, ImageOptions, ImageOutput, RenameMode, RenameOptions};
use deskpilot_core::organizer::{Journal, executor};
use std::fs;
use std::path::PathBuf;

fn sandbox() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("deskpilot-files-flow-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn list_dir(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with("journal.db"))
        .collect();
    names.sort();
    names
}

#[test]
fn compress_to_target_size_end_to_end() {
    let dir = sandbox();
    // Build a 500x400 PNG with pseudo-random pixel data so it is large.
    let mut img = image::RgbImage::new(500, 400);
    let mut seed: u32 = 42;
    for y in 0..400 {
        for x in 0..500 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            img.put_pixel(
                x,
                y,
                image::Rgb([(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8]),
            );
        }
    }
    let src = dir.join("photo.png");
    img.save(&src).unwrap();
    let original = fs::metadata(&src).unwrap().len();
    assert!(
        original > 100_000,
        "test fixture should be large, got {original}"
    );

    // "Compress to <= 30KB" — the marquee feature.
    let opts = ImageOptions {
        format: ImageOutput::Jpeg,
        quality: 90,
        target_bytes: Some(serde_json::json!("30KB")),
        ..Default::default()
    };
    let res = files::image::process_image(&src, &opts).unwrap();
    assert!(res.dst_bytes <= 30 * 1024, "got {} bytes", res.dst_bytes);
    assert!(res.dst_bytes < original);
    assert!(res.dst.ends_with("photo_min.jpg"));
    // Output is a valid, readable JPEG with the expected dimensions (or scaled).
    let decoded = image::open(&res.dst).unwrap();
    assert_eq!(decoded.width(), res.width);
    assert_eq!(decoded.height(), res.height);
    // Source untouched.
    assert!(src.exists());

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn zip_then_extract_roundtrip_in_sandbox() {
    let dir = sandbox();
    let src = dir.join("payload.txt");
    fs::write(&src, b"deskpilot payload").unwrap();

    let zres = files::archive::zip_compress(&src, &Default::default()).unwrap();
    assert!(zres.dst.ends_with("payload.zip"));

    let out = dir.join("extracted");
    let ex = files::archive::zip_extract(std::path::Path::new(&zres.dst), &out).unwrap();
    assert_eq!(ex.files, 1);
    assert_eq!(
        fs::read(out.join("payload.txt")).unwrap(),
        b"deskpilot payload"
    );

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rename_batch_shows_up_in_organizer_history_and_can_be_undone() {
    let dir = sandbox();
    let names = ["a.txt", "b.txt", "c.txt"];
    let files_list: Vec<PathBuf> = names
        .iter()
        .map(|n| {
            let p = dir.join(n);
            fs::write(&p, b"x").unwrap();
            p
        })
        .collect();

    let journal = Journal::open(&dir.join("journal.db")).unwrap();
    let opts = RenameOptions {
        mode: RenameMode::Template,
        template: Some("item_{index}.{ext}".into()),
        pattern: None,
        replacement: None,
        start_index: Some(1),
        pad: Some(2),
        dry_run: true,
    };
    let res = files::rename::rename_execute(&files_list, &opts, &journal).unwrap();
    assert_eq!(res.renamed, 3);
    assert_eq!(
        list_dir(&dir),
        vec!["item_01.txt", "item_02.txt", "item_03.txt"]
    );

    // The same journal powers the organizer history/undo UI.
    let batches = journal.list_batches(10).unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].done, 3);

    let undo = executor::undo(&journal, &res.batch_id).unwrap();
    assert_eq!(undo.restored, 3);
    assert_eq!(list_dir(&dir), vec!["a.txt", "b.txt", "c.txt"]);

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn video_helpers_do_not_panic_without_ffmpeg() {
    // If ffmpeg is missing, process_video must return FfmpegNotFound rather
    // than panicking; if it is present, probing a non-media file must error.
    let info = files::find_ffmpeg();
    let dir = sandbox();
    let fake = dir.join("not_a_video.mp4");
    fs::write(&fake, b"not really a video").unwrap();
    let opts = files::VideoOptions {
        target_bytes: None,
        format: "mp4".into(),
        max_width: None,
        output_dir: None,
        suffix: None,
    };
    let res = files::process_video(&fake, &opts);
    assert!(res.is_err());
    let _ = info;
    let _ = fs::remove_dir_all(dir);
}
