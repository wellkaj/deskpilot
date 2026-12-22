use deskpilot_core::cleanup::{self, CleanupError, DuplicateReport, ScanReport, TrashResult};
use deskpilot_core::collector::{Collector, MetricsSnapshot, SystemInfo};
use deskpilot_core::files::{
    self, DetectedFile, ImageOptions, ImageResult, RenameOptions, RenamePreview, RenameResult,
    VideoOptions, VideoResult, ZipCompressOptions, ZipExtractResult, ZipResult,
};
use deskpilot_core::organizer::{
    self, BatchResult, BatchSummary, CATEGORIES, CategoryDef, ClassifyPreview, ClassifyResult,
    Journal, OrganizerPlan, Rule, ScanFile, UndoResult,
};
use deskpilot_core::process::{ProcessError, ProcessInfo, ProcessKillOutcome, ProcessMonitor};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_autostart::ManagerExt;

const DEFAULT_POLL_MS: u64 = 1500;

struct OrganizerPaths {
    data_dir: PathBuf,
    rules_file: PathBuf,
    journal_db: PathBuf,
    quarantine_dir: PathBuf,
}

impl OrganizerPaths {
    fn from_app(app: &tauri::AppHandle) -> Self {
        let data_dir = app
            .path()
            .app_local_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("DeskPilot"));
        let rules_file = data_dir.join("organizer-rules.json");
        let journal_db = data_dir.join("organizer-journal.db");
        let quarantine_dir = data_dir.join("Trash");
        Self {
            data_dir,
            rules_file,
            journal_db,
            quarantine_dir,
        }
    }
}

struct OrganizerState {
    paths: OrganizerPaths,
    /// Serialises organize/undo/rule mutations.
    gate: Mutex<()>,
}

struct AppState {
    collector: Mutex<Collector>,
    processes: Mutex<ProcessMonitor>,
    poll_ms: AtomicU64,
    sys_info: SystemInfo,
    quitting: AtomicBool,
    organizer: OrganizerState,
    /// True when the user dismissed the minimized "island pill" overlay; reset
    /// as soon as the main window becomes visible again.
    pill_dismissed: AtomicBool,
}

#[tauri::command]
fn get_system_info(state: State<'_, AppState>) -> SystemInfo {
    state.sys_info.clone()
}

#[tauri::command]
fn get_metrics(state: State<'_, AppState>) -> MetricsSnapshot {
    state
        .collector
        .lock()
        .expect("collector lock poisoned")
        .sample()
}

#[tauri::command]
fn get_processes(state: State<'_, AppState>) -> Vec<ProcessInfo> {
    state
        .processes
        .lock()
        .expect("process lock poisoned")
        .list()
}

#[tauri::command]
fn kill_process(
    pid: u32,
    graceful: bool,
    state: State<'_, AppState>,
) -> Result<ProcessKillOutcome, ProcessError> {
    let self_pid = std::process::id();
    let mut monitor = state.processes.lock().expect("process lock poisoned");
    deskpilot_core::process::kill_process(&mut monitor, pid, self_pid, graceful)
}

#[tauri::command]
fn set_poll_interval(ms: u64, state: State<'_, AppState>) {
    let clamped = ms.clamp(250, 10_000);
    state.poll_ms.store(clamped, Ordering::Relaxed);
}

#[tauri::command]
fn export_processes_csv(path: String, state: State<'_, AppState>) -> Result<(), String> {
    let list = state
        .processes
        .lock()
        .expect("process lock poisoned")
        .list();
    let csv = deskpilot_core::process::export_csv(&list);
    std::fs::write(&path, csv).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_autostart(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_autostart(enabled: bool, app: AppHandle) -> Result<bool, String> {
    let launcher = app.autolaunch();
    if enabled {
        launcher.enable().map_err(|e| e.to_string())?;
    } else {
        launcher.disable().map_err(|e| e.to_string())?;
    }
    launcher.is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
fn hide_to_tray(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
}

#[tauri::command]
fn show_main_window(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

// ---------------------------------------------------------------------------
// DeskOrganizer commands
// ---------------------------------------------------------------------------

#[derive(serde::Serialize)]
struct OrganizerOverview {
    desktop_dir: String,
    data_dir: String,
    quarantine_dir: String,
    scanned: usize,
    matched: usize,
    rules_enabled: usize,
    rules_total: usize,
    unfinished_batches: usize,
}

fn open_journal(paths: &OrganizerPaths) -> Result<Journal, String> {
    Journal::open(&paths.journal_db).map_err(|e| e.to_string())
}

#[tauri::command]
fn organizer_overview(state: State<'_, AppState>) -> Result<OrganizerOverview, String> {
    let paths = &state.organizer.paths;
    let desktop = organizer::default_desktop_dir();
    let rules = organizer::load_rules(&paths.rules_file);
    let plan = organizer::planner::plan(&desktop, &rules, &paths.quarantine_dir)
        .map_err(|e| e.to_string())?;
    let journal = open_journal(paths)?;
    let unfinished = journal
        .unfinished_batches()
        .map_err(|e| e.to_string())?
        .len();
    Ok(OrganizerOverview {
        desktop_dir: desktop.to_string_lossy().into_owned(),
        data_dir: paths.data_dir.to_string_lossy().into_owned(),
        quarantine_dir: paths.quarantine_dir.to_string_lossy().into_owned(),
        scanned: plan.scanned,
        matched: plan.matched,
        rules_enabled: rules.iter().filter(|r| r.enabled).count(),
        rules_total: rules.len(),
        unfinished_batches: unfinished,
    })
}

#[tauri::command]
fn organizer_categories() -> &'static [CategoryDef] {
    CATEGORIES
}

#[tauri::command]
fn organizer_scan(state: State<'_, AppState>) -> Result<Vec<ScanFile>, String> {
    let paths = &state.organizer.paths;
    let desktop = organizer::default_desktop_dir();
    let rules = organizer::load_rules(&paths.rules_file);
    Ok(organizer::planner::scan_desktop(&desktop, &rules))
}

#[tauri::command]
fn organizer_list_rules(state: State<'_, AppState>) -> Result<Vec<Rule>, String> {
    Ok(organizer::load_rules(&state.organizer.paths.rules_file))
}

#[tauri::command]
fn organizer_save_rules(rules: Vec<Rule>, state: State<'_, AppState>) -> Result<(), String> {
    let _gate = state
        .organizer
        .gate
        .lock()
        .expect("organizer gate poisoned");
    organizer::validate_rules(&rules)?;
    organizer::save_rules(&state.organizer.paths.rules_file, &rules).map_err(|e| e.to_string())
}

#[tauri::command]
fn organizer_reset_rules(state: State<'_, AppState>) -> Result<Vec<Rule>, String> {
    let _gate = state
        .organizer
        .gate
        .lock()
        .expect("organizer gate poisoned");
    let rules = organizer::default_rules();
    organizer::save_rules(&state.organizer.paths.rules_file, &rules).map_err(|e| e.to_string())?;
    Ok(rules)
}

#[tauri::command]
fn organizer_plan(state: State<'_, AppState>) -> Result<OrganizerPlan, String> {
    let paths = &state.organizer.paths;
    let desktop = organizer::default_desktop_dir();
    let rules = organizer::load_rules(&paths.rules_file);
    organizer::planner::plan(&desktop, &rules, &paths.quarantine_dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn organizer_execute(state: State<'_, AppState>) -> Result<BatchResult, String> {
    let _gate = state
        .organizer
        .gate
        .lock()
        .expect("organizer gate poisoned");
    let paths = &state.organizer.paths;
    let desktop = organizer::default_desktop_dir();
    let rules = organizer::load_rules(&paths.rules_file);
    let plan = organizer::planner::plan(&desktop, &rules, &paths.quarantine_dir)
        .map_err(|e| e.to_string())?;
    if plan.rows.is_empty() {
        return Err("没有可整理的桌面文件".into());
    }
    let journal = open_journal(paths)?;
    organizer::executor::execute(&plan, &journal, &paths.quarantine_dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn organizer_history(state: State<'_, AppState>) -> Result<Vec<BatchSummary>, String> {
    let journal = open_journal(&state.organizer.paths)?;
    let batches = journal.list_batches(50).map_err(|e| e.to_string())?;
    Ok(batches
        .into_iter()
        .map(|batch| {
            let can_undo = batch.status != "undone";
            BatchSummary { batch, can_undo }
        })
        .collect())
}

#[tauri::command]
fn organizer_batch_ops(
    batch_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<deskpilot_core::organizer::OpRecord>, String> {
    let journal = open_journal(&state.organizer.paths)?;
    journal.list_ops(&batch_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn organizer_undo(batch_id: String, state: State<'_, AppState>) -> Result<UndoResult, String> {
    let _gate = state
        .organizer
        .gate
        .lock()
        .expect("organizer gate poisoned");
    let journal = open_journal(&state.organizer.paths)?;
    organizer::executor::undo(&journal, &batch_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn organizer_export_rules(path: String, state: State<'_, AppState>) -> Result<(), String> {
    let rules = organizer::load_rules(&state.organizer.paths.rules_file);
    organizer::save_rules(Path::new(&path), &rules).map_err(|e| e.to_string())
}

#[tauri::command]
fn organizer_import_rules(path: String, state: State<'_, AppState>) -> Result<Vec<Rule>, String> {
    let _gate = state
        .organizer
        .gate
        .lock()
        .expect("organizer gate poisoned");
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let rules: Vec<Rule> =
        serde_json::from_str(&text).map_err(|e| format!("规则文件格式错误: {e}"))?;
    organizer::validate_rules(&rules)?;
    organizer::save_rules(&state.organizer.paths.rules_file, &rules).map_err(|e| e.to_string())?;
    Ok(rules)
}

// ---------------------------------------------------------------------------
// File tools commands
// ---------------------------------------------------------------------------

#[derive(serde::Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum FileJobOutcome<T> {
    Done { result: T },
    Failed { src: String, error: String },
}

#[tauri::command]
fn files_detect(paths: Vec<String>) -> Vec<DetectedFile> {
    paths
        .iter()
        .filter_map(|p| files::detect_file(Path::new(p)))
        .collect()
}

#[tauri::command]
async fn files_check_media() -> Result<Option<String>, String> {
    Ok(files::find_ffmpeg().map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
async fn files_process_images(
    paths: Vec<String>,
    options: ImageOptions,
    app: AppHandle,
) -> Result<Vec<FileJobOutcome<ImageResult>>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::with_capacity(paths.len());
        let total = paths.len();
        for (i, p) in paths.iter().enumerate() {
            let path = PathBuf::from(p);
            let res = files::image::process_image(&path, &options);
            let outcome = match res {
                Ok(r) => FileJobOutcome::Done { result: r },
                Err(e) => FileJobOutcome::Failed {
                    src: p.clone(),
                    error: e.to_string(),
                },
            };
            let _ = app.emit(
                "files:progress",
                serde_json::json!({ "kind": "image", "index": i + 1, "total": total, "src": p }),
            );
            out.push(outcome);
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn files_process_videos(
    paths: Vec<String>,
    options: VideoOptions,
    app: AppHandle,
) -> Result<Vec<FileJobOutcome<VideoResult>>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::with_capacity(paths.len());
        let total = paths.len();
        for (i, p) in paths.iter().enumerate() {
            let path = PathBuf::from(p);
            let outcome = match files::process_video(&path, &options) {
                Ok(r) => FileJobOutcome::Done { result: r },
                Err(e) => FileJobOutcome::Failed {
                    src: p.clone(),
                    error: e.to_string(),
                },
            };
            let _ = app.emit(
                "files:progress",
                serde_json::json!({ "kind": "video", "index": i + 1, "total": total, "src": p }),
            );
            out.push(outcome);
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn files_zip_compress(
    paths: Vec<String>,
    options: ZipCompressOptions,
    app: AppHandle,
) -> Result<Vec<FileJobOutcome<ZipResult>>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::with_capacity(paths.len());
        let total = paths.len();
        for (i, p) in paths.iter().enumerate() {
            let path = PathBuf::from(p);
            let outcome = match files::archive::zip_compress(&path, &options) {
                Ok(r) => FileJobOutcome::Done { result: r },
                Err(e) => FileJobOutcome::Failed {
                    src: p.clone(),
                    error: e.to_string(),
                },
            };
            let _ = app.emit(
                "files:progress",
                serde_json::json!({ "kind": "zip", "index": i + 1, "total": total, "src": p }),
            );
            out.push(outcome);
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn files_zip_extract(
    paths: Vec<String>,
    dst_dir: String,
) -> Result<Vec<FileJobOutcome<ZipExtractResult>>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let base = PathBuf::from(&dst_dir);
        paths
            .iter()
            .map(|p| {
                let src = PathBuf::from(p);
                let name = src
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "extracted".into());
                let target = base.join(name);
                match files::archive::zip_extract(&src, &target) {
                    Ok(r) => FileJobOutcome::Done { result: r },
                    Err(e) => FileJobOutcome::Failed {
                        src: p.clone(),
                        error: e.to_string(),
                    },
                }
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn files_rename_preview(
    paths: Vec<String>,
    options: RenameOptions,
) -> Result<RenamePreview, String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    files::rename::rename_preview(&paths, &options).map_err(|e| e.to_string())
}

#[tauri::command]
async fn files_rename_execute(
    paths: Vec<String>,
    options: RenameOptions,
    state: State<'_, AppState>,
) -> Result<RenameResult, String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let db = state.organizer.paths.journal_db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let journal = Journal::open(&db).map_err(|e| e.to_string())?;
        files::rename::rename_execute(&paths, &options, &journal).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------
// One-click desktop classification (used by the desktop island)
// ---------------------------------------------------------------------------

#[tauri::command]
fn organizer_classify_preview() -> ClassifyPreview {
    organizer::preview_desktop(&organizer::default_desktop_dir())
}

#[tauri::command]
fn organizer_classify_execute(
    skip_paths: Option<Vec<String>>,
    state: State<'_, AppState>,
) -> Result<ClassifyResult, String> {
    let _gate = state
        .organizer
        .gate
        .lock()
        .expect("organizer gate poisoned");
    let paths = &state.organizer.paths;
    let desktop = organizer::default_desktop_dir();
    let journal = open_journal(paths)?;
    organizer::classify_desktop(&desktop, &journal, &skip_paths.unwrap_or_default())
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Disk cleanup commands
// ---------------------------------------------------------------------------

#[tauri::command]
async fn cleanup_scan(
    root: String,
    large_limit: Option<usize>,
    dir_limit: Option<usize>,
) -> Result<ScanReport, String> {
    let root = PathBuf::from(root);
    let large = large_limit.unwrap_or(50).clamp(1, 500);
    let dirs = dir_limit.unwrap_or(30).clamp(1, 200);
    tauri::async_runtime::spawn_blocking(move || cleanup::scan_disk(&root, large, dirs))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e: CleanupError| e.to_string())
}

#[tauri::command]
async fn cleanup_find_duplicates(root: String) -> Result<DuplicateReport, String> {
    let root = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || cleanup::find_duplicates(&root))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e: CleanupError| e.to_string())
}

#[tauri::command]
fn cleanup_reveal(path: String) -> Result<(), String> {
    cleanup::reveal_in_dir(Path::new(&path)).map_err(|e| e.to_string())
}

#[tauri::command]
fn cleanup_trash(paths: Vec<String>, state: State<'_, AppState>) -> Result<TrashResult, String> {
    let _gate = state
        .organizer
        .gate
        .lock()
        .expect("organizer gate poisoned");
    let paths_ref = &state.organizer.paths;
    let journal = open_journal(paths_ref)?;
    cleanup::trash_files(&paths, &journal, &paths_ref.quarantine_dir).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Floating (transparent, borderless, desktop-pinned) dashboard window
// ---------------------------------------------------------------------------

const FLOAT_LABEL: &str = "dashboard-float";

#[tauri::command]
async fn dashboard_float_open(
    width: Option<f64>,
    height: Option<f64>,
    x: Option<f64>,
    y: Option<f64>,
    app: AppHandle,
) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(FLOAT_LABEL) {
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }
    let w = width.unwrap_or(620.0).clamp(360.0, 2400.0);
    let h = height.unwrap_or(420.0).clamp(240.0, 1800.0);
    let mut builder = tauri::WebviewWindowBuilder::new(
        &app,
        FLOAT_LABEL,
        tauri::WebviewUrl::App("index.html?float=1".into()),
    )
    .title("DeskPilot 悬浮仪表盘")
    .inner_size(w, h)
    // Small enough for the collapsed "island" capsule (260x44).
    .min_inner_size(220.0, 40.0)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .no_redirection_bitmap(true)
    .skip_taskbar(true)
    .always_on_bottom(true)
    .resizable(true)
    .visible(false);
    if let (Some(px), Some(py)) = (x, y) {
        builder = builder.position(px, py);
    }
    let win = builder.build().map_err(|e| e.to_string())?;
    let _ = win.show();
    Ok(())
}

#[tauri::command]
fn dashboard_float_close(app: AppHandle) {
    if let Some(win) = app.get_webview_window(FLOAT_LABEL) {
        let _ = win.close();
    }
}

#[tauri::command]
fn dashboard_float_set_pinned(pinned: bool, app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(FLOAT_LABEL) {
        win.set_always_on_bottom(pinned)
            .map_err(|e| e.to_string())?;
        win.set_always_on_top(false).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Desktop island window: transparent, borderless, always-on-top, shows the
// desktop files grouped by category with vertical paging.
// ---------------------------------------------------------------------------

const ISLAND_LABEL: &str = "desktop-island";

#[tauri::command]
async fn island_open(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(ISLAND_LABEL) {
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }
    // Position near the bottom-right corner of the primary monitor's work area.
    let (x, y) = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| {
            let scale = m.scale_factor();
            let wa = m.work_area();
            let w = wa.size.width as f64 / scale;
            let h = wa.size.height as f64 / scale;
            let px = wa.position.x as f64 / scale;
            let py = wa.position.y as f64 / scale;
            (px + w - 460.0, py + h - 580.0)
        })
        .unwrap_or((960.0, 400.0));

    let win = tauri::WebviewWindowBuilder::new(
        &app,
        ISLAND_LABEL,
        tauri::WebviewUrl::App("index.html?island=1".into()),
    )
    .title("DeskPilot 桌面整理")
    .inner_size(440.0, 520.0)
    .min_inner_size(320.0, 300.0)
    .position(x.max(0.0), y.max(0.0))
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .no_redirection_bitmap(true)
    .skip_taskbar(true)
    .always_on_top(true)
    .resizable(true)
    .visible(false)
    .build()
    .map_err(|e| e.to_string())?;
    let _ = win.show();
    Ok(())
}

#[tauri::command]
fn island_close(app: AppHandle) {
    if let Some(win) = app.get_webview_window(ISLAND_LABEL) {
        let _ = win.close();
    }
}

#[tauri::command]
fn island_set_on_top(on_top: bool, app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(ISLAND_LABEL) {
        win.set_always_on_top(on_top).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn island_set_size(width: f64, height: f64, app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(ISLAND_LABEL) {
        win.set_size(tauri::LogicalSize::new(
            width.clamp(260.0, 900.0),
            height.clamp(280.0, 1200.0),
        ))
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Move dropped files into `<desktop>/<label>/` (journaled, undoable).
#[tauri::command]
fn organizer_import_paths(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<ClassifyResult, String> {
    let _gate = state
        .organizer
        .gate
        .lock()
        .expect("organizer gate poisoned");
    let paths_ref = &state.organizer.paths;
    let desktop = organizer::default_desktop_dir();
    let journal = open_journal(paths_ref)?;
    organizer::classify::import_paths(&desktop, &paths, &journal).map_err(|e| e.to_string())
}

/// Open a file with its default application (or open a folder).
#[tauri::command]
fn open_path(path: String, app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err("文件不存在".into());
    }
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn reveal_path(path: String, app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .reveal_item_in_dir(Path::new(&path))
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Minimized "dynamic island" pill overlay
//
// A small transparent borderless window pinned to the top-center of the
// primary monitor. It appears when the main window is minimized (or hidden to
// the tray) and expands into a status panel on hover/click, mirroring the
// iOS dynamic-island interaction.
// ---------------------------------------------------------------------------

const PILL_LABEL: &str = "island-pill";
const PILL_COLLAPSED_W: f64 = 360.0;
const PILL_COLLAPSED_H: f64 = 56.0;

/// Top-right geometry of the primary monitor's work area (logical pixels).
fn pill_position(app: &AppHandle, width: f64) -> (f64, f64) {
    if let Ok(Some(m)) = app.primary_monitor() {
        let s = m.scale_factor();
        let wa = m.work_area();
        let left = wa.position.x as f64 / s;
        let top = wa.position.y as f64 / s;
        let w = wa.size.width as f64 / s;
        // Fixed to the top-right corner with a small margin.
        let x = left + w - width - 12.0;
        return (x.max(left), (top + 8.0).max(0.0));
    }
    (900.0, 8.0)
}

fn create_pill(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    if let Some(win) = app.get_webview_window(PILL_LABEL) {
        let _ = win.show();
        return Ok(win);
    }
    let (x, y) = pill_position(app, PILL_COLLAPSED_W);
    let win = tauri::WebviewWindowBuilder::new(
        app,
        PILL_LABEL,
        tauri::WebviewUrl::App("index.html?pill=1".into()),
    )
    .title("DeskPilot 灵动岛")
    .inner_size(PILL_COLLAPSED_W, PILL_COLLAPSED_H)
    .min_inner_size(240.0, 48.0)
    .position(x, y)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .no_redirection_bitmap(true)
    .skip_taskbar(true)
    .always_on_top(true)
    .resizable(true)
    .visible(false)
    .build()
    .map_err(|e| e.to_string())?;
    let _ = win.show();
    Ok(win)
}

#[tauri::command]
async fn island_pill_open(app: AppHandle) -> Result<(), String> {
    if let Some(state) = app.try_state::<AppState>() {
        state.pill_dismissed.store(false, Ordering::SeqCst);
    }
    create_pill(&app).map(|_| ())
}

#[tauri::command]
fn island_pill_dismiss(app: AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.pill_dismissed.store(true, Ordering::SeqCst);
    }
    if let Some(win) = app.get_webview_window(PILL_LABEL) {
        let _ = win.hide();
    }
}

#[tauri::command]
fn island_pill_resize(width: f64, height: f64, app: AppHandle) -> Result<(), String> {
    let w = width.clamp(260.0, 1000.0);
    let h = height.clamp(48.0, 800.0);
    if let Some(win) = app.get_webview_window(PILL_LABEL) {
        let (x, y) = pill_position(&app, w);
        win.set_size(tauri::LogicalSize::new(w, h))
            .map_err(|e| e.to_string())?;
        win.set_position(tauri::LogicalPosition::new(x, y))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Restore the main window from the pill (and let the monitor hide the pill).
#[tauri::command]
fn island_pill_restore(app: AppHandle) {
    show_window(&app);
    if let Some(state) = app.try_state::<AppState>() {
        state.pill_dismissed.store(false, Ordering::SeqCst);
    }
}

fn spawn_pill_monitor(app: &AppHandle) {
    let handle = app.clone();
    let _ = std::thread::Builder::new()
        .name("deskpilot-pill-monitor".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(350));
                let Some(main) = handle.get_webview_window("main") else {
                    continue;
                };
                // Show the pill whenever the main window is not on screen:
                // closed (hidden to tray) or minimized. Hide it again as soon
                // as the main window is visible.
                let minimized = main.is_minimized().unwrap_or(false);
                let visible = main.is_visible().unwrap_or(true);
                let should_show = minimized || !visible;
                let dismissed = handle
                    .try_state::<AppState>()
                    .map(|s| s.pill_dismissed.load(Ordering::SeqCst))
                    .unwrap_or(false);
                if !should_show
                    && dismissed
                    && let Some(state) = handle.try_state::<AppState>()
                {
                    state.pill_dismissed.store(false, Ordering::SeqCst);
                }
                let pill_visible = handle
                    .get_webview_window(PILL_LABEL)
                    .and_then(|w| w.is_visible().ok())
                    .unwrap_or(false);
                if should_show && !dismissed && !pill_visible {
                    let _ = create_pill(&handle);
                } else if !should_show
                    && pill_visible
                    && let Some(p) = handle.get_webview_window(PILL_LABEL)
                {
                    let _ = p.hide();
                }
            }
        });
}

fn show_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "显示 DeskPilot", true, None::<&str>)?;
    let hide = MenuItem::with_id(app, "hide", "隐藏到托盘", true, None::<&str>)?;
    let float = MenuItem::with_id(app, "float", "悬浮仪表盘", true, None::<&str>)?;
    let island = MenuItem::with_id(app, "island", "桌面整理悬浮窗", true, None::<&str>)?;
    let pill = MenuItem::with_id(app, "pill", "灵动岛胶囊", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &hide, &float, &island, &pill, &quit])?;

    TrayIconBuilder::with_id("deskpilot-tray")
        .icon(app.default_window_icon().cloned().expect("missing icon"))
        .tooltip("DeskPilot — 驾驭你的桌面")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_window(app),
            "hide" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
            }
            "float" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = dashboard_float_open(None, None, None, None, handle).await;
                });
            }
            "island" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = island_open(handle).await;
                });
            }
            "pill" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = island_pill_open(handle).await;
                });
            }
            "quit" => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.quitting.store(true, Ordering::SeqCst);
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "deskpilot=info,deskpilot_lib=info,warn".into()),
        )
        .try_init();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_window(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .skip_initial_state(FLOAT_LABEL)
                .skip_initial_state(ISLAND_LABEL)
                .skip_initial_state(PILL_LABEL)
                .with_denylist(&[FLOAT_LABEL, ISLAND_LABEL, PILL_LABEL])
                .build(),
        )
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let sys_info = SystemInfo::collect();
            let organizer_paths = OrganizerPaths::from_app(app.handle());
            app.manage(AppState {
                collector: Mutex::new(Collector::new()),
                processes: Mutex::new(ProcessMonitor::new()),
                poll_ms: AtomicU64::new(DEFAULT_POLL_MS),
                sys_info,
                quitting: AtomicBool::new(false),
                organizer: OrganizerState {
                    paths: organizer_paths,
                    gate: Mutex::new(()),
                },
                pill_dismissed: AtomicBool::new(false),
            });

            build_tray(app.handle())?;
            spawn_pill_monitor(app.handle());

            // Background sampler: owns its own thread so UI/IPC never blocks.
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("deskpilot-sampler".into())
                .spawn(move || {
                    loop {
                        let ms = handle.state::<AppState>().poll_ms.load(Ordering::Relaxed);
                        // Hidden/inactive sampling (5x slower) while the main
                        // window is not visible; uses the same lock-free path.
                        let visible = handle
                            .get_webview_window("main")
                            .and_then(|w| w.is_visible().ok())
                            .unwrap_or(true);
                        let delay = if visible {
                            Duration::from_millis(ms)
                        } else {
                            Duration::from_millis((ms * 5).min(30_000))
                        };
                        std::thread::sleep(delay);
                        let snapshot = {
                            let state = handle.state::<AppState>();
                            let mut collector =
                                state.collector.lock().expect("collector lock poisoned");
                            collector.sample()
                        };
                        let _ = handle.emit("metrics:tick", &snapshot);
                    }
                })
                .expect("failed to spawn sampler thread");

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let quitting = app
                    .try_state::<AppState>()
                    .map(|s| s.quitting.load(Ordering::SeqCst))
                    .unwrap_or(false);
                if !quitting {
                    // Close button hides to tray; quit from the tray menu.
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_system_info,
            get_metrics,
            get_processes,
            kill_process,
            set_poll_interval,
            export_processes_csv,
            get_autostart,
            set_autostart,
            hide_to_tray,
            show_main_window,
            organizer_overview,
            organizer_categories,
            organizer_scan,
            organizer_list_rules,
            organizer_save_rules,
            organizer_reset_rules,
            organizer_plan,
            organizer_execute,
            organizer_history,
            organizer_batch_ops,
            organizer_undo,
            organizer_export_rules,
            organizer_import_rules,
            files_detect,
            files_check_media,
            files_process_images,
            files_process_videos,
            files_zip_compress,
            files_zip_extract,
            files_rename_preview,
            files_rename_execute,
            organizer_classify_preview,
            organizer_classify_execute,
            cleanup_scan,
            cleanup_find_duplicates,
            cleanup_reveal,
            cleanup_trash,
            dashboard_float_open,
            dashboard_float_close,
            dashboard_float_set_pinned,
            island_open,
            island_close,
            island_set_on_top,
            island_set_size,
            island_pill_open,
            island_pill_dismiss,
            island_pill_resize,
            island_pill_restore,
            organizer_import_paths,
            open_path,
            reveal_path,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DeskPilot");
}
