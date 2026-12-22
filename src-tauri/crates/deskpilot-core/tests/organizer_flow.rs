//! End-to-end flow of the organizer API, mirroring what the Tauri commands do:
//! scan -> plan (dry-run) -> execute -> history -> undo.

use deskpilot_core::organizer::{self, Journal, executor, planner, rules};
use std::fs;
use std::path::PathBuf;

fn sandbox() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("deskpilot-flow-{}", uuid::Uuid::new_v4()));
    let desktop = dir.join("Desktop");
    fs::create_dir_all(&desktop).unwrap();
    fs::create_dir_all(dir.join("Trash")).unwrap();
    for (name, content) in [
        ("holiday.jpg", b"jpg".as_slice()),
        ("contract.docx", b"docx".as_slice()),
        ("app.zip", b"zip".as_slice()),
        ("notes.md", b"md".as_slice()),
        ("random.bin", b"bin".as_slice()),
    ] {
        fs::write(desktop.join(name), content).unwrap();
    }
    dir
}

#[test]
fn full_organize_and_undo_flow() {
    let root = sandbox();
    let desktop = root.join("Desktop");
    let trash = root.join("Trash");
    let rules_file = root.join("rules.json");
    let journal = Journal::open(&root.join("journal.db")).unwrap();

    // 1. First run without a rules file -> built-in defaults are loaded.
    let active_rules = organizer::load_rules(&rules_file);
    assert!(active_rules.iter().any(|r| r.id == "builtin:images"));
    organizer::save_rules(&rules_file, &active_rules).unwrap();

    // 2. Scan.
    let scanned = planner::scan_desktop(&desktop, &active_rules);
    assert_eq!(scanned.len(), 5);
    assert_eq!(
        scanned.iter().filter(|f| f.has_rule).count(),
        4,
        "random.bin has no rule"
    );

    // 3. Dry-run plan does not move anything.
    let plan = planner::plan(&desktop, &active_rules, &trash).unwrap();
    assert_eq!(plan.matched, 4);
    assert!(desktop.join("holiday.jpg").exists());

    // 4. Execute.
    let result = executor::execute(&plan, &journal, &trash).unwrap();
    assert_eq!(result.succeeded, 4);
    assert_eq!(result.failed, 0);
    assert!(desktop.join("图片/holiday.jpg").exists());
    assert!(desktop.join("文档/contract.docx").exists());
    assert!(desktop.join("文档/notes.md").exists());
    assert!(desktop.join("压缩包/app.zip").exists());
    assert!(desktop.join("random.bin").exists());

    // 5. History lists the batch as undoable.
    let batches = journal.list_batches(10).unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].status, "done");
    assert_eq!(batches[0].done, 4);
    let ops = journal.list_ops(&result.batch_id).unwrap();
    assert_eq!(ops.len(), 4);
    assert!(ops.iter().all(|o| o.status == "done"));

    // 6. Undo restores everything and empties the category folders.
    let undo = executor::undo(&journal, &result.batch_id).unwrap();
    assert_eq!(undo.restored, 4);
    assert!(undo.skipped.is_empty());
    for name in ["holiday.jpg", "contract.docx", "app.zip", "notes.md"] {
        assert!(
            desktop.join(name).exists(),
            "{name} should be back on the desktop"
        );
    }
    assert!(
        !desktop.join("图片").exists()
            || fs::read_dir(desktop.join("图片")).unwrap().next().is_none()
    );

    // 7. Batch is marked undone and no longer undoable.
    let batches = journal.list_batches(10).unwrap();
    assert_eq!(batches[0].status, "undone");
    assert!(executor::undo(&journal, &result.batch_id).is_err());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn custom_rule_rename_then_move_is_one_reversible_step() {
    let root = sandbox();
    let desktop = root.join("Desktop");
    let trash = root.join("Trash");
    let journal = Journal::open(&root.join("journal.db")).unwrap();

    let mut rule = rules::Rule::new("r-custom", "md 重命名", 1);
    rule.conditions.push(rules::Condition {
        field: rules::Field::Extension,
        op: rules::Op::Eq,
        value: serde_json::json!("md"),
    });
    rule.actions = vec![
        rules::Action::Rename {
            template: "note_{rule}.{ext}".into(),
        },
        rules::Action::Move {
            target: "{desktop}/整理/{label}".into(),
        },
    ];

    let plan = planner::plan(&desktop, &[rule], &trash).unwrap();
    assert_eq!(plan.rows.len(), 1);
    let row = &plan.rows[0];
    assert!(
        row.dst
            .replace('\\', "/")
            .ends_with("整理/文档/note_md 重命名.md")
            || row.dst.contains("note_")
    );

    let result = executor::execute(&plan, &journal, &trash).unwrap();
    assert_eq!(result.succeeded, 1);
    assert!(!desktop.join("notes.md").exists());
    let moved = PathBuf::from(&result.ops[0].dst);
    assert!(moved.exists());

    let undo = executor::undo(&journal, &result.batch_id).unwrap();
    assert_eq!(undo.restored, 1);
    assert!(desktop.join("notes.md").exists(), "original name restored");
    assert!(!moved.exists());

    let _ = fs::remove_dir_all(root);
}
