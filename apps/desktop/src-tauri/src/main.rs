#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bs_engine::{
    serve_local_api, AppConfig, CoolingAction, EngineHandle, EngineStatus, LcdLayoutRequest,
    LcdWallpaperRequest, OverrideRequest, ProfileAction, RuleEvaluationResult, SimulationInput,
    ThermalHistoryResponse, UpdateCheckResult,
};
use bs_protocol::{DecorativeLightConfig, GearLightConfig, RgbEffectConfig};
use bs_telemetry::{HardwareSpecs, RunningProcess};
use bs_transport::{DiscoveredCooler, DriverDescriptor, GearPreset, StopResult};
use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, State, WindowEvent};
use tracing::{info, warn};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
    FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    TranslateMessage, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
    WINDOW_EX_STYLE, WM_HOTKEY, WM_POWERBROADCAST, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

struct SingleInstanceGuard(Arc<Mutex<Option<isize>>>);

impl SingleInstanceGuard {
    fn release(&self) {
        if let Ok(mut g) = self.0.lock() {
            if let Some(raw) = g.take() {
                unsafe {
                    let _ = CloseHandle(HANDLE(raw as *mut core::ffi::c_void));
                }
            }
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        self.release();
    }
}

fn acquire_single_instance(is_handoff: bool) -> Option<SingleInstanceGuard> {
    let attempts = if is_handoff { 20 } else { 1 };
    for _ in 0..attempts {
        unsafe {
            match CreateMutexW(None, false, w!("Local\\SharkBoxRS_SingleInstance")) {
                Ok(handle) => {
                    if GetLastError() == ERROR_ALREADY_EXISTS {
                        let _ = CloseHandle(handle);
                        if is_handoff {
                            std::thread::sleep(Duration::from_millis(100));
                            continue;
                        }
                        return None;
                    }
                    return Some(SingleInstanceGuard(Arc::new(Mutex::new(Some(
                        handle.0 as isize,
                    )))));
                }
                Err(_) => {
                    if is_handoff {
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                    return None;
                }
            }
        }
    }
    None
}

fn notify_existing_instance(port: u16) {
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
        let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
        let req = format!(
            "POST /api/window/show HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\n\r\n"
        );
        let _ = stream.write_all(req.as_bytes());
    }
}

static EVENT_CTX: OnceLock<(EngineHandle, tokio::runtime::Handle)> = OnceLock::new();

unsafe extern "system" fn hidden_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            if let Some((engine, rt)) = EVENT_CTX.get() {
                let id = wparam.0 as i32;
                let eng = engine.clone();
                rt.spawn(async move {
                    if !eng.get_config().await.general.global_hotkeys_enabled {
                        return;
                    }
                    match id {
                        100 => {
                            eng.apply_override(OverrideRequest {
                                clear: Some(true),
                                action: None,
                                mode: None,
                                minutes: None,
                            })
                            .await;
                        }
                        101..=104 => {
                            let gear = (id - 100) as u8;
                            eng.apply_override(OverrideRequest {
                                clear: Some(false),
                                action: Some(ProfileAction {
                                    cooling: Some(CoolingAction::Gear(gear)),
                                    ..Default::default()
                                }),
                                mode: Some("until_rule_change".into()),
                                minutes: None,
                            })
                            .await;
                        }
                        _ => {}
                    }
                });
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            if let Some((engine, rt)) = EVENT_CTX.get() {
                let event = wparam.0 as u32;
                let eng = engine.clone();
                match event {
                    PBT_APMSUSPEND => {
                        rt.spawn(async move {
                            eng.handle_system_suspend().await;
                        });
                    }
                    PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => {
                        rt.spawn(async move {
                            eng.handle_system_resume().await;
                        });
                    }
                    _ => {}
                }
            }
            LRESULT(1)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn spawn_win32_event_window(engine: EngineHandle, rt: tokio::runtime::Handle) {
    let _ = EVENT_CTX.set((engine, rt));
    let _ = std::thread::Builder::new()
        .name("sb-win32-events".into())
        .spawn(|| unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let class_name = w!("SharkBoxRS_HiddenEventWindow");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(hidden_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            // Must be a top-level hidden window (NOT HWND_MESSAGE) to receive WM_POWERBROADCAST.
            let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class_name,
                w!("SharkBoxRS Events"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                0,
                0,
                HWND::default(),
                None,
                hinst,
                None,
            ) else {
                warn!("failed to create hidden Win32 event window");
                return;
            };

            let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
            let keys: [(i32, u32); 5] = [
                (100, 0x30), // Ctrl+Alt+0 -> Auto
                (101, 0x31), // Ctrl+Alt+1 -> Gear 1
                (102, 0x32), // Ctrl+Alt+2 -> Gear 2
                (103, 0x33), // Ctrl+Alt+3 -> Gear 3
                (104, 0x34), // Ctrl+Alt+4 -> Gear 4
            ];
            for (id, vk) in keys {
                if let Err(e) = RegisterHotKey(hwnd, id, mods, vk) {
                    warn!(hotkey_id = id, err = %e, "global hotkey registration skipped");
                }
            }

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            for (id, _) in keys {
                let _ = UnregisterHotKey(hwnd, id);
            }
        });
}

#[derive(Serialize)]
struct OkResponse {
    ok: bool,
}

#[tauri::command]
async fn get_status(engine: State<'_, EngineHandle>) -> Result<EngineStatus, String> {
    Ok(engine.status().await)
}

#[tauri::command]
async fn get_specs(engine: State<'_, EngineHandle>) -> Result<Option<HardwareSpecs>, String> {
    Ok(engine.hardware_specs().await)
}

#[tauri::command]
async fn get_config(engine: State<'_, EngineHandle>) -> Result<AppConfig, String> {
    Ok(engine.get_config().await)
}

#[tauri::command]
async fn save_config(
    engine: State<'_, EngineHandle>,
    config: AppConfig,
) -> Result<AppConfig, String> {
    engine.update_config(config).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_processes(engine: State<'_, EngineHandle>) -> Result<Vec<RunningProcess>, String> {
    Ok(engine.list_processes().await)
}

#[tauri::command]
async fn get_game_dirs(engine: State<'_, EngineHandle>) -> Result<Vec<String>, String> {
    Ok(engine.detected_game_dirs())
}

#[tauri::command]
async fn simulate_rules(
    engine: State<'_, EngineHandle>,
    sim: SimulationInput,
) -> Result<RuleEvaluationResult, String> {
    Ok(engine.simulate(sim).await)
}

#[tauri::command]
async fn apply_override(
    engine: State<'_, EngineHandle>,
    req: OverrideRequest,
) -> Result<OkResponse, String> {
    engine.apply_override(req).await;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn reconnect_device(engine: State<'_, EngineHandle>) -> Result<OkResponse, String> {
    engine.try_connect().await?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn list_drivers(engine: State<'_, EngineHandle>) -> Result<Vec<DriverDescriptor>, String> {
    Ok(engine.list_drivers())
}

#[tauri::command]
async fn discover_coolers(
    engine: State<'_, EngineHandle>,
    scan_secs: Option<u64>,
) -> Result<Vec<DiscoveredCooler>, String> {
    Ok(engine.discover_coolers(scan_secs.unwrap_or(4)).await)
}

#[tauri::command]
async fn connect_device(
    engine: State<'_, EngineHandle>,
    device_id: String,
    save_preference: Option<bool>,
) -> Result<OkResponse, String> {
    engine
        .connect_device(device_id, save_preference.unwrap_or(true))
        .await?;
    Ok(OkResponse { ok: true })
}

fn position_mini_widget(w: &tauri::WebviewWindow) {
    if let Ok(Some(mon)) = w.current_monitor().or_else(|_| w.primary_monitor()) {
        let size = mon.size();
        let pos = mon.position();
        let scale = mon.scale_factor();
        let ww = (264.0 * scale) as i32;
        let wh = (118.0 * scale) as i32;
        let margin_r = (20.0 * scale) as i32;
        let margin_b = (64.0 * scale) as i32;
        let x = pos.x + (size.width as i32 - ww - margin_r).max(0);
        let y = pos.y + (size.height as i32 - wh - margin_b).max(0);
        let _ = w.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(x, y)));
    }
}

#[tauri::command]
async fn get_thermal_history(
    engine: State<'_, EngineHandle>,
    minutes: Option<u32>,
) -> Result<ThermalHistoryResponse, String> {
    Ok(engine.thermal_history(minutes.unwrap_or(30)).await)
}

#[tauri::command]
async fn toggle_manual_session(
    engine: State<'_, EngineHandle>,
    label: Option<String>,
) -> Result<ThermalHistoryResponse, String> {
    Ok(engine.toggle_manual_session(label).await)
}

#[tauri::command]
async fn clear_thermal_sessions(engine: State<'_, EngineHandle>) -> Result<OkResponse, String> {
    engine.clear_thermal_sessions().await;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn toggle_mini_widget(
    app: tauri::AppHandle,
    visible: Option<bool>,
) -> Result<bool, String> {
    let w = app
        .get_webview_window("widget")
        .ok_or_else(|| "mini widget window not found".to_string())?;
    let cur = w.is_visible().unwrap_or(false);
    let next = visible.unwrap_or(!cur);
    if next {
        if !cur {
            position_mini_widget(&w);
        }
        let _ = w.show();
        let _ = w.set_always_on_top(true);
    } else {
        let _ = w.hide();
    }
    Ok(next)
}

#[tauri::command]
async fn is_mini_widget_visible(app: tauri::AppHandle) -> Result<bool, String> {
    Ok(app
        .get_webview_window("widget")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false))
}

struct ComStaGuard;
impl Drop for ComStaGuard {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

const HRESULT_ERROR_CANCELLED: i32 = 0x8007_04C7u32 as i32;

#[tauri::command]
async fn pick_executable_files(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    let owner_raw = app
        .get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("sb-file-dialog".into())
        .spawn(move || {
            let res = (|| -> Result<Vec<String>, String> {
                unsafe {
                    let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    let _guard = hr.is_ok().then_some(ComStaGuard);
                    let dialog: IFileOpenDialog =
                        CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                            .map_err(|e| format!("无法打开文件选择对话框: {e}"))?;
                    let opts = FOS_FORCEFILESYSTEM
                        | FOS_FILEMUSTEXIST
                        | FOS_ALLOWMULTISELECT
                        | FOS_NOCHANGEDIR;
                    dialog.SetOptions(opts).map_err(|e| e.to_string())?;
                    dialog
                        .SetTitle(w!("选择要匹配的程序 (.exe)"))
                        .map_err(|e| e.to_string())?;
                    let filters = [
                        COMDLG_FILTERSPEC {
                            pszName: w!("可执行程序 (*.exe)"),
                            pszSpec: w!("*.exe"),
                        },
                        COMDLG_FILTERSPEC {
                            pszName: w!("所有文件 (*.*)"),
                            pszSpec: w!("*.*"),
                        },
                    ];
                    let _ = dialog.SetFileTypes(&filters);
                    let owner = owner_raw
                        .map(|r| HWND(r as *mut core::ffi::c_void))
                        .unwrap_or_default();
                    if let Err(e) = dialog.Show(owner) {
                        if e.code().0 == HRESULT_ERROR_CANCELLED {
                            return Ok(Vec::new());
                        }
                        return Err(e.to_string());
                    }
                    let results = dialog.GetResults().map_err(|e| e.to_string())?;
                    let count = results.GetCount().map_err(|e| e.to_string())?;
                    let mut names = Vec::new();
                    let mut seen = std::collections::HashSet::new();
                    for i in 0..count {
                        let item = results.GetItemAt(i).map_err(|e| e.to_string())?;
                        let pw = item
                            .GetDisplayName(SIGDN_FILESYSPATH)
                            .map_err(|e| e.to_string())?;
                        let full = pw.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(pw.0 as *const core::ffi::c_void));
                        if let Some(fname) = std::path::Path::new(&full)
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                        {
                            let key = fname.to_ascii_lowercase();
                            if !fname.is_empty() && seen.insert(key) {
                                names.push(fname);
                            }
                        }
                    }
                    Ok(names)
                }
            })();
            let _ = tx.send(res);
        })
        .map_err(|e| e.to_string())?;
    rx.await.map_err(|_| "文件选择线程意外结束".to_string())?
}

#[tauri::command]
async fn pick_game_folder(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let owner_raw = app
        .get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("sb-folder-dialog".into())
        .spawn(move || {
            let res = (|| -> Result<Option<String>, String> {
                unsafe {
                    let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    let _guard = hr.is_ok().then_some(ComStaGuard);
                    let dialog: IFileOpenDialog =
                        CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                            .map_err(|e| format!("无法打开文件夹选择对话框: {e}"))?;
                    let opts = FOS_FORCEFILESYSTEM
                        | FOS_PICKFOLDERS
                        | FOS_PATHMUSTEXIST
                        | FOS_NOCHANGEDIR;
                    dialog.SetOptions(opts).map_err(|e| e.to_string())?;
                    dialog
                        .SetTitle(w!("选择游戏或程序所在文件夹"))
                        .map_err(|e| e.to_string())?;
                    let owner = owner_raw
                        .map(|r| HWND(r as *mut core::ffi::c_void))
                        .unwrap_or_default();
                    if let Err(e) = dialog.Show(owner) {
                        if e.code().0 == HRESULT_ERROR_CANCELLED {
                            return Ok(None);
                        }
                        return Err(e.to_string());
                    }
                    let item = dialog.GetResult().map_err(|e| e.to_string())?;
                    let pw = item
                        .GetDisplayName(SIGDN_FILESYSPATH)
                        .map_err(|e| e.to_string())?;
                    let full = pw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pw.0 as *const core::ffi::c_void));
                    let trimmed = full.trim_end_matches(['\\', '/']);
                    if trimmed.is_empty() {
                        Ok(None)
                    } else {
                        Ok(Some(format!(r"{trimmed}\**")))
                    }
                }
            })();
            let _ = tx.send(res);
        })
        .map_err(|e| e.to_string())?;
    rx.await.map_err(|_| "文件夹选择线程意外结束".to_string())?
}

#[tauri::command]
async fn show_main_window(app: tauri::AppHandle) -> Result<OkResponse, String> {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn sync_device_gears(engine: State<'_, EngineHandle>) -> Result<Vec<GearPreset>, String> {
    engine.sync_device_gears().await
}

#[tauri::command]
async fn stop_conflicts(engine: State<'_, EngineHandle>) -> Result<Vec<StopResult>, String> {
    Ok(engine.stop_conflicts().await)
}

#[tauri::command]
async fn set_rgb_direct(
    engine: State<'_, EngineHandle>,
    switch: Option<bool>,
    effect: Option<RgbEffectConfig>,
) -> Result<OkResponse, String> {
    engine.set_rgb_direct(switch, effect).await?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn set_decorative_light(
    engine: State<'_, EngineHandle>,
    config: DecorativeLightConfig,
) -> Result<OkResponse, String> {
    engine.set_decorative_light_direct(config).await?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn set_gear_light(
    engine: State<'_, EngineHandle>,
    config: GearLightConfig,
) -> Result<OkResponse, String> {
    engine.set_gear_light_direct(config).await?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn set_lcd_direct(
    engine: State<'_, EngineHandle>,
    on: bool,
) -> Result<OkResponse, String> {
    engine.set_lcd_direct(on).await?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn apply_lcd_layout(
    engine: State<'_, EngineHandle>,
    req: LcdLayoutRequest,
) -> Result<OkResponse, String> {
    engine.apply_lcd_layout(req).await?;
    Ok(OkResponse { ok: true })
}

#[derive(Serialize)]
struct WallpaperUploadStartResp {
    ok: bool,
    total_frames: usize,
}

#[tauri::command]
async fn upload_lcd_wallpaper(
    engine: State<'_, EngineHandle>,
    req: LcdWallpaperRequest,
) -> Result<WallpaperUploadStartResp, String> {
    let total_frames = engine.start_lcd_wallpaper_upload(req).await?;
    Ok(WallpaperUploadStartResp {
        ok: true,
        total_frames,
    })
}

#[tauri::command]
async fn check_for_updates(engine: State<'_, EngineHandle>) -> Result<UpdateCheckResult, String> {
    engine.check_for_updates().await
}

#[tauri::command]
async fn get_diagnostics(engine: State<'_, EngineHandle>) -> Result<serde_json::Value, String> {
    Ok(engine.diagnostics_report().await)
}

#[tauri::command]
fn open_external_url(url: String) -> Result<OkResponse, String> {
    if !url.starts_with("https://") {
        return Err("only https:// URLs are allowed".into());
    }
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn restart_as_admin(
    app: tauri::AppHandle,
    engine: State<'_, EngineHandle>,
    instance_guard: State<'_, SingleInstanceGuard>,
) -> Result<OkResponse, String> {
    tokio::task::spawn_blocking(bs_engine::relaunch_as_admin)
        .await
        .map_err(|e| e.to_string())??;
    engine.disconnect_device().await;
    instance_guard.release();
    let app_exit = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(80)).await;
        app_exit.exit(0);
    });
    Ok(OkResponse { ok: true })
}

fn quick_gear_override(handle: &EngineHandle, gear: Option<u8>) {
    let h = handle.clone();
    tauri::async_runtime::spawn(async move {
        match gear {
            None => {
                h.apply_override(OverrideRequest {
                    clear: Some(true),
                    action: None,
                    mode: None,
                    minutes: None,
                })
                .await;
            }
            Some(g) => {
                h.apply_override(OverrideRequest {
                    clear: Some(false),
                    action: Some(ProfileAction {
                        cooling: Some(CoolingAction::Gear(g)),
                        ..Default::default()
                    }),
                    mode: Some("until_rule_change".into()),
                    minutes: None,
                })
                .await;
            }
        }
    });
}

fn format_tray_tooltip(st: &EngineStatus) -> String {
    if !st.device.connected {
        return "SharkBox RS · 散热器未连接".to_string();
    }
    let mut parts = Vec::new();
    if let Some(ref tel) = st.telemetry {
        if let Some(c) = tel.cpu_temp_c {
            parts.push(format!("CPU {:.0}°C", c));
        }
        if let Some(g) = tel.gpu_temp_c {
            parts.push(format!("GPU {:.0}°C", g));
        }
    }
    if let Some(rpm) = st.device.current_rpm {
        parts.push(format!("{rpm} RPM"));
    }
    if parts.is_empty() {
        "SharkBox RS · 已连接".to_string()
    } else {
        format!("SharkBox RS · {}", parts.join(" | "))
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let is_handoff = args.iter().any(|a| a == "--elevated-handoff");
    let start_minimized = args.iter().any(|a| a == "--minimized");

    let cfg_path = AppConfig::default_path();
    let initial_cfg = AppConfig::load_or_default(&cfg_path);

    let Some(instance_guard) = acquire_single_instance(is_handoff) else {
        notify_existing_instance(initial_cfg.general.api_port);
        return;
    };

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let engine = EngineHandle::new(cfg_path);
    let engine_bg = engine.clone();
    let engine_api = engine.clone();
    let engine_tray = engine.clone();
    let engine_tooltip = engine.clone();
    let engine_show = engine.clone();
    let engine_events = engine.clone();
    let engine_close = engine.clone();
    let engine_widget_init = engine.clone();

    tauri::Builder::default()
        .manage(instance_guard)
        .manage(engine)
        .setup(move |app| {
            let show_widget_init = tauri::async_runtime::block_on(async {
                engine_widget_init.get_config().await.general.show_mini_widget_on_startup
            });
            // Always center main window on startup (and before first restore from --minimized).
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.center();
                if start_minimized {
                    let _ = w.hide();
                }
            }
            if show_widget_init {
                if let Some(wg) = app.get_webview_window("widget") {
                    position_mini_widget(&wg);
                    let _ = wg.show();
                    let _ = wg.set_always_on_top(true);
                }
            }

            // Spawn background engine + local HTTP API + Win32 sleep/hotkey listener.
            tauri::async_runtime::spawn(async move {
                let port = engine_api.get_config().await.general.api_port;
                let _bg = engine_bg.spawn_background();
                spawn_win32_event_window(engine_events, tokio::runtime::Handle::current());
                if let Err(e) = serve_local_api(engine_api, port).await {
                    warn!("local HTTP API exited: {e}");
                }
            });

            // Restore & focus window when a secondary launch invokes POST /api/window/show.
            let show_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let notifier = engine_show.show_window_notifier();
                loop {
                    notifier.notified().await;
                    if let Some(w) = show_handle.get_webview_window("main") {
                        let _ = w.unminimize();
                        let _ = w.show();
                        let _ = w.set_focus();
                    }
                }
            });

            // System tray menu
            let show_i = MenuItem::with_id(app, "show", "显示主界面", true, None::<&str>)?;
            let widget_i = MenuItem::with_id(app, "widget", "显示/隐藏悬浮窗", true, None::<&str>)?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let auto_i = MenuItem::with_id(app, "auto", "自动规则模式", true, None::<&str>)?;
            let g1_i = MenuItem::with_id(app, "gear1", "1档 低噪 (1200 RPM)", true, None::<&str>)?;
            let g2_i = MenuItem::with_id(app, "gear2", "2档 平衡 (2134 RPM)", true, None::<&str>)?;
            let g3_i = MenuItem::with_id(app, "gear3", "3档 强效 (3067 RPM)", true, None::<&str>)?;
            let g4_i = MenuItem::with_id(app, "gear4", "4档 超频 (3534 RPM)", true, None::<&str>)?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let quit_i = MenuItem::with_id(app, "quit", "退出 SharkBox RS", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[&show_i, &widget_i, &sep1, &auto_i, &g1_i, &g2_i, &g3_i, &g4_i, &sep2, &quit_i],
            )?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("SharkBox RS · 初始化中...")
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "widget" => {
                        if let Some(wg) = app.get_webview_window("widget") {
                            if wg.is_visible().unwrap_or(false) {
                                let _ = wg.hide();
                            } else {
                                position_mini_widget(&wg);
                                let _ = wg.show();
                                let _ = wg.set_always_on_top(true);
                            }
                        }
                    }
                    "auto" => quick_gear_override(&engine_tray, None),
                    "gear1" => quick_gear_override(&engine_tray, Some(1)),
                    "gear2" => quick_gear_override(&engine_tray, Some(2)),
                    "gear3" => quick_gear_override(&engine_tray, Some(3)),
                    "gear4" => quick_gear_override(&engine_tray, Some(4)),
                    "quit" => {
                        info!("quitting SharkBox RS via tray menu");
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
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let tray = tray_builder.build(app)?;

            // Dynamic tray tooltip & gear RPM menu updater (every 2s).
            let gear_items = [g1_i.clone(), g2_i.clone(), g3_i.clone(), g4_i.clone()];
            tauri::async_runtime::spawn(async move {
                let mut last_tip = String::new();
                let mut last_gears: Vec<(u8, u16)> = Vec::new();
                loop {
                    let st = engine_tooltip.status().await;
                    let tip = format_tray_tooltip(&st);
                    if tip != last_tip {
                        let _ = tray.set_tooltip(Some(&tip));
                        last_tip = tip;
                    }
                    let cur_gears: Vec<(u8, u16)> =
                        st.effective_gears.iter().map(|g| (g.gear, g.rpm)).collect();
                    if !cur_gears.is_empty() && cur_gears != last_gears {
                        for g in &st.effective_gears {
                            if let Some(item) =
                                gear_items.get((g.gear.saturating_sub(1)) as usize)
                            {
                                let _ = item.set_text(format!(
                                    "{}档 {} ({} RPM)",
                                    g.gear, g.label_zh, g.rpm
                                ));
                            }
                        }
                        last_gears = cur_gears;
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            });

            Ok(())
        })
        .on_window_event(move |window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "widget" {
                    api.prevent_close();
                    let _ = window.hide();
                    return;
                }
                let close_to_tray = tauri::async_runtime::block_on(async {
                    engine_close.get_config().await.general.close_to_tray
                });
                if close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    window.app_handle().exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            get_specs,
            get_config,
            save_config,
            list_processes,
            get_game_dirs,
            simulate_rules,
            apply_override,
            reconnect_device,
            list_drivers,
            discover_coolers,
            connect_device,
            sync_device_gears,
            stop_conflicts,
            set_rgb_direct,
            set_decorative_light,
            set_gear_light,
            set_lcd_direct,
            apply_lcd_layout,
            upload_lcd_wallpaper,
            check_for_updates,
            get_diagnostics,
            get_thermal_history,
            toggle_manual_session,
            clear_thermal_sessions,
            toggle_mini_widget,
            is_mini_widget_visible,
            show_main_window,
            pick_executable_files,
            pick_game_folder,
            open_external_url,
            restart_as_admin,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SharkBox RS");
}
