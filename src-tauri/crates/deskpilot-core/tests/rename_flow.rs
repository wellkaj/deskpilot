//! Rename flow edge cases: multi-batch undo, regex with capture groups,
//! and re-running a rename on already renamed files.

use deskpilot_core::files::rename::{self, RenameMode, RenameOptions};
use deskpilot_core::organizer::Journal;
use std::fs;
use std::path::PathBuf;

fn sandbox() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("deskpilot-ren-flow-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn touch(dir: &std::path::Path, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|n| {
            let p = dir.join(n);
            fs::write(&p, n.as_bytes()).unwrap();
            p
        })
        .collect()
}

fn names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with("journal.db"))
        .collect();
    v.sort();
    v
}

#[test]
fn regex_capture_groups_and_extension_preserved() {
    let dir = sandbox();
    let files = touch(&dir, &["IMG_20240101_0001.jpg", "IMG_20240102_0002.jpg"]);
    let opts = RenameOptions {
        mode: RenameMode::Regex,
        template: None,
        pattern: Some(r"^IMG_(\d+)_(\d+)".into()),
        replacement: Some("trip_${2}_${1}".into()),
        start_index: None,
        pad: None,
        dry_run: true,
    };
    let preview = rename::rename_preview(&files, &opts).unwrap();
    assert_eq!(preview.changed, 2);
    assert!(preview.rows[0].dst.ends_with("trip_0001_20240101.jpg"));
    assert!(preview.rows[1].dst.ends_with("trip_0002_20240102.jpg"));
    // nothing touched by preview
    assert!(dir.join("IMG_20240101_0001.jpg").exists());

    let journal = Journal::open(&dir.join("journal.db")).unwrap();
    let res = rename::rename_execute(&files, &opts, &journal).unwrap();
    assert_eq!(res.renamed, 2);
    assert_eq!(
        names(&dir),
        vec!["trip_0001_20240101.jpg", "trip_0002_20240102.jpg"]
    );

    let undo = rename::rename_undo(&journal, &res.batch_id).unwrap();
    assert_eq!(undo.restored, 2);
    assert_eq!(
        names(&dir),
        vec!["IMG_20240101_0001.jpg", "IMG_20240102_0002.jpg"]
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn two_independent_batches_can_both_be_undone() {
    let dir = sandbox();
    let files = touch(&dir, &["one.txt", "two.txt"]);
    let journal = Journal::open(&dir.join("journal.db")).unwrap();
    let opts = RenameOptions {
        mode: RenameMode::Template,
        template: Some("batch1_{index}.{ext}".into()),
        pattern: None,
        replacement: None,
        start_index: Some(1),
        pad: Some(1),
        dry_run: true,
    };
    let r1 = rename::rename_execute(&files, &opts, &journal).unwrap();
    assert_eq!(r1.renamed, 2);

    let files2: Vec<PathBuf> = vec![dir.join("batch1_1.txt"), dir.join("batch1_2.txt")];
    let opts2 = RenameOptions {
        template: Some("batch2_{index}.{ext}".into()),
        ..opts
    };
    let r2 = rename::rename_execute(&files2, &opts2, &journal).unwrap();
    assert_eq!(r2.renamed, 2);
    assert_eq!(names(&dir), vec!["batch2_1.txt", "batch2_2.txt"]);

    // Undo newest first, then the older one.
    assert_eq!(
        rename::rename_undo(&journal, &r2.batch_id)
            .unwrap()
            .restored,
        2
    );
    assert_eq!(names(&dir), vec!["batch1_1.txt", "batch1_2.txt"]);
    assert_eq!(
        rename::rename_undo(&journal, &r1.batch_id)
            .unwrap()
            .restored,
        2
    );
    assert_eq!(names(&dir), vec!["one.txt", "two.txt"]);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn undo_detects_manual_modification_after_rename() {
    let dir = sandbox();
    let files = touch(&dir, &["doc.txt"]);
    let journal = Journal::open(&dir.join("journal.db")).unwrap();
    let opts = RenameOptions {
        mode: RenameMode::Template,
        template: Some("renamed.{ext}".into()),
        pattern: None,
        replacement: None,
        start_index: None,
        pad: None,
        dry_run: true,
    };
    let res = rename::rename_execute(&files, &opts, &journal).unwrap();
    assert_eq!(res.renamed, 1);

    // User edits the renamed file afterwards.
    let renamed = dir.join("renamed.txt");
    fs::write(&renamed, b"much longer edited content").unwrap();
    let undone = rename::rename_undo(&journal, &res.batch_id).unwrap();
    assert_eq!(undone.restored, 0);
    assert_eq!(undone.skipped.len(), 1);
    assert!(renamed.exists());
    assert!(!dir.join("doc.txt").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn invalid_regex_is_reported() {
    let dir = sandbox();
    let files = touch(&dir, &["a.txt"]);
    let opts = RenameOptions {
        mode: RenameMode::Regex,
        template: None,
        pattern: Some("(".into()),
        replacement: None,
        start_index: None,
        pad: None,
        dry_run: true,
    };
    assert!(rename::rename_preview(&files, &opts).is_err());
    let _ = fs::remove_dir_all(dir);
}
