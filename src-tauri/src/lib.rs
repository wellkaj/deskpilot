use deskpilot_core::collector::{Collector, MetricsSnapshot, SystemInfo};
use deskpilot_core::process::{ProcessError, ProcessInfo, ProcessKillOutcome, ProcessMonitor};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_autostart::ManagerExt;

const DEFAULT_POLL_MS: u64 = 1500;

struct AppState {
    collector: Mutex<Collector>,
    processes: Mutex<ProcessMonitor>,
    poll_ms: AtomicU64,
    sys_info: SystemInfo,
    quitting: AtomicBool,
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
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &hide, &quit])?;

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
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let sys_info = SystemInfo::collect();
            app.manage(AppState {
                collector: Mutex::new(Collector::new()),
                processes: Mutex::new(ProcessMonitor::new()),
                poll_ms: AtomicU64::new(DEFAULT_POLL_MS),
                sys_info,
                quitting: AtomicBool::new(false),
            });

            build_tray(app.handle())?;

            // Background sampler: owns its own thread so UI/IPC never blocks.
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("deskpilot-sampler".into())
                .spawn(move || {
                    loop {
                        let ms = handle.state::<AppState>().poll_ms.load(Ordering::Relaxed);
                        std::thread::sleep(Duration::from_millis(ms));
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running DeskPilot");
}
