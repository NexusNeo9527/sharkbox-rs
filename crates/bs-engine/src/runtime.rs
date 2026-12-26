use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bs_protocol::{
    encode_rgba_to_rgb565_be, CoolingConfig, DecorativeLightConfig, GearLightConfig, LcdShowItem,
    Request, RgbEffectConfig, LCD_DEFAULT_SLOT_X, LCD_DEFAULT_SLOT_Y, LCD_IMAGE_BYTE_LEN,
    LCD_SCREEN_HEIGHT, LCD_SCREEN_WIDTH, LONG_FRAME_MAX_CHUNK,
};
use bs_telemetry::{
    scan_game_directories, AudioSpectrumMonitor, HardwareSpecs, PowerStatus, ProcessMonitor,
    RunningProcess, TelemetryCollector, TelemetrySnapshot,
};
use bs_transport::{
    detect_official_conflicts, stop_official_conflicts, ConflictingProcess, CoolerClient,
    DeviceSnapshot, StopResult, TransportKind, TransportPreference, UsbHotplugEvent,
    UsbHotplugWatcher,
};
use chrono::{Local, Timelike};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, Mutex, Notify, RwLock};
use tracing::{debug, info, warn};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_SZ,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const STARTUP_TASK_NAME: &str = "SharkBoxRS";

use crate::config::{AppConfig, ConfigError, LcdSlotConfig};
use crate::curve::CurveEvaluator;
use crate::rules::{
    CoolingAction, EvalContext, OverrideMode, ProfileAction, RuleEngine, RuleEvaluationResult,
    SimulationInput, SwitchEvent,
};
use crate::updater::{check_github_latest_release, decode_base64, UpdateCheckResult};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Returns `true` if the current process holds an elevated Administrator token.
pub fn is_process_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elev as *mut _ as *mut core::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    }
}

/// Launches a new instance of the current executable with UAC elevation (`runas`).
/// Passes `--elevated-handoff` so the child waits briefly for the parent's single-instance mutex.
/// Returns `Err` if the user cancels the UAC prompt or launch fails.
pub fn relaunch_as_admin() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_w = HSTRING::from(exe.as_os_str());
    let ret = unsafe {
        ShellExecuteW(
            HWND::default(),
            w!("runas"),
            &exe_w,
            w!("--elevated-handoff"),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (ret.0 as isize) > 32 {
        Ok(())
    } else {
        Err("管理员授权已取消或启动失败".into())
    }
}

fn delete_run_registry_entry() {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(hkey, w!("SharkBoxRS"));
            let _ = RegCloseKey(hkey);
        }
    }
}

fn write_run_registry_entry(exe_str: &str) -> Result<(), String> {
    unsafe {
        let mut hkey = HKEY::default();
        let st = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if st.is_err() {
            return Err(format!("RegOpenKeyExW failed: {st:?}"));
        }
        let wide: Vec<u16> = HSTRING::from(exe_str)
            .as_wide()
            .iter()
            .copied()
            .chain(std::iter::once(0))
            .collect();
        let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
        let res = RegSetValueExW(hkey, w!("SharkBoxRS"), 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(hkey);
        if res.is_err() {
            return Err(format!("RegSetValueExW failed: {res:?}"));
        }
        Ok(())
    }
}

fn run_schtasks(args: &[&str]) -> Result<std::process::Output, String> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法执行 schtasks.exe: {e}"))
}

fn format_startup_command(exe_path: &str, start_minimized: bool) -> String {
    if start_minimized {
        format!("\"{exe_path}\" --minimized")
    } else {
        format!("\"{exe_path}\"")
    }
}

pub fn set_launch_on_startup(
    enabled: bool,
    as_admin: bool,
    start_minimized: bool,
) -> Result<(), String> {
    if !enabled {
        delete_run_registry_entry();
        let _ = run_schtasks(&["/Delete", "/TN", STARTUP_TASK_NAME, "/F"]);
        return Ok(());
    }

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = format_startup_command(&exe.to_string_lossy(), start_minimized);

    if as_admin {
        let out = run_schtasks(&[
            "/Create",
            "/TN",
            STARTUP_TASK_NAME,
            "/TR",
            &exe_str,
            "/SC",
            "ONLOGON",
            "/RL",
            "HIGHEST",
            "/F",
        ])?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if stderr.is_empty() {
                "创建管理员开机计划任务失败（请先以管理员身份运行）".into()
            } else {
                format!("创建管理员开机计划任务失败: {stderr}")
            });
        }
        delete_run_registry_entry();
        Ok(())
    } else {
        let _ = run_schtasks(&["/Delete", "/TN", STARTUP_TASK_NAME, "/F"]);
        write_run_registry_entry(&exe_str)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WallpaperUploadState {
    pub uploading: bool,
    pub sent_frames: usize,
    pub total_frames: usize,
    pub last_error: Option<String>,
    pub last_success_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineStatus {
    pub timestamp_ms: i64,
    pub device: DeviceSnapshot,
    pub telemetry: Option<TelemetrySnapshot>,
    pub evaluation: Option<RuleEvaluationResult>,
    pub target_rpm: Option<u16>,
    pub active_curve_temp_c: Option<f32>,
    pub conflicts: Vec<ConflictingProcess>,
    pub history: Vec<SwitchEvent>,
    #[serde(default)]
    pub audio_level: u8,
    #[serde(default)]
    pub wallpaper_upload: WallpaperUploadState,
    #[serde(default)]
    pub is_elevated: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OverrideRequest {
    pub clear: Option<bool>,
    pub action: Option<ProfileAction>,
    pub mode: Option<String>, // "permanent" | "minutes" | "until_rule_change"
    pub minutes: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LcdLayoutRequest {
    pub template_id: Option<String>,
    pub flag: Option<u8>,
    pub slots: Option<Vec<LcdSlotConfig>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LcdWallpaperRequest {
    pub rgb565_base64: Option<String>,
    pub rgba_base64: Option<String>,
    pub slot: Option<u8>,
}

#[derive(Debug, Clone, Default)]
struct DesiredDeviceState {
    target_rpm: Option<u16>,
    rgb_switch: Option<bool>,
    rgb_effect: Option<RgbEffectConfig>,
    lcd_switch: Option<bool>,
}

#[derive(Clone)]
pub struct EngineHandle {
    config_path: PathBuf,
    config: Arc<RwLock<AppConfig>>,
    lhm_url_shared: Arc<std::sync::Mutex<Option<String>>>,
    client: Arc<RwLock<Option<Arc<CoolerClient>>>>,
    status: Arc<RwLock<EngineStatus>>,
    eval_lock: Arc<Mutex<()>>,
    latest_telemetry: Arc<RwLock<Option<TelemetrySnapshot>>>,
    latest_processes: Arc<RwLock<Vec<RunningProcess>>>,
    desired: Arc<RwLock<DesiredDeviceState>>,
    device_notify: Arc<Notify>,
    show_window_notify: Arc<Notify>,
    force_reconnect: Arc<AtomicBool>,
    rule_engine: Arc<Mutex<RuleEngine>>,
    curve_eval: Arc<Mutex<CurveEvaluator>>,
    specs: Arc<RwLock<Option<HardwareSpecs>>>,
    last_applied_rpm: Arc<Mutex<Option<u16>>>,
    last_applied_rgb_sw: Arc<Mutex<Option<bool>>>,
    last_applied_lcd_sw: Arc<Mutex<Option<bool>>>,
    last_applied_rgb_eff: Arc<Mutex<Option<RgbEffectConfig>>>,
    baseline_rgb_sw: Arc<Mutex<Option<bool>>>,
    baseline_rgb_eff: Arc<Mutex<Option<RgbEffectConfig>>>,
    rule_rgb_sw_overridden: Arc<Mutex<bool>>,
    rule_rgb_eff_overridden: Arc<Mutex<bool>>,
}

impl EngineHandle {
    pub fn new(config_path: PathBuf) -> Self {
        let config = AppConfig::load_or_default(&config_path);
        let lhm_url = config.general.lhm_url.clone();
        let initial_status = EngineStatus {
            timestamp_ms: now_ms(),
            device: DeviceSnapshot::default(),
            telemetry: None,
            evaluation: None,
            target_rpm: None,
            active_curve_temp_c: None,
            conflicts: detect_official_conflicts(),
            history: Vec::new(),
            audio_level: 0,
            wallpaper_upload: WallpaperUploadState::default(),
            is_elevated: is_process_elevated(),
        };
        Self {
            config_path,
            config: Arc::new(RwLock::new(config)),
            lhm_url_shared: Arc::new(std::sync::Mutex::new(lhm_url)),
            client: Arc::new(RwLock::new(None)),
            status: Arc::new(RwLock::new(initial_status)),
            eval_lock: Arc::new(Mutex::new(())),
            latest_telemetry: Arc::new(RwLock::new(None)),
            latest_processes: Arc::new(RwLock::new(Vec::new())),
            desired: Arc::new(RwLock::new(DesiredDeviceState::default())),
            device_notify: Arc::new(Notify::new()),
            show_window_notify: Arc::new(Notify::new()),
            force_reconnect: Arc::new(AtomicBool::new(false)),
            rule_engine: Arc::new(Mutex::new(RuleEngine::new())),
            curve_eval: Arc::new(Mutex::new(CurveEvaluator::new())),
            specs: Arc::new(RwLock::new(None)),
            last_applied_rpm: Arc::new(Mutex::new(None)),
            last_applied_rgb_sw: Arc::new(Mutex::new(None)),
            last_applied_lcd_sw: Arc::new(Mutex::new(None)),
            last_applied_rgb_eff: Arc::new(Mutex::new(None)),
            baseline_rgb_sw: Arc::new(Mutex::new(None)),
            baseline_rgb_eff: Arc::new(Mutex::new(None)),
            rule_rgb_sw_overridden: Arc::new(Mutex::new(false)),
            rule_rgb_eff_overridden: Arc::new(Mutex::new(false)),
        }
    }

    /// Fast, non-blocking rule & curve evaluation using the latest cached telemetry/processes.
    /// Updates `desired`, refreshes `status` immediately, and wakes the device-sync task.
    async fn evaluate_now(&self) {
        let _guard = self.eval_lock.lock().await;
        let tick_ms = now_ms();
        let cfg = self.config.read().await.clone();
        let tel_opt = self.latest_telemetry.read().await.clone();
        let procs = self.latest_processes.read().await.clone();

        let (power, cpu_temp_c, gpu_temp_c) = if let Some(ref tel) = tel_opt {
            (tel.power.clone(), tel.cpu_temp_c, tel.gpu_temp_c)
        } else {
            (
                PowerStatus {
                    on_ac: true,
                    battery_pct: None,
                },
                None,
                None,
            )
        };

        let ctx = EvalContext::now_with(procs, power, cpu_temp_c, gpu_temp_c);
        let (eval, history) = {
            let mut eng = self.rule_engine.lock().await;
            let res = eng.evaluate(&ctx, &cfg, tick_ms);
            (res, eng.history())
        };

        let (mut target_rpm, curve_temp) = match &eval.resolved_action.cooling {
            Some(CoolingAction::FanOff) => (Some(0u16), None),
            Some(CoolingAction::Gear(g)) => (Some(CoolingAction::gear_to_rpm(*g)), None),
            Some(CoolingAction::FixedRpm(rpm)) => (Some(*rpm), None),
            Some(CoolingAction::Curve(id)) => {
                if let Some(curve) = cfg.curves.iter().find(|c| &c.id == id) {
                    let (rpm, t) = self
                        .curve_eval
                        .lock()
                        .await
                        .evaluate(curve, cpu_temp_c, gpu_temp_c, tick_ms);
                    (Some(rpm), t)
                } else {
                    (Some(1600), None)
                }
            }
            None => (None, None),
        };

        if let (Some(rpm), Some(cap)) = (target_rpm, eval.resolved_action.max_rpm_cap) {
            target_rpm = Some(rpm.min(cap));
        }

        let desired = DesiredDeviceState {
            target_rpm,
            rgb_switch: eval.resolved_action.rgb_switch,
            rgb_effect: eval.resolved_action.rgb_effect.clone(),
            lcd_switch: eval.resolved_action.lcd_switch,
        };
        *self.desired.write().await = desired;

        let live_dev = if let Some(client) = self.client.read().await.clone() {
            Some(client.snapshot_state().await)
        } else {
            None
        };

        {
            let mut st = self.status.write().await;
            st.timestamp_ms = tick_ms;
            if let Some(dev) = live_dev {
                st.device = dev;
            }
            if tel_opt.is_some() {
                st.telemetry = tel_opt;
            }
            st.evaluation = Some(eval);
            st.target_rpm = target_rpm;
            st.active_curve_temp_c = curve_temp;
            st.history = history;
        }

        self.device_notify.notify_one();
    }

    pub fn spawn_background(self) -> tokio::task::JoinHandle<()> {
        // 1. Dedicated blocking OS thread for telemetry, process enumeration & conflict scans.
        //    Keeps TelemetryCollector/ProcessMonitor local (preserves CPU/net deltas and never blocks Tokio).
        let (sample_tx, mut sample_rx) =
            mpsc::channel::<(TelemetrySnapshot, Vec<RunningProcess>, Option<Vec<ConflictingProcess>>)>(2);
        let lhm_shared = Arc::clone(&self.lhm_url_shared);
        let specs_arc = Arc::clone(&self.specs);
        let rt_handle = tokio::runtime::Handle::current();

        std::thread::Builder::new()
            .name("sb-telemetry".into())
            .spawn(move || {
                let init_lhm = lhm_shared.lock().ok().and_then(|g| g.clone());
                let mut collector = TelemetryCollector::new(init_lhm);
                let mut proc_mon = ProcessMonitor::new();
                let specs = collector.hardware_specs();
                rt_handle.block_on(async {
                    *specs_arc.write().await = Some(specs);
                });

                let mut last_conflict_scan = 0i64;
                loop {
                    let tick_ms = now_ms();
                    let lhm_url = lhm_shared.lock().ok().and_then(|g| g.clone());
                    collector.set_lhm_url(lhm_url);
                    let tel = collector.sample();
                    let (_fg, procs) = proc_mon.snapshot();
                    let conflicts = if tick_ms - last_conflict_scan >= 5000 {
                        last_conflict_scan = tick_ms;
                        Some(detect_official_conflicts())
                    } else {
                        None
                    };
                    if sample_tx.blocking_send((tel, procs, conflicts)).is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(1000));
                }
            })
            .expect("failed to spawn telemetry thread");

        let eval_handle = self.clone();
        tokio::spawn(async move {
            while let Some((tel, procs, conflicts)) = sample_rx.recv().await {
                *eval_handle.latest_telemetry.write().await = Some(tel);
                *eval_handle.latest_processes.write().await = procs;
                if let Some(c) = conflicts {
                    eval_handle.status.write().await.conflicts = c;
                }
                eval_handle.evaluate_now().await;
            }
        });

        // 2. Event-driven device-sync task: wakes immediately on override/config/hotplug.
        tokio::spawn(async move {
            let mut last_reconnect_attempt = 0i64;
            let mut last_lcd_push = 0i64;
            let mut audio_monitor: Option<AudioSpectrumMonitor> = None;
            let mut last_audio_level = 0u8;
            let mut last_audio_push = 0i64;

            let (_hotplug_guard, mut hotplug_rx) = match UsbHotplugWatcher::start() {
                Ok((watcher, rx)) => (Some(watcher), Some(rx)),
                Err(e) => {
                    warn!("USB hotplug watcher unavailable, falling back to polling: {e}");
                    (None, None)
                }
            };

            loop {
                let tick_ms = now_ms();
                let cfg = self.config.read().await.clone();

                if self.force_reconnect.swap(false, Ordering::SeqCst) {
                    last_reconnect_attempt = 0;
                }

                // Auto-connect / reconnect every 5s when disconnected (or immediately on hotplug/wake).
                let client_opt = self.client.read().await.clone();
                let connected = if let Some(ref c) = client_opt {
                    c.snapshot_state().await.connected
                } else {
                    false
                };
                if !connected && tick_ms - last_reconnect_attempt >= 5000 {
                    last_reconnect_attempt = tick_ms;
                    if let Err(e) = self.try_connect().await {
                        debug!("auto-connect cooler skipped/failed: {e}");
                    }
                }

                // Apply desired state to connected cooler — RPM FIRST, update last_applied_* ONLY on Ok.
                let dev_snap = if let Some(client) = self.client.read().await.clone() {
                    let desired = self.desired.read().await.clone();

                    if let Some(rpm) = desired.target_rpm {
                        let mut last = self.last_applied_rpm.lock().await;
                        if last.map_or(true, |prev| prev != rpm) {
                            if rpm == 0 {
                                match client.set_fan_switch(false).await {
                                    Ok(()) => *last = Some(0),
                                    Err(e) => warn!("set_fan_switch(false) failed: {e}"),
                                }
                            } else {
                                let mut fan_ready = true;
                                if *last == Some(0) {
                                    if let Err(e) = client.set_fan_switch(true).await {
                                        warn!("set_fan_switch(true) failed: {e}");
                                        fan_ready = false;
                                    }
                                }
                                if fan_ready {
                                    let cfg_cmd = CoolingConfig::Fixed {
                                        flag: 0,
                                        gear: rpm_to_gear(rpm),
                                        rpm,
                                    };
                                    match client.set_cooling_config(cfg_cmd).await {
                                        Ok(()) => *last = Some(rpm),
                                        Err(e) => warn!("set_cooling_config({rpm}) failed: {e}"),
                                    }
                                }
                            }
                        }
                    }

                    if let Some(rgb_sw) = desired.rgb_switch {
                        *self.rule_rgb_sw_overridden.lock().await = true;
                        let mut last = self.last_applied_rgb_sw.lock().await;
                        if *last != Some(rgb_sw) {
                            match client.set_rgb_switch(rgb_sw).await {
                                Ok(()) => *last = Some(rgb_sw),
                                Err(e) => warn!("set_rgb_switch({rgb_sw}) failed: {e}"),
                            }
                        }
                    } else {
                        let was_overridden = *self.rule_rgb_sw_overridden.lock().await;
                        if was_overridden {
                            if let Some(base_sw) = *self.baseline_rgb_sw.lock().await {
                                let mut last = self.last_applied_rgb_sw.lock().await;
                                if *last != Some(base_sw) {
                                    match client.set_rgb_switch(base_sw).await {
                                        Ok(()) => {
                                            *last = Some(base_sw);
                                            *self.rule_rgb_sw_overridden.lock().await = false;
                                        }
                                        Err(e) => warn!("restore baseline set_rgb_switch({base_sw}) failed: {e}"),
                                    }
                                } else {
                                    *self.rule_rgb_sw_overridden.lock().await = false;
                                }
                            } else {
                                *self.rule_rgb_sw_overridden.lock().await = false;
                            }
                        }
                    }

                    if let Some(ref eff) = desired.rgb_effect {
                        *self.rule_rgb_eff_overridden.lock().await = true;
                        let mut sw_ready = true;
                        if desired.rgb_switch.is_none() {
                            let mut last_sw = self.last_applied_rgb_sw.lock().await;
                            if *last_sw == Some(false) {
                                match client.set_rgb_switch(true).await {
                                    Ok(()) => {
                                        *last_sw = Some(true);
                                        *self.rule_rgb_sw_overridden.lock().await = true;
                                        tokio::time::sleep(Duration::from_millis(50)).await;
                                    }
                                    Err(e) => {
                                        warn!("auto set_rgb_switch(true) for effect failed: {e}");
                                        sw_ready = false;
                                    }
                                }
                            }
                        }
                        if sw_ready {
                            let mut last = self.last_applied_rgb_eff.lock().await;
                            if last.as_ref() != Some(eff) {
                                match client.set_rgb_effect(eff.clone()).await {
                                    Ok(()) => *last = Some(eff.clone()),
                                    Err(e) => warn!("set_rgb_effect failed: {e}"),
                                }
                            }
                        }
                    } else {
                        let was_overridden = *self.rule_rgb_eff_overridden.lock().await;
                        if was_overridden {
                            if let Some(base_eff) = self.baseline_rgb_eff.lock().await.clone() {
                                let mut last = self.last_applied_rgb_eff.lock().await;
                                if last.as_ref() != Some(&base_eff) {
                                    match client.set_rgb_effect(base_eff.clone()).await {
                                        Ok(()) => {
                                            *last = Some(base_eff);
                                            *self.rule_rgb_eff_overridden.lock().await = false;
                                        }
                                        Err(e) => warn!("restore baseline set_rgb_effect failed: {e}"),
                                    }
                                } else {
                                    *self.rule_rgb_eff_overridden.lock().await = false;
                                }
                            } else {
                                *self.rule_rgb_eff_overridden.lock().await = false;
                            }
                        }
                    }

                    if let Some(lcd_sw) = desired.lcd_switch {
                        let mut last = self.last_applied_lcd_sw.lock().await;
                        if *last != Some(lcd_sw) {
                            match client.set_lcd_switch(lcd_sw).await {
                                Ok(()) => *last = Some(lcd_sw),
                                Err(e) => warn!("set_lcd_switch({lcd_sw}) failed: {e}"),
                            }
                        }
                    }

                    // Periodic LCD telemetry push (0x07) — sent after control commands.
                    if cfg.general.lcd_push_enabled
                        && tick_ms - last_lcd_push >= cfg.general.lcd_push_interval_ms as i64
                    {
                        if let Some(tel) = self.latest_telemetry.read().await.clone() {
                            last_lcd_push = tick_ms;
                            let now_local = Local::now();
                            let req = Request::issue_system_snapshot(
                                tel.cpu_temp_c.unwrap_or(0.0).round() as u16,
                                tel.cpu_load_pct.round() as u16,
                                tel.gpu_temp_c.unwrap_or(0.0).round() as u16,
                                tel.gpu_load_pct.unwrap_or(0.0).round() as u16,
                                tel.mem_usage_pct.round() as u16,
                                tel.disk_usage_pct.round() as u16,
                                now_local.hour() as u8,
                                now_local.minute() as u8,
                            );
                            if let Request::IssueSystemInfo(items) = req {
                                if let Err(e) = client.issue_system_info(items).await {
                                    debug!("issue_system_info failed: {e}");
                                }
                            }
                        }
                    }

                    client.snapshot_state().await
                } else {
                    DeviceSnapshot::default()
                };

                // Manage WASAPI AudioSync streaming when RGB mode 7 is active.
                let eff_rgb_sw = dev_snap.rgb_switch.unwrap_or(false);
                let eff_rgb_mode = dev_snap.rgb_effect.as_ref().map(|e| e.mode).unwrap_or(0);
                let want_audio_sync =
                    dev_snap.connected && cfg.general.audio_sync_enabled && eff_rgb_sw && eff_rgb_mode == 7;
                if want_audio_sync {
                    if let Some(ref mon) = audio_monitor {
                        mon.set_sensitivity(cfg.general.audio_sync_sensitivity);
                    } else {
                        audio_monitor =
                            Some(AudioSpectrumMonitor::start(cfg.general.audio_sync_sensitivity));
                    }
                } else if audio_monitor.take().is_some() {
                    last_audio_level = 0;
                    self.status.write().await.audio_level = 0;
                }

                let dev_connected = dev_snap.connected;
                let dev_transport_kind = dev_snap.transport_kind;
                {
                    let mut st = self.status.write().await;
                    st.device = dev_snap;
                    if !want_audio_sync {
                        st.audio_level = 0;
                    }
                }

                // Wait for instant notify, USB hotplug, or next periodic tick (50ms AudioSync / <=500ms idle).
                let wait_ms = if audio_monitor.is_some() { 50 } else { 500 };
                let wait_dur = Duration::from_millis(wait_ms);
                let mut woken_for_device = false;
                if let Some(ref mut rx) = hotplug_rx {
                    tokio::select! {
                        _ = self.device_notify.notified() => {
                            woken_for_device = true;
                        }
                        ev = rx.recv() => {
                            match ev {
                                Some(UsbHotplugEvent::Arrived(sym)) => {
                                    info!(path = %sym, "USB cooler arrived");
                                    if !dev_connected
                                        || (cfg.general.transport_preference == TransportPreference::Auto
                                            && dev_transport_kind == Some(TransportKind::Ble))
                                    {
                                        last_reconnect_attempt = 0;
                                    }
                                    woken_for_device = true;
                                }
                                Some(UsbHotplugEvent::Removed(sym)) => {
                                    info!(path = %sym, "USB cooler removed");
                                    if dev_transport_kind == Some(TransportKind::Usb) {
                                        last_reconnect_attempt = 0;
                                    }
                                    woken_for_device = true;
                                }
                                None => {
                                    hotplug_rx = None;
                                }
                            }
                        }
                        _ = tokio::time::sleep(wait_dur) => {}
                    }
                } else {
                    tokio::select! {
                        _ = self.device_notify.notified() => {
                            woken_for_device = true;
                        }
                        _ = tokio::time::sleep(wait_dur) => {}
                    }
                }

                if !woken_for_device {
                    if let Some(ref mon) = audio_monitor {
                        let lvl = mon.current_level();
                        self.status.write().await.audio_level = lvl;
                        let now_t = now_ms();
                        if (lvl != last_audio_level || lvl > 0) && now_t - last_audio_push >= 50 {
                            last_audio_level = lvl;
                            last_audio_push = now_t;
                            if let Some(client) = self.client.read().await.clone() {
                                if let Err(e) = client.issue_audio_spectrum_level(lvl).await {
                                    debug!("issue_audio_spectrum_level({lvl}) failed: {e}");
                                }
                            }
                        }
                    }
                }
            }
        })
    }

    pub async fn try_connect(&self) -> Result<DeviceSnapshot, String> {
        let cfg = self.config.read().await.clone();
        let client = CoolerClient::connect_auto(cfg.general.transport_preference)
            .await
            .map_err(|e| e.to_string())?;
        let snap = client.refresh_all_state().await;
        if let Some(tpl) = cfg
            .lcd_templates
            .iter()
            .find(|t| t.id == cfg.active_lcd_template_id)
        {
            let items = tpl.to_lcd_show_items();
            if !items.is_empty() {
                if let Err(e) = client.set_lcd_show_pos(tpl.flag, items).await {
                    debug!(template = %tpl.id, err = %e, "initial LCD layout push skipped");
                }
            }
        }
        let client_arc = Arc::new(client);
        *self.client.write().await = Some(client_arc);
        // Seed baseline RGB state from live device readback
        *self.baseline_rgb_sw.lock().await = snap.rgb_switch;
        *self.baseline_rgb_eff.lock().await = snap.rgb_effect.clone();
        *self.rule_rgb_sw_overridden.lock().await = false;
        *self.rule_rgb_eff_overridden.lock().await = false;
        // Force re-apply next wake so rules sync immediately on reconnect
        *self.last_applied_rpm.lock().await = None;
        *self.last_applied_rgb_sw.lock().await = None;
        *self.last_applied_lcd_sw.lock().await = None;
        *self.last_applied_rgb_eff.lock().await = None;
        self.status.write().await.device = snap.clone();
        self.device_notify.notify_one();
        info!(
            model = %snap.model.display_name(),
            transport = ?snap.transport_kind,
            fw = ?snap.firmware_version,
            "connected to Black Shark cooler"
        );
        Ok(snap)
    }

    pub async fn status(&self) -> EngineStatus {
        let mut st = self.status.read().await.clone();
        if let Some(client) = self.client.read().await.clone() {
            st.device = client.snapshot_state().await;
        }
        st
    }

    pub async fn hardware_specs(&self) -> Option<HardwareSpecs> {
        self.specs.read().await.clone()
    }

    pub async fn get_config(&self) -> AppConfig {
        self.config.read().await.clone()
    }

    /// Notifier signaled when a secondary launch requests showing the existing main window.
    pub fn show_window_notifier(&self) -> Arc<Notify> {
        Arc::clone(&self.show_window_notify)
    }

    /// Signals the desktop shell to restore and focus the main window.
    pub fn request_show_window(&self) {
        self.show_window_notify.notify_one();
    }

    /// Best-effort suspend hook: stops the cooler fan before the laptop enters sleep.
    pub async fn handle_system_suspend(&self) {
        let sleep_fan_off = self.config.read().await.general.sleep_fan_off;
        if !sleep_fan_off {
            return;
        }
        if let Some(client) = self.client.read().await.clone() {
            match client.set_fan_switch(false).await {
                Ok(()) => {
                    *self.last_applied_rpm.lock().await = Some(0);
                    info!("system suspending: cooler fan stopped");
                }
                Err(e) => warn!("system suspend fan-off failed: {e}"),
            }
        }
    }

    /// Resume hook: drops stale BLE/USB handle and triggers an immediate reconnect.
    pub async fn handle_system_resume(&self) {
        info!("system resumed: scheduling immediate cooler reconnect");
        *self.last_applied_rpm.lock().await = None;
        *self.last_applied_rgb_sw.lock().await = None;
        *self.last_applied_lcd_sw.lock().await = None;
        *self.last_applied_rgb_eff.lock().await = None;
        self.disconnect_device().await;
        self.force_reconnect.store(true, Ordering::SeqCst);
        self.device_notify.notify_one();
    }

    /// Returns a sanitized diagnostic snapshot suitable for bug reports and GitHub Issues.
    pub async fn diagnostics_report(&self) -> serde_json::Value {
        let st = self.status().await;
        let specs = self.specs.read().await.clone();
        let cfg = self.config.read().await.clone();
        let recent_history: Vec<_> = st.history.into_iter().take(10).collect();

        serde_json::json!({
            "app_version": env!("CARGO_PKG_VERSION"),
            "timestamp_ms": st.timestamp_ms,
            "is_elevated": st.is_elevated,
            "system": specs.as_ref().map(|s| serde_json::json!({
                "os_name": s.os_name,
                "cpu_brand": s.cpu_brand,
                "cpu_cores": s.cpu_cores,
                "gpu_name": s.gpu_name,
                "gpu_driver": s.gpu_driver,
                "mem_total_gb": s.mem_total_gb,
            })),
            "device": {
                "connected": st.device.connected,
                "model": st.device.model,
                "transport_kind": st.device.transport_kind,
                "firmware_version": st.device.firmware_version,
                "current_rpm": st.device.current_rpm,
                "last_heartbeat_ms": st.device.last_heartbeat_ms,
                "last_error": st.device.last_error,
            },
            "telemetry": st.telemetry.as_ref().map(|t| serde_json::json!({
                "cpu_load_pct": t.cpu_load_pct,
                "cpu_temp_c": t.cpu_temp_c,
                "cpu_temp_source": t.cpu_temp_source,
                "gpu_load_pct": t.gpu_load_pct,
                "gpu_temp_c": t.gpu_temp_c,
                "mem_usage_pct": t.mem_usage_pct,
                "power": t.power,
            })),
            "active_rule_summary": st.evaluation.as_ref().map(|e| e.summary.clone()),
            "target_rpm": st.target_rpm,
            "conflicts": st.conflicts,
            "recent_history": recent_history,
            "general_settings": {
                "transport_preference": cfg.general.transport_preference,
                "launch_on_startup": cfg.general.launch_on_startup,
                "launch_as_admin": cfg.general.launch_as_admin,
                "start_minimized": cfg.general.start_minimized,
                "sleep_fan_off": cfg.general.sleep_fan_off,
                "global_hotkeys_enabled": cfg.general.global_hotkeys_enabled,
                "lcd_push_enabled": cfg.general.lcd_push_enabled,
                "audio_sync_enabled": cfg.general.audio_sync_enabled,
                "api_port": cfg.general.api_port,
            },
        })
    }

    /// Immediately drops the active cooler client handle (releasing BLE GATT exclusivity).
    pub async fn disconnect_device(&self) {
        *self.client.write().await = None;
        self.status.write().await.device = DeviceSnapshot::default();
    }

    pub async fn update_config(&self, new_cfg: AppConfig) -> Result<AppConfig, ConfigError> {
        let (prev_startup, prev_admin, prev_min) = {
            let g = self.config.read().await;
            (
                g.general.launch_on_startup,
                g.general.launch_as_admin,
                g.general.start_minimized,
            )
        };
        if prev_startup != new_cfg.general.launch_on_startup
            || prev_admin != new_cfg.general.launch_as_admin
            || prev_min != new_cfg.general.start_minimized
        {
            set_launch_on_startup(
                new_cfg.general.launch_on_startup,
                new_cfg.general.launch_as_admin,
                new_cfg.general.start_minimized,
            )
            .map_err(|e| {
                ConfigError::Io(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    e,
                ))
            })?;
        }
        new_cfg.save_atomic(&self.config_path)?;
        if let Ok(mut g) = self.lhm_url_shared.lock() {
            *g = new_cfg.general.lhm_url.clone();
        }
        *self.config.write().await = new_cfg.clone();
        self.evaluate_now().await;
        Ok(new_cfg)
    }

    pub async fn simulate(&self, sim: SimulationInput) -> RuleEvaluationResult {
        let cfg = self.config.read().await.clone();
        RuleEngine::simulate(&sim, &cfg)
    }

    pub async fn apply_override(&self, req: OverrideRequest) {
        let t = now_ms();
        {
            let mut eng = self.rule_engine.lock().await;
            if req.clear.unwrap_or(false) {
                eng.clear_manual_override(t);
            } else if let Some(action) = req.action {
                let mode = match req.mode.as_deref() {
                    Some("minutes") => OverrideMode::UntilTimestamp {
                        expires_ms: t + (req.minutes.unwrap_or(30) as i64) * 60_000,
                    },
                    Some("until_rule_change") => OverrideMode::UntilRuleChange,
                    _ => OverrideMode::Permanent,
                };
                eng.set_manual_override(action, mode, t);
            }
        }
        self.evaluate_now().await;
    }

    pub async fn list_processes(&self) -> Vec<RunningProcess> {
        tokio::task::spawn_blocking(|| {
            let mut m = ProcessMonitor::new();
            m.snapshot().1
        })
        .await
        .unwrap_or_default()
    }

    pub fn detected_game_dirs(&self) -> Vec<String> {
        scan_game_directories()
    }

    pub async fn stop_conflicts(&self) -> Vec<StopResult> {
        let res = tokio::task::spawn_blocking(stop_official_conflicts)
            .await
            .unwrap_or_default();
        self.status.write().await.conflicts = detect_official_conflicts();
        res
    }

    pub async fn set_rgb_direct(
        &self,
        switch: Option<bool>,
        effect: Option<RgbEffectConfig>,
    ) -> Result<(), String> {
        let client = self
            .client
            .read()
            .await
            .clone()
            .ok_or_else(|| "散热器未连接".to_string())?;
        if let Some(on) = switch {
            client.set_rgb_switch(on).await.map_err(|e| e.to_string())?;
            *self.last_applied_rgb_sw.lock().await = Some(on);
            *self.baseline_rgb_sw.lock().await = Some(on);
            *self.rule_rgb_sw_overridden.lock().await = false;
        }
        if let Some(eff) = effect {
            client
                .set_rgb_effect(eff.clone())
                .await
                .map_err(|e| e.to_string())?;
            *self.last_applied_rgb_eff.lock().await = Some(eff.clone());
            *self.baseline_rgb_eff.lock().await = Some(eff);
            *self.rule_rgb_eff_overridden.lock().await = false;
        }
        self.status.write().await.device = client.snapshot_state().await;
        Ok(())
    }

    pub async fn set_decorative_light_direct(
        &self,
        cfg: DecorativeLightConfig,
    ) -> Result<(), String> {
        let client = self
            .client
            .read()
            .await
            .clone()
            .ok_or_else(|| "散热器未连接".to_string())?;
        client
            .set_decorative_light(cfg)
            .await
            .map_err(|e| e.to_string())?;
        self.status.write().await.device = client.snapshot_state().await;
        Ok(())
    }

    pub async fn set_gear_light_direct(&self, cfg: GearLightConfig) -> Result<(), String> {
        let client = self
            .client
            .read()
            .await
            .clone()
            .ok_or_else(|| "散热器未连接".to_string())?;
        client.set_gear_light(cfg).await.map_err(|e| e.to_string())?;
        self.status.write().await.device = client.snapshot_state().await;
        Ok(())
    }

    pub async fn set_lcd_direct(&self, on: bool) -> Result<(), String> {
        let client = self
            .client
            .read()
            .await
            .clone()
            .ok_or_else(|| "散热器未连接".to_string())?;
        client.set_lcd_switch(on).await.map_err(|e| e.to_string())?;
        *self.last_applied_lcd_sw.lock().await = Some(on);
        self.status.write().await.device = client.snapshot_state().await;
        Ok(())
    }

    pub async fn apply_lcd_layout(&self, req: LcdLayoutRequest) -> Result<(), String> {
        let (flag, items, template_id_to_save) = {
            let cfg = self.config.read().await;
            if let Some(ref slots) = req.slots {
                let flag = req.flag.unwrap_or(0);
                let items: Vec<LcdShowItem> = slots
                    .iter()
                    .enumerate()
                    .map(|(i, s)| LcdShowItem {
                        pos: s.metric as u8,
                        value: if s.x == 0 && i < LCD_DEFAULT_SLOT_X.len() {
                            LCD_DEFAULT_SLOT_X[i]
                        } else {
                            s.x.min(LCD_SCREEN_WIDTH)
                        },
                        extra: if s.y == 0 {
                            LCD_DEFAULT_SLOT_Y
                        } else {
                            s.y.min(LCD_SCREEN_HEIGHT)
                        },
                    })
                    .collect();
                (flag, items, req.template_id.clone())
            } else if let Some(ref id) = req.template_id {
                let tpl = cfg
                    .lcd_templates
                    .iter()
                    .find(|t| &t.id == id)
                    .ok_or_else(|| format!("未找到 LCD 模板: {id}"))?;
                (req.flag.unwrap_or(tpl.flag), tpl.to_lcd_show_items(), Some(id.clone()))
            } else {
                let tpl = cfg
                    .lcd_templates
                    .iter()
                    .find(|t| t.id == cfg.active_lcd_template_id)
                    .ok_or_else(|| "未指定 LCD 布局模板或槽位".to_string())?;
                (req.flag.unwrap_or(tpl.flag), tpl.to_lcd_show_items(), None)
            }
        };

        if let Some(tid) = template_id_to_save {
            let mut next_cfg = self.config.read().await.clone();
            next_cfg.active_lcd_template_id = tid;
            next_cfg
                .save_atomic(&self.config_path)
                .map_err(|e| e.to_string())?;
            *self.config.write().await = next_cfg;
        }

        let client = self
            .client
            .read()
            .await
            .clone()
            .ok_or_else(|| "散热器未连接".to_string())?;
        client
            .set_lcd_show_pos(flag, items)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn start_lcd_wallpaper_upload(&self, req: LcdWallpaperRequest) -> Result<usize, String> {
        {
            let st = self.status.read().await;
            if st.wallpaper_upload.uploading {
                return Err("已有壁纸上传任务正在进行中".into());
            }
        }
        let client = self
            .client
            .read()
            .await
            .clone()
            .ok_or_else(|| "散热器未连接".to_string())?;

        let rgb565 = if let Some(ref b64) = req.rgb565_base64 {
            let bytes = decode_base64(b64)?;
            if bytes.len() != LCD_IMAGE_BYTE_LEN {
                return Err(format!(
                    "RGB565 图像字节长度无效: {} (期望 {})",
                    bytes.len(),
                    LCD_IMAGE_BYTE_LEN
                ));
            }
            bytes
        } else if let Some(ref b64) = req.rgba_base64 {
            let rgba = decode_base64(b64)?;
            let expected = (LCD_SCREEN_WIDTH as usize) * (LCD_SCREEN_HEIGHT as usize) * 4;
            if rgba.len() != expected {
                return Err(format!(
                    "RGBA 图像字节长度无效: {} (期望 {})",
                    rgba.len(),
                    expected
                ));
            }
            encode_rgba_to_rgb565_be(&rgba).map_err(|e| e.to_string())?
        } else {
            return Err("缺少 rgb565_base64 或 rgba_base64 图像数据".into());
        };

        let slot = req.slot.unwrap_or(0);
        let total_frames = rgb565.len().div_ceil(LONG_FRAME_MAX_CHUNK);
        let image_id = (now_ms() as u32).max(1);

        {
            let mut st = self.status.write().await;
            st.wallpaper_upload = WallpaperUploadState {
                uploading: true,
                sent_frames: 0,
                total_frames,
                last_error: None,
                last_success_ms: None,
            };
        }

        let status_arc = Arc::clone(&self.status);
        tokio::spawn(async move {
            let mut last_reported = 0usize;
            let res = client
                .upload_screensaver_image(image_id, &rgb565, slot, |sent, total| {
                    if sent == total || sent - last_reported >= 8 {
                        last_reported = sent;
                        if let Ok(mut st) = status_arc.try_write() {
                            st.wallpaper_upload.sent_frames = sent;
                            st.wallpaper_upload.total_frames = total;
                        }
                    }
                })
                .await;

            let mut st = status_arc.write().await;
            st.wallpaper_upload.uploading = false;
            match res {
                Ok(_) => {
                    st.wallpaper_upload.sent_frames = total_frames;
                    st.wallpaper_upload.last_error = None;
                    st.wallpaper_upload.last_success_ms = Some(now_ms());
                }
                Err(e) => {
                    warn!(err = %e, "LCD wallpaper upload failed");
                    st.wallpaper_upload.last_error = Some(e.to_string());
                }
            }
        });

        Ok(total_frames)
    }

    pub async fn check_for_updates(&self) -> Result<UpdateCheckResult, String> {
        check_github_latest_release(env!("CARGO_PKG_VERSION")).await
    }
}

fn rpm_to_gear(rpm: u16) -> u8 {
    if rpm <= 1650 {
        1
    } else if rpm <= 2600 {
        2
    } else if rpm <= 3300 {
        3
    } else {
        4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn apply_override_updates_status_immediately_without_bg_loop() {
        let tmp_cfg = std::env::temp_dir().join(format!(
            "sharkbox-runtime-test-{}.json",
            now_ms()
        ));
        let handle = EngineHandle::new(tmp_cfg);

        // Gear 1 override immediately updates target_rpm & manual_override_active.
        handle
            .apply_override(OverrideRequest {
                clear: Some(false),
                action: Some(ProfileAction {
                    cooling: Some(CoolingAction::Gear(1)),
                    ..Default::default()
                }),
                mode: Some("permanent".into()),
                minutes: None,
            })
            .await;
        let st = handle.status().await;
        assert_eq!(st.target_rpm, Some(1200));
        assert_eq!(
            st.evaluation.as_ref().map(|e| e.manual_override_active),
            Some(true)
        );

        // FanOff override immediately sets target_rpm to 0.
        handle
            .apply_override(OverrideRequest {
                clear: Some(false),
                action: Some(ProfileAction {
                    cooling: Some(CoolingAction::FanOff),
                    ..Default::default()
                }),
                mode: Some("permanent".into()),
                minutes: None,
            })
            .await;
        let st_off = handle.status().await;
        assert_eq!(st_off.target_rpm, Some(0));
        assert_eq!(
            st_off.evaluation.as_ref().map(|e| e.manual_override_active),
            Some(true)
        );

        // Clear override immediately restores automatic rule evaluation.
        handle
            .apply_override(OverrideRequest {
                clear: Some(true),
                action: None,
                mode: None,
                minutes: None,
            })
            .await;
        let st_auto = handle.status().await;
        assert_eq!(
            st_auto.evaluation.as_ref().map(|e| e.manual_override_active),
            Some(false)
        );
    }

    #[tokio::test]
    async fn diagnostics_report_and_startup_command_formatting() {
        let cmd_normal = format_startup_command(r"C:\Program Files\SharkBox RS\sharkbox-desktop.exe", false);
        assert_eq!(cmd_normal, r#""C:\Program Files\SharkBox RS\sharkbox-desktop.exe""#);

        let cmd_min = format_startup_command(r"C:\Program Files\SharkBox RS\sharkbox-desktop.exe", true);
        assert_eq!(cmd_min, r#""C:\Program Files\SharkBox RS\sharkbox-desktop.exe" --minimized"#);

        let tmp_cfg = std::env::temp_dir().join(format!("sharkbox-diag-test-{}.json", now_ms()));
        let handle = EngineHandle::new(tmp_cfg);
        let diag = handle.diagnostics_report().await;
        assert_eq!(diag.get("app_version").and_then(|v| v.as_str()), Some(env!("CARGO_PKG_VERSION")));
        assert!(diag.get("device").is_some());
        assert!(diag.get("general_settings").is_some());
        assert!(diag.get("is_elevated").is_some());
    }
}
