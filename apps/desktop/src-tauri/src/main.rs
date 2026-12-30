#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bs_engine::{
    serve_local_api_with_shutdown, AppConfig, CoolingAction, EngineHandle, EngineStatus,
    LcdLayoutRequest, LcdWallpaperRequest, OverrideRequest, ProfileAction, RuleEvaluationResult,
    SimulationInput, ThermalHistoryResponse, UpdateCheckResult,
};
use bs_protocol::{DecorativeLightConfig, GearLightConfig, RgbEffectConfig};
use bs_telemetry::{HardwareSpecs, RunningProcess};
use bs_transport::{DiscoveredCooler, DriverDescriptor, GearPreset, StopResult};
use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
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
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostMessageW, RegisterClassW,
    TranslateMessage, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
    WINDOW_EX_STYLE, WM_APP, WM_HOTKEY, WM_POWERBROADCAST, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

struct SingleInstanceGuard(Arc<Mutex<Option<isize>>>);

struct ApiShutdown(Arc<tokio::sync::Notify>);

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
static EVENT_HWND: AtomicIsize = AtomicIsize::new(0);
static HOTKEYS_REGISTERED: AtomicBool = AtomicBool::new(false);

const WM_SYNC_HOTKEYS: u32 = WM_APP + 1;
const HOTKEY_SPECS: [(i32, u32); 5] = [
    (100, 0x30), // Ctrl+Alt+0 -> Auto
    (101, 0x31), // Ctrl+Alt+1 -> Gear 1
    (102, 0x32), // Ctrl+Alt+2 -> Gear 2
    (103, 0x33), // Ctrl+Alt+3 -> Gear 3
    (104, 0x34), // Ctrl+Alt+4 -> Gear 4
];

unsafe fn sync_hotkeys(hwnd: HWND, enabled: bool) {
    let currently = HOTKEYS_REGISTERED.load(Ordering::SeqCst);
    if enabled && !currently {
        let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        for (id, vk) in HOTKEY_SPECS {
            if let Err(e) = RegisterHotKey(hwnd, id, mods, vk) {
                warn!(hotkey_id = id, err = %e, "global hotkey registration skipped");
            }
        }
        HOTKEYS_REGISTERED.store(true, Ordering::SeqCst);
        info!("global hotkeys registered");
    } else if !enabled && currently {
        for (id, _) in HOTKEY_SPECS {
            let _ = UnregisterHotKey(hwnd, id);
        }
        HOTKEYS_REGISTERED.store(false, Ordering::SeqCst);
        info!("global hotkeys unregistered");
    }
}

fn request_sync_hotkeys(enabled: bool) {
    let raw = EVENT_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            let _ = PostMessageW(hwnd, WM_SYNC_HOTKEYS, WPARAM(enabled as usize), LPARAM(0));
        }
    }
}

unsafe extern "system" fn hidden_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SYNC_HOTKEYS => {
            sync_hotkeys(hwnd, wparam.0 != 0);
            LRESULT(0)
        }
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
                        // Dedicated OS event thread (not a Tokio worker); block briefly so fan-off transmits before sleep.
                        rt.block_on(eng.handle_system_suspend());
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

fn spawn_win32_event_window(
    engine: EngineHandle,
    rt: tokio::runtime::Handle,
    initial_hotkeys_enabled: bool,
) {
    let _ = EVENT_CTX.set((engine, rt));
    let _ = std::thread::Builder::new()
        .name("sb-win32-events".into())
        .spawn(move || unsafe {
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

            EVENT_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
            sync_hotkeys(hwnd, initial_hotkeys_enabled);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            sync_hotkeys(hwnd, false);
            EVENT_HWND.store(0, Ordering::SeqCst);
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

static EXPLICIT_EXIT: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
struct MainWindowGeometry {
    x: i32,
    y: i32,
    width: f64,
    height: f64,
}

static MAIN_LAST_GEOM: OnceLock<Mutex<Option<MainWindowGeometry>>> = OnceLock::new();
static WIDGET_LAST_POS: OnceLock<Mutex<Option<(i32, i32)>>> = OnceLock::new();

fn main_last_geom() -> &'static Mutex<Option<MainWindowGeometry>> {
    MAIN_LAST_GEOM.get_or_init(|| Mutex::new(None))
}

fn widget_last_pos() -> &'static Mutex<Option<(i32, i32)>> {
    WIDGET_LAST_POS.get_or_init(|| Mutex::new(None))
}

fn save_main_window_geometry(w: &tauri::Window) {
    if w.is_minimized().unwrap_or(false) {
        return;
    }
    let (Ok(pos), Ok(size)) = (w.outer_position(), w.inner_size()) else {
        return;
    };
    let scale = w.scale_factor().unwrap_or(1.0).max(0.5);
    let width = size.width as f64 / scale;
    let height = size.height as f64 / scale;
    if pos.x > -10000 && pos.y > -10000 && width >= 980.0 && height >= 640.0 {
        if let Ok(mut g) = main_last_geom().lock() {
            *g = Some(MainWindowGeometry {
                x: pos.x,
                y: pos.y,
                width,
                height,
            });
        }
    }
}

fn save_widget_position(pos: tauri::PhysicalPosition<i32>) {
    if pos.x > -10000 && pos.y > -10000 {
        if let Ok(mut g) = widget_last_pos().lock() {
            *g = Some((pos.x, pos.y));
        }
    }
}

fn ensure_main_window(app: &tauri::AppHandle) -> Result<tauri::WebviewWindow, String> {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(w);
    }

    let saved = main_last_geom().lock().ok().and_then(|g| *g);
    let built = match saved {
        Some(geom) => WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
            .title("SharkBox RS")
            .min_inner_size(980.0, 640.0)
            .resizable(true)
            .inner_size(geom.width, geom.height)
            .visible(false)
            .build(),
        None => WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
            .title("SharkBox RS")
            .min_inner_size(980.0, 640.0)
            .resizable(true)
            .inner_size(1200.0, 780.0)
            .center()
            .build(),
    };

    match built {
        Ok(w) => {
            if let Some(geom) = saved {
                let _ = w.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(
                    geom.x, geom.y,
                )));
                let _ = w.show();
            }
            let _ = w.set_focus();
            Ok(w)
        }
        Err(e) => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
                Ok(w)
            } else {
                Err(e.to_string())
            }
        }
    }
}

fn position_mini_widget(w: &tauri::WebviewWindow) {
    if let Some(mon) = w
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| w.primary_monitor().ok().flatten())
    {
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

fn ensure_mini_widget(app: &tauri::AppHandle) -> Result<tauri::WebviewWindow, String> {
    if let Some(w) = app.get_webview_window("widget") {
        let _ = w.show();
        let _ = w.set_always_on_top(true);
        let _ = w.emit("widget-visibility", true);
        return Ok(w);
    }

    let built = WebviewWindowBuilder::new(
        app,
        "widget",
        WebviewUrl::App("index.html?view=widget".into()),
    )
    .title("SharkBox RS Mini")
    .inner_size(264.0, 118.0)
    .resizable(false)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(true)
    .visible(false)
    .build();

    let w = match built {
        Ok(w) => w,
        Err(e) => {
            if let Some(existing) = app.get_webview_window("widget") {
                existing
            } else {
                return Err(e.to_string());
            }
        }
    };

    let saved = widget_last_pos().lock().ok().and_then(|g| *g);
    if let Some((x, y)) = saved {
        let _ = w.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(x, y)));
    } else {
        position_mini_widget(&w);
    }
    let _ = w.show();
    let _ = w.set_always_on_top(true);
    let _ = w.emit("widget-visibility", true);
    Ok(w)
}

fn destroy_mini_widget(app: &tauri::AppHandle) {
    if let Some(wg) = app.get_webview_window("widget") {
        if let Ok(pos) = wg.outer_position() {
            save_widget_position(pos);
        }
        let _ = wg.destroy();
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
    let cur = app
        .get_webview_window("widget")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    let next = visible.unwrap_or(!cur);
    if next {
        ensure_mini_widget(&app)?;
    } else {
        destroy_mini_widget(&app);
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
async fn pick_executable_files(
    app: tauri::AppHandle,
    engine: State<'_, EngineHandle>,
) -> Result<Vec<String>, String> {
    let is_en = engine.get_config().await.general.language == "en-US";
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
                            .map_err(|e| format!("Failed to open file dialog: {e}"))?;
                    let opts = FOS_FORCEFILESYSTEM
                        | FOS_FILEMUSTEXIST
                        | FOS_ALLOWMULTISELECT
                        | FOS_NOCHANGEDIR;
                    dialog.SetOptions(opts).map_err(|e| e.to_string())?;
                    dialog
                        .SetTitle(if is_en {
                            w!("Select executables to match (.exe)")
                        } else {
                            w!("选择要匹配的程序 (.exe)")
                        })
                        .map_err(|e| e.to_string())?;
                    let filters = [
                        COMDLG_FILTERSPEC {
                            pszName: if is_en {
                                w!("Executable (*.exe)")
                            } else {
                                w!("可执行程序 (*.exe)")
                            },
                            pszSpec: w!("*.exe"),
                        },
                        COMDLG_FILTERSPEC {
                            pszName: if is_en {
                                w!("All Files (*.*)")
                            } else {
                                w!("所有文件 (*.*)")
                            },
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
async fn pick_game_folder(
    app: tauri::AppHandle,
    engine: State<'_, EngineHandle>,
) -> Result<Option<String>, String> {
    let is_en = engine.get_config().await.general.language == "en-US";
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
                            .map_err(|e| format!("Failed to open folder dialog: {e}"))?;
                    let opts = FOS_FORCEFILESYSTEM
                        | FOS_PICKFOLDERS
                        | FOS_PATHMUSTEXIST
                        | FOS_NOCHANGEDIR;
                    dialog.SetOptions(opts).map_err(|e| e.to_string())?;
                    dialog
                        .SetTitle(if is_en {
                            w!("Select game or application folder")
                        } else {
                            w!("选择游戏或程序所在文件夹")
                        })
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
    ensure_main_window(&app)?;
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
    api_shutdown: State<'_, ApiShutdown>,
) -> Result<OkResponse, String> {
    tokio::task::spawn_blocking(bs_engine::relaunch_as_admin)
        .await
        .map_err(|e| e.to_string())??;
    api_shutdown.0.notify_waiters();
    engine.disconnect_device().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    instance_guard.release();
    EXPLICIT_EXIT.store(true, Ordering::SeqCst);
    let app_exit = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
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

fn quick_fan_off_override(handle: &EngineHandle) {
    let h = handle.clone();
    tauri::async_runtime::spawn(async move {
        h.apply_override(OverrideRequest {
            clear: Some(false),
            action: Some(ProfileAction {
                cooling: Some(CoolingAction::FanOff),
                ..Default::default()
            }),
            mode: Some("until_rule_change".into()),
            minutes: None,
        })
        .await;
    });
}

fn format_tray_temp(c: f32, temp_unit: &str) -> String {
    if temp_unit == "F" {
        format!("{:.0}°F", c * 9.0 / 5.0 + 32.0)
    } else {
        format!("{:.0}°C", c)
    }
}

fn format_tray_tooltip(st: &EngineStatus, lang: &str, temp_unit: &str) -> String {
    let is_en = lang == "en-US";
    if !st.device.connected {
        return if is_en {
            "SharkBox RS · Cooler Disconnected".to_string()
        } else {
            "SharkBox RS · 散热器未连接".to_string()
        };
    }
    let mut parts = Vec::new();
    if let Some(ref tel) = st.telemetry {
        if let Some(c) = tel.cpu_temp_c {
            parts.push(format!("CPU {}", format_tray_temp(c, temp_unit)));
        }
        if let Some(g) = tel.gpu_temp_c {
            parts.push(format!("GPU {}", format_tray_temp(g, temp_unit)));
        }
    }
    if let Some(rpm) = st.device.current_rpm {
        parts.push(format!("{rpm} RPM"));
    }
    if parts.is_empty() {
        if is_en {
            "SharkBox RS · Connected".to_string()
        } else {
            "SharkBox RS · 已连接".to_string()
        }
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
        if !start_minimized {
            notify_existing_instance(initial_cfg.general.api_port);
        }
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
    let api_shutdown = Arc::new(tokio::sync::Notify::new());
    let api_shutdown_bg = Arc::clone(&api_shutdown);
    let engine_bg = engine.clone();
    let engine_api = engine.clone();
    let engine_tray = engine.clone();
    let engine_tooltip = engine.clone();
    let engine_show = engine.clone();
    let engine_events = engine.clone();
    let engine_hotkeys = engine.clone();
    let engine_close = engine.clone();
    let engine_widget_init = engine.clone();

    tauri::Builder::default()
        .manage(instance_guard)
        .manage(ApiShutdown(api_shutdown))
        .manage(engine)
        .setup(move |app| {
            let show_widget_init = tauri::async_runtime::block_on(async {
                engine_widget_init.get_config().await.general.show_mini_widget_on_startup
            });
            // Create windows lazily: skip WebView2 creation entirely on --minimized startup.
            if !start_minimized {
                if let Err(e) = ensure_main_window(app.handle()) {
                    warn!("failed to create main window: {e}");
                }
            }
            if show_widget_init {
                if let Err(e) = ensure_mini_widget(app.handle()) {
                    warn!("failed to create mini widget: {e}");
                }
            }

            // Spawn background engine + local HTTP API + Win32 sleep/hotkey listener.
            tauri::async_runtime::spawn(async move {
                let gen_cfg = engine_api.get_config().await.general;
                let port = gen_cfg.api_port;
                let initial_hotkeys = gen_cfg.global_hotkeys_enabled;
                if gen_cfg.launch_on_startup
                    && (!gen_cfg.launch_as_admin || bs_engine::is_process_elevated())
                {
                    let as_admin = gen_cfg.launch_as_admin;
                    let start_min = gen_cfg.start_minimized;
                    tokio::task::spawn_blocking(move || {
                        if let Err(e) =
                            bs_engine::set_launch_on_startup(true, as_admin, start_min)
                        {
                            warn!("failed to sync startup registration: {e}");
                        }
                    });
                }
                let _bg = engine_bg.spawn_background();
                spawn_win32_event_window(
                    engine_events,
                    tokio::runtime::Handle::current(),
                    initial_hotkeys,
                );
                if let Err(e) = serve_local_api_with_shutdown(engine_api, port, api_shutdown_bg).await
                {
                    warn!("local HTTP API exited: {e}");
                }
            });

            // Dynamically register/unregister global hotkeys when config toggles.
            tauri::async_runtime::spawn(async move {
                let notifier = engine_hotkeys.hotkeys_notifier();
                loop {
                    notifier.notified().await;
                    let enabled = engine_hotkeys.get_config().await.general.global_hotkeys_enabled;
                    request_sync_hotkeys(enabled);
                }
            });

            // Restore & focus window when a secondary launch invokes POST /api/window/show.
            let show_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let notifier = engine_show.show_window_notifier();
                loop {
                    notifier.notified().await;
                    if let Err(e) = ensure_main_window(&show_handle) {
                        warn!("failed to show main window: {e}");
                    }
                }
            });

            // System tray menu
            let is_en_init = initial_cfg.general.language == "en-US";
            let show_i = MenuItem::with_id(
                app,
                "show",
                if is_en_init { "Open Main Window" } else { "显示主界面" },
                true,
                None::<&str>,
            )?;
            let widget_i = MenuItem::with_id(
                app,
                "widget",
                if is_en_init { "Toggle Mini Widget" } else { "显示/隐藏悬浮窗" },
                true,
                None::<&str>,
            )?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let auto_i = MenuItem::with_id(
                app,
                "auto",
                if is_en_init { "Auto Rules" } else { "自动规则模式" },
                true,
                None::<&str>,
            )?;
            let g1_i = MenuItem::with_id(
                app,
                "gear1",
                if is_en_init { "Gear 1 Quiet (1200 RPM)" } else { "1档 低噪 (1200 RPM)" },
                true,
                None::<&str>,
            )?;
            let g2_i = MenuItem::with_id(
                app,
                "gear2",
                if is_en_init { "Gear 2 Balanced (2134 RPM)" } else { "2档 平衡 (2134 RPM)" },
                true,
                None::<&str>,
            )?;
            let g3_i = MenuItem::with_id(
                app,
                "gear3",
                if is_en_init { "Gear 3 High (3067 RPM)" } else { "3档 强效 (3067 RPM)" },
                true,
                None::<&str>,
            )?;
            let g4_i = MenuItem::with_id(
                app,
                "gear4",
                if is_en_init { "Gear 4 Max (3534 RPM)" } else { "4档 超频 (3534 RPM)" },
                true,
                None::<&str>,
            )?;
            let off_i = MenuItem::with_id(
                app,
                "off",
                if is_en_init { "Fan Off (0 RPM)" } else { "停转 (0 RPM)" },
                true,
                None::<&str>,
            )?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let quit_i = MenuItem::with_id(
                app,
                "quit",
                if is_en_init { "Quit SharkBox RS" } else { "退出 SharkBox RS" },
                true,
                None::<&str>,
            )?;
            let menu = Menu::with_items(
                app,
                &[
                    &show_i, &widget_i, &sep1, &auto_i, &g1_i, &g2_i, &g3_i, &g4_i, &off_i,
                    &sep2, &quit_i,
                ],
            )?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip(if is_en_init {
                    "SharkBox RS · Starting..."
                } else {
                    "SharkBox RS · 初始化中..."
                })
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show" => {
                        if let Err(e) = ensure_main_window(app) {
                            warn!("failed to open main window from tray: {e}");
                        }
                    }
                    "widget" => {
                        if app.get_webview_window("widget").is_some() {
                            destroy_mini_widget(app);
                        } else if let Err(e) = ensure_mini_widget(app) {
                            warn!("failed to open mini widget from tray: {e}");
                        }
                    }
                    "auto" => quick_gear_override(&engine_tray, None),
                    "gear1" => quick_gear_override(&engine_tray, Some(1)),
                    "gear2" => quick_gear_override(&engine_tray, Some(2)),
                    "gear3" => quick_gear_override(&engine_tray, Some(3)),
                    "gear4" => quick_gear_override(&engine_tray, Some(4)),
                    "off" => quick_fan_off_override(&engine_tray),
                    "quit" => {
                        info!("quitting SharkBox RS via tray menu");
                        EXPLICIT_EXIT.store(true, Ordering::SeqCst);
                        let h = engine_tray.clone();
                        let app_handle = app.clone();
                        tauri::async_runtime::spawn(async move {
                            h.finalize_active_session().await;
                            app_handle.exit(0);
                        });
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                    | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } => {
                        if let Err(e) = ensure_main_window(tray.app_handle()) {
                            warn!("failed to open main window from tray icon: {e}");
                        }
                    }
                    _ => {}
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let tray = tray_builder.build(app)?;

            // Dynamic tray tooltip, active indicator & localized menu updater (every 2s).
            let gear_items = [g1_i.clone(), g2_i.clone(), g3_i.clone(), g4_i.clone()];
            tauri::async_runtime::spawn(async move {
                let mut last_tip = String::new();
                let mut last_menu_sig: (String, Vec<(u8, u16)>, String) =
                    (String::new(), Vec::new(), String::new());
                loop {
                    let cfg = engine_tooltip.get_config().await;
                    let lang = cfg.general.language;
                    let temp_unit = cfg.general.temp_unit;
                    let is_en = lang == "en-US";
                    let st = engine_tooltip.status().await;

                    let tip = format_tray_tooltip(&st, &lang, &temp_unit);
                    if tip != last_tip {
                        let _ = tray.set_tooltip(Some(&tip));
                        last_tip = tip;
                    }

                    let active_key = match st.evaluation.as_ref() {
                        Some(ev) if ev.manual_override_active => {
                            match ev.resolved_action.cooling.as_ref() {
                                Some(CoolingAction::Gear(g)) => format!("g{g}"),
                                Some(CoolingAction::FanOff) => "off".to_string(),
                                _ => "manual".to_string(),
                            }
                        }
                        _ => "auto".to_string(),
                    };
                    let cur_gears: Vec<(u8, u16)> =
                        st.effective_gears.iter().map(|g| (g.gear, g.rpm)).collect();
                    let cur_sig = (lang.clone(), cur_gears.clone(), active_key.clone());
                    if cur_sig != last_menu_sig {
                        let mark = |k: &str| if active_key == k { "● " } else { "" };
                        let _ = show_i.set_text(if is_en { "Open Main Window" } else { "显示主界面" });
                        let _ = widget_i.set_text(if is_en { "Toggle Mini Widget" } else { "显示/隐藏悬浮窗" });
                        let _ = auto_i.set_text(format!(
                            "{}{}",
                            mark("auto"),
                            if is_en { "Auto Rules" } else { "自动规则模式" }
                        ));
                        for g in &st.effective_gears {
                            if let Some(item) =
                                gear_items.get((g.gear.saturating_sub(1)) as usize)
                            {
                                let prefix = mark(&format!("g{}", g.gear));
                                let text = if is_en {
                                    format!("{prefix}Gear {} {} ({} RPM)", g.gear, g.label_en, g.rpm)
                                } else {
                                    format!("{prefix}{}档 {} ({} RPM)", g.gear, g.label_zh, g.rpm)
                                };
                                let _ = item.set_text(text);
                            }
                        }
                        let _ = off_i.set_text(format!(
                            "{}{}",
                            mark("off"),
                            if is_en { "Fan Off (0 RPM)" } else { "停转 (0 RPM)" }
                        ));
                        let _ = quit_i.set_text(if is_en { "Quit SharkBox RS" } else { "退出 SharkBox RS" });
                        last_menu_sig = cur_sig;
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            });

            Ok(())
        })
        .on_window_event(move |window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "widget" {
                    if let Ok(pos) = window.outer_position() {
                        save_widget_position(pos);
                    }
                    return;
                }
                let close_to_tray = tauri::async_runtime::block_on(async {
                    engine_close.get_config().await.general.close_to_tray
                });
                if close_to_tray {
                    save_main_window_geometry(window);
                    // Allow window destruction so WebView2 subprocesses exit cleanly;
                    // RunEvent::ExitRequested keeps the pure Rust tray host alive.
                } else {
                    EXPLICIT_EXIT.store(true, Ordering::SeqCst);
                    let h = engine_close.clone();
                    let app_handle = window.app_handle().clone();
                    api.prevent_close();
                    tauri::async_runtime::spawn(async move {
                        h.finalize_active_session().await;
                        app_handle.exit(0);
                    });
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
        .build(tauri::generate_context!())
        .expect("error while building SharkBox RS")
        .run(|_app_handle, event| {
            if let RunEvent::ExitRequested { code, api, .. } = event {
                if code.is_none() && !EXPLICIT_EXIT.load(Ordering::SeqCst) {
                    api.prevent_exit();
                }
            }
        });
}
