use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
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
    brand_default_gears, detect_official_conflicts, gear_profile_key, stop_official_conflicts,
    ConflictingProcess, CoolerClient, CoolerModel, DeviceSnapshot, DiscoveredCooler,
    DriverDescriptor, DriverRegistry, GearPreset, StopResult, TransportKind, TransportPreference,
    UsbHotplugEvent, UsbHotplugWatcher,
};
use chrono::{Local, Timelike};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, Mutex, Notify, RwLock};
use tracing::{debug, info, warn};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Globalization::{
    MultiByteToWideChar, CP_ACP, CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS,
};
use windows::Win32::Security::{
    GetSidIdentifierAuthority, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation,
    TokenElevation, TokenUser, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
};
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
use crate::thermal_history::{ThermalHistoryResponse, ThermalSample, ThermalTracker};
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

fn decode_with_codepage(bytes: &[u8], codepage: u32) -> Option<String> {
    unsafe {
        let len = MultiByteToWideChar(codepage, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None);
        if len <= 0 {
            return None;
        }
        let mut wide = vec![0u16; len as usize];
        let written = MultiByteToWideChar(
            codepage,
            MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0),
            bytes,
            Some(&mut wide),
        );
        if written <= 0 {
            return None;
        }
        wide.truncate(written as usize);
        Some(String::from_utf16_lossy(&wide))
    }
}

fn decode_windows_output(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.trim().to_string();
    }
    if let Some(s) = decode_with_codepage(bytes, CP_OEMCP) {
        return s.trim().to_string();
    }
    if let Some(s) = decode_with_codepage(bytes, CP_ACP) {
        return s.trim().to_string();
    }
    String::from_utf8_lossy(bytes).trim().to_string()
}

fn current_user_sid() -> Result<String, String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
            .map_err(|e| format!("获取当前进程令牌失败: {e}"))?;

        let res = (|| -> Result<String, String> {
            let mut ret_len: u32 = 0;
            let _ = GetTokenInformation(token, TokenUser, None, 0, &mut ret_len);
            if ret_len == 0 {
                return Err("获取当前用户 SID 长度失败".into());
            }
            let word_size = std::mem::size_of::<usize>();
            let mut buf = vec![0usize; (ret_len as usize).div_ceil(word_size)];
            GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
                (buf.len() * word_size) as u32,
                &mut ret_len,
            )
            .map_err(|e| format!("读取当前用户 SID 失败: {e}"))?;

            let tu = &*(buf.as_ptr() as *const TOKEN_USER);
            let sid = tu.User.Sid;
            if sid.0.is_null() {
                return Err("当前用户 SID 为空".into());
            }
            let ia = GetSidIdentifierAuthority(sid);
            let count = GetSidSubAuthorityCount(sid);
            if ia.is_null() || count.is_null() {
                return Err("解析当前用户 SID 结构失败".into());
            }
            let val = (*ia).Value;
            let auth: u64 = ((val[0] as u64) << 40)
                | ((val[1] as u64) << 32)
                | ((val[2] as u64) << 24)
                | ((val[3] as u64) << 16)
                | ((val[4] as u64) << 8)
                | (val[5] as u64);
            let mut s = if val[0] == 0 && val[1] == 0 {
                format!("S-1-{auth}")
            } else {
                format!("S-1-0x{auth:x}")
            };
            let sub_count = *count as u32;
            for i in 0..sub_count {
                let sub = GetSidSubAuthority(sid, i);
                if !sub.is_null() {
                    s.push('-');
                    s.push_str(&(*sub).to_string());
                }
            }
            Ok(s)
        })();

        let _ = CloseHandle(token);
        res
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn build_startup_task_xml(exe_path: &str, start_minimized: bool, user_sid: &str) -> String {
    let escaped_exe = xml_escape(exe_path);
    let escaped_sid = xml_escape(user_sid);
    let args_xml = if start_minimized {
        "\r\n      <Arguments>--minimized</Arguments>"
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>SharkBox RS elevated logon startup</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{escaped_sid}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{escaped_sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{escaped_exe}</Command>{args_xml}
    </Exec>
  </Actions>
</Task>"#
    )
}

fn encode_utf16le_bom(s: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(2 + s.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in s.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn extract_schtasks_error(out: &std::process::Output) -> String {
    let stderr = decode_windows_output(&out.stderr);
    if !stderr.is_empty() {
        return stderr;
    }
    decode_windows_output(&out.stdout)
}

fn delete_startup_task_if_exists() -> Result<(), String> {
    let query = run_schtasks(&["/Query", "/TN", STARTUP_TASK_NAME])?;
    if !query.status.success() {
        return Ok(());
    }
    let del = run_schtasks(&["/Delete", "/TN", STARTUP_TASK_NAME, "/F"])?;
    if !del.status.success() {
        let msg = extract_schtasks_error(&del);
        return Err(if msg.is_empty() {
            "删除管理员开机计划任务失败（请先以管理员身份运行）".into()
        } else {
            format!("删除管理员开机计划任务失败（请先以管理员身份运行）: {msg}")
        });
    }
    Ok(())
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
        delete_startup_task_if_exists()?;
        return Ok(());
    }

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_lossy = exe.to_string_lossy();

    if as_admin {
        let user_sid = current_user_sid()?;
        let xml = build_startup_task_xml(&exe_lossy, start_minimized, &user_sid);
        let xml_path = std::env::temp_dir().join(format!(
            "sharkbox-task-{}-{}.xml",
            std::process::id(),
            now_ms()
        ));
        std::fs::write(&xml_path, encode_utf16le_bom(&xml))
            .map_err(|e| format!("写入临时计划任务 XML 失败: {e}"))?;
        let xml_path_str = xml_path.to_string_lossy().into_owned();
        let out_res = run_schtasks(&[
            "/Create",
            "/TN",
            STARTUP_TASK_NAME,
            "/XML",
            &xml_path_str,
            "/F",
        ]);
        let _ = std::fs::remove_file(&xml_path);
        let out = out_res?;
        if !out.status.success() {
            let msg = extract_schtasks_error(&out);
            return Err(if msg.is_empty() {
                "创建管理员开机计划任务失败（请先以管理员身份运行）".into()
            } else {
                format!("创建管理员开机计划任务失败: {msg}")
            });
        }
        delete_run_registry_entry();
        Ok(())
    } else {
        delete_startup_task_if_exists()?;
        let exe_str = format_startup_command(&exe_lossy, start_minimized);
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
    #[serde(default)]
    pub effective_gears: Vec<GearPreset>,
    #[serde(default)]
    pub gear_profile_key: String,
    #[serde(default)]
    pub gear_source: String,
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct RgbSyncPlan {
    send_switch: Option<bool>,
    next_rule_sw_overridden: bool,
    sleep_after_switch_ms: u64,
    send_effect: Option<RgbEffectConfig>,
    next_rule_eff_overridden: bool,
}

#[allow(clippy::too_many_arguments)]
fn plan_rgb_sync(
    desired_sw: Option<bool>,
    desired_eff: Option<&RgbEffectConfig>,
    last_sw: Option<bool>,
    last_eff: Option<&RgbEffectConfig>,
    baseline_sw: Option<bool>,
    baseline_eff: Option<&RgbEffectConfig>,
    rule_sw_overridden: bool,
    rule_eff_overridden: bool,
) -> RgbSyncPlan {
    let effective_sw = if desired_sw.is_some() {
        desired_sw
    } else if desired_eff.is_some() {
        Some(true)
    } else {
        None
    };

    let mut send_switch = None;
    let mut next_rule_sw_overridden = rule_sw_overridden;
    let mut sleep_after_switch_ms = 0u64;

    if let Some(sw) = effective_sw {
        next_rule_sw_overridden = true;
        if last_sw != Some(sw) {
            send_switch = Some(sw);
            if desired_sw.is_none() && sw && desired_eff.is_some() {
                sleep_after_switch_ms = 50;
            }
        }
    } else if rule_sw_overridden {
        if let Some(base_sw) = baseline_sw {
            if last_sw != Some(base_sw) {
                send_switch = Some(base_sw);
            }
        }
        next_rule_sw_overridden = false;
    }

    let mut send_effect = None;
    let mut next_rule_eff_overridden = rule_eff_overridden;

    if effective_sw == Some(false) {
        // Suppress effect writes when RGB is explicitly forced OFF (e.g., Night Quiet overlay).
    } else if let Some(eff) = desired_eff {
        next_rule_eff_overridden = true;
        if last_eff != Some(eff) {
            send_effect = Some(eff.clone());
        }
    } else if rule_eff_overridden {
        if let Some(base_eff) = baseline_eff {
            if last_eff != Some(base_eff) {
                send_effect = Some(base_eff.clone());
            }
        }
        next_rule_eff_overridden = false;
    }

    RgbSyncPlan {
        send_switch,
        next_rule_sw_overridden,
        sleep_after_switch_ms,
        send_effect,
        next_rule_eff_overridden,
    }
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
    hotkeys_notify: Arc<Notify>,
    force_reconnect: Arc<AtomicBool>,
    suspended: Arc<AtomicBool>,
    last_resume_ms: Arc<AtomicI64>,
    rule_engine: Arc<Mutex<RuleEngine>>,
    curve_eval: Arc<Mutex<CurveEvaluator>>,
    thermal_tracker: Arc<Mutex<ThermalTracker>>,
    specs: Arc<RwLock<Option<HardwareSpecs>>>,
    last_applied_rpm: Arc<Mutex<Option<u16>>>,
    last_applied_rgb_sw: Arc<Mutex<Option<bool>>>,
    last_applied_lcd_sw: Arc<Mutex<Option<bool>>>,
    last_applied_rgb_eff: Arc<Mutex<Option<RgbEffectConfig>>>,
    baseline_rgb_sw: Arc<Mutex<Option<bool>>>,
    baseline_rgb_eff: Arc<Mutex<Option<RgbEffectConfig>>>,
    baseline_lcd_sw: Arc<Mutex<Option<bool>>>,
    rule_rgb_sw_overridden: Arc<Mutex<bool>>,
    rule_rgb_eff_overridden: Arc<Mutex<bool>>,
    rule_lcd_sw_overridden: Arc<Mutex<bool>>,
}

impl EngineHandle {
    pub fn new(config_path: PathBuf) -> Self {
        let config = AppConfig::load_or_default(&config_path);
        let sessions_path = config_path.with_file_name("sessions.json");
        let lhm_url = config.general.lhm_url.clone();
        let initial_dev = DeviceSnapshot::default();
        let (gear_key, gear_source, effective_gears) = resolve_effective_gears(&config, &initial_dev);
        let initial_status = EngineStatus {
            timestamp_ms: now_ms(),
            device: initial_dev,
            telemetry: None,
            evaluation: None,
            target_rpm: None,
            active_curve_temp_c: None,
            conflicts: detect_official_conflicts(),
            history: Vec::new(),
            audio_level: 0,
            wallpaper_upload: WallpaperUploadState::default(),
            is_elevated: is_process_elevated(),
            effective_gears,
            gear_profile_key: gear_key,
            gear_source,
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
            hotkeys_notify: Arc::new(Notify::new()),
            force_reconnect: Arc::new(AtomicBool::new(false)),
            suspended: Arc::new(AtomicBool::new(false)),
            last_resume_ms: Arc::new(AtomicI64::new(0)),
            rule_engine: Arc::new(Mutex::new(RuleEngine::new())),
            curve_eval: Arc::new(Mutex::new(CurveEvaluator::new())),
            thermal_tracker: Arc::new(Mutex::new(ThermalTracker::load(sessions_path))),
            specs: Arc::new(RwLock::new(None)),
            last_applied_rpm: Arc::new(Mutex::new(None)),
            last_applied_rgb_sw: Arc::new(Mutex::new(None)),
            last_applied_lcd_sw: Arc::new(Mutex::new(None)),
            last_applied_rgb_eff: Arc::new(Mutex::new(None)),
            baseline_rgb_sw: Arc::new(Mutex::new(None)),
            baseline_rgb_eff: Arc::new(Mutex::new(None)),
            baseline_lcd_sw: Arc::new(Mutex::new(None)),
            rule_rgb_sw_overridden: Arc::new(Mutex::new(false)),
            rule_rgb_eff_overridden: Arc::new(Mutex::new(false)),
            rule_lcd_sw_overridden: Arc::new(Mutex::new(false)),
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

        let live_dev = if let Some(client) = self.client.read().await.clone() {
            Some(client.snapshot_state().await)
        } else {
            None
        };
        let dev_for_eval = live_dev.clone().unwrap_or_default();
        let (gear_key, gear_source, effective_gears) = resolve_effective_gears(&cfg, &dev_for_eval);

        let (mut target_rpm, curve_temp) = match &eval.resolved_action.cooling {
            Some(CoolingAction::FanOff) => (Some(0u16), None),
            Some(CoolingAction::Gear(g)) => (Some(gear_to_rpm_with_presets(*g, &effective_gears)), None),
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
            st.effective_gears = effective_gears;
            st.gear_profile_key = gear_key;
            st.gear_source = gear_source;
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
                        Some(bs_transport::detect_conflicts_from_processes(
                            procs.iter().map(|p| (p.pid, p.name.as_str())),
                        ))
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
                let snap = eval_handle.status.read().await.clone();
                let (cpu_t, gpu_t, ts_ms) = if let Some(ref t) = snap.telemetry {
                    (t.cpu_temp_c, t.gpu_temp_c, t.timestamp_ms)
                } else {
                    (None, None, now_ms())
                };
                let win_id = snap
                    .evaluation
                    .as_ref()
                    .and_then(|e| e.winning_rule_id.as_deref());
                let win_name = snap
                    .evaluation
                    .as_ref()
                    .and_then(|e| e.winning_rule_name.as_deref());
                let active_label = snap
                    .evaluation
                    .as_ref()
                    .map(|e| e.summary.clone())
                    .unwrap_or_default();
                let cooling_label = format_cooling_label(
                    snap.evaluation
                        .as_ref()
                        .and_then(|e| e.resolved_action.cooling.as_ref()),
                    &snap.effective_gears,
                );
                let sample = ThermalSample {
                    timestamp_ms: ts_ms,
                    cpu_temp_c: cpu_t,
                    gpu_temp_c: gpu_t,
                    rpm: snap.device.current_rpm,
                    target_rpm: snap.target_rpm,
                    active_rule: active_label,
                };
                eval_handle
                    .thermal_tracker
                    .lock()
                    .await
                    .record_sample(sample, win_id, win_name, &cooling_label);
            }
        });

        // 2. Event-driven device-sync task: wakes immediately on override/config/hotplug.
        tokio::spawn(async move {
            let mut last_reconnect_attempt = 0i64;
            let mut last_lcd_push = 0i64;
            let mut pending_usb_upgrade = false;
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
                if self.suspended.load(Ordering::SeqCst) {
                    tokio::select! {
                        _ = self.device_notify.notified() => {}
                        _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                    }
                    continue;
                }

                let tick_ms = now_ms();
                let cfg = self.config.read().await.clone();

                if self.force_reconnect.swap(false, Ordering::SeqCst) {
                    last_reconnect_attempt = 0;
                }

                // Seamless BLE -> USB upgrade when USB cooler arrives in Auto mode.
                if pending_usb_upgrade {
                    pending_usb_upgrade = false;
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    match CoolerClient::connect_usb_first().await {
                        Ok(usb_client) => {
                            info!("upgrading active BLE connection to USB HID");
                            self.attach_client(usb_client).await;
                        }
                        Err(e) => {
                            debug!(err = %e, "USB upgrade attempt skipped; keeping BLE connection");
                        }
                    }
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
                    let live_snap = client.snapshot_state().await;
                    let caps = live_snap.capabilities.clone();
                    let (_, _, effective_gears) = resolve_effective_gears(&cfg, &live_snap);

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
                                if last.is_none() || *last == Some(0) {
                                    if let Err(e) = client.set_fan_switch(true).await {
                                        warn!("set_fan_switch(true) failed: {e}");
                                        fan_ready = false;
                                    }
                                }
                                if fan_ready {
                                    let cfg_cmd = CoolingConfig::Fixed {
                                        flag: 0,
                                        gear: rpm_to_gear_with_presets(rpm, &effective_gears),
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

                    if caps.supports_rgb {
                        let last_sw = *self.last_applied_rgb_sw.lock().await;
                        let last_eff = self.last_applied_rgb_eff.lock().await.clone();
                        let base_sw = *self.baseline_rgb_sw.lock().await;
                        let base_eff = self.baseline_rgb_eff.lock().await.clone();
                        let sw_ovr = *self.rule_rgb_sw_overridden.lock().await;
                        let eff_ovr = *self.rule_rgb_eff_overridden.lock().await;

                        let plan = plan_rgb_sync(
                            desired.rgb_switch,
                            desired.rgb_effect.as_ref(),
                            last_sw,
                            last_eff.as_ref(),
                            base_sw,
                            base_eff.as_ref(),
                            sw_ovr,
                            eff_ovr,
                        );

                        let mut sw_ok = true;
                        if let Some(sw) = plan.send_switch {
                            match client.set_rgb_switch(sw).await {
                                Ok(()) => {
                                    *self.last_applied_rgb_sw.lock().await = Some(sw);
                                    *self.rule_rgb_sw_overridden.lock().await =
                                        plan.next_rule_sw_overridden;
                                    if plan.sleep_after_switch_ms > 0 {
                                        tokio::time::sleep(Duration::from_millis(
                                            plan.sleep_after_switch_ms,
                                        ))
                                        .await;
                                    }
                                }
                                Err(e) => {
                                    warn!("set_rgb_switch({sw}) failed: {e}");
                                    sw_ok = false;
                                }
                            }
                        } else {
                            *self.rule_rgb_sw_overridden.lock().await =
                                plan.next_rule_sw_overridden;
                        }

                        if sw_ok {
                            if let Some(eff) = plan.send_effect {
                                match client.set_rgb_effect(eff.clone()).await {
                                    Ok(()) => {
                                        *self.last_applied_rgb_eff.lock().await = Some(eff);
                                        *self.rule_rgb_eff_overridden.lock().await =
                                            plan.next_rule_eff_overridden;
                                    }
                                    Err(e) => warn!("set_rgb_effect failed: {e}"),
                                }
                            } else {
                                *self.rule_rgb_eff_overridden.lock().await =
                                    plan.next_rule_eff_overridden;
                            }
                        }
                    }

                    if caps.supports_lcd {
                        if let Some(lcd_sw) = desired.lcd_switch {
                            *self.rule_lcd_sw_overridden.lock().await = true;
                            let mut last = self.last_applied_lcd_sw.lock().await;
                            if *last != Some(lcd_sw) {
                                match client.set_lcd_switch(lcd_sw).await {
                                    Ok(()) => *last = Some(lcd_sw),
                                    Err(e) => warn!("set_lcd_switch({lcd_sw}) failed: {e}"),
                                }
                            }
                        } else if *self.rule_lcd_sw_overridden.lock().await {
                            if let Some(base_lcd) = *self.baseline_lcd_sw.lock().await {
                                let mut last = self.last_applied_lcd_sw.lock().await;
                                if *last != Some(base_lcd) {
                                    match client.set_lcd_switch(base_lcd).await {
                                        Ok(()) => {
                                            *last = Some(base_lcd);
                                            *self.rule_lcd_sw_overridden.lock().await = false;
                                        }
                                        Err(e) => warn!(
                                            "restore baseline set_lcd_switch({base_lcd}) failed: {e}"
                                        ),
                                    }
                                } else {
                                    *self.rule_lcd_sw_overridden.lock().await = false;
                                }
                            } else {
                                *self.rule_lcd_sw_overridden.lock().await = false;
                            }
                        }
                    }

                    // Periodic LCD telemetry push (0x07) — sent after control commands.
                    if caps.supports_lcd
                        && cfg.general.lcd_push_enabled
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
                                    if !dev_connected {
                                        last_reconnect_attempt = 0;
                                    } else if cfg.general.transport_preference
                                        == TransportPreference::Auto
                                        && dev_transport_kind == Some(TransportKind::Ble)
                                    {
                                        pending_usb_upgrade = true;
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

    async fn attach_client(&self, client: CoolerClient) -> DeviceSnapshot {
        let cfg = self.config.read().await.clone();
        let snap = client.refresh_all_state().await;
        if snap.capabilities.supports_lcd {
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
        }
        let client_arc = Arc::new(client);
        *self.client.write().await = Some(client_arc);
        // Seed baseline RGB & LCD state from live device readback
        *self.baseline_rgb_sw.lock().await = snap.rgb_switch;
        *self.baseline_rgb_eff.lock().await = snap.rgb_effect.clone();
        *self.baseline_lcd_sw.lock().await = snap.lcd_switch;
        *self.rule_rgb_sw_overridden.lock().await = false;
        *self.rule_rgb_eff_overridden.lock().await = false;
        *self.rule_lcd_sw_overridden.lock().await = false;
        // Force re-apply next wake so rules sync immediately on reconnect
        *self.last_applied_rpm.lock().await = None;
        *self.last_applied_rgb_sw.lock().await = None;
        *self.last_applied_lcd_sw.lock().await = None;
        *self.last_applied_rgb_eff.lock().await = None;
        let key = gear_profile_key(snap.driver_id.as_deref(), snap.brand.as_deref(), snap.model);
        if cfg.general.last_gear_profile_key.as_deref() != Some(&key) {
            let mut next_cfg = self.config.read().await.clone();
            next_cfg.general.last_gear_profile_key = Some(key);
            let _ = next_cfg.save_atomic(&self.config_path);
            *self.config.write().await = next_cfg;
        }
        self.status.write().await.device = snap.clone();
        self.evaluate_now().await;
        self.device_notify.notify_one();
        info!(
            model = %snap.model.display_name(),
            brand = ?snap.brand,
            driver = ?snap.driver_id,
            transport = ?snap.transport_kind,
            fw = ?snap.firmware_version,
            "connected to cooler"
        );
        snap
    }

    pub async fn try_connect(&self) -> Result<DeviceSnapshot, String> {
        let cfg = self.config.read().await.clone();
        let client = if let Some(ref pref_id) = cfg.general.preferred_device_id {
            match CoolerClient::connect_discovered(pref_id).await {
                Ok(c) => c,
                Err(e) => {
                    debug!(target = %pref_id, err = %e, "preferred cooler unavailable, falling back to auto discovery");
                    CoolerClient::connect_auto(cfg.general.transport_preference)
                        .await
                        .map_err(|e| e.to_string())?
                }
            }
        } else {
            CoolerClient::connect_auto(cfg.general.transport_preference)
                .await
                .map_err(|e| e.to_string())?
        };
        Ok(self.attach_client(client).await)
    }

    pub async fn connect_device(
        &self,
        device_id: String,
        save_preference: bool,
    ) -> Result<DeviceSnapshot, String> {
        self.disconnect_device().await;
        let client = CoolerClient::connect_discovered(&device_id)
            .await
            .map_err(|e| e.to_string())?;
        if save_preference {
            let mut new_cfg = self.config.read().await.clone();
            new_cfg.general.preferred_device_id = Some(device_id);
            let _ = new_cfg.save_atomic(&self.config_path);
            *self.config.write().await = new_cfg;
        }
        Ok(self.attach_client(client).await)
    }

    pub async fn discover_coolers(&self, scan_ble_secs: u64) -> Vec<DiscoveredCooler> {
        let mut found = CoolerClient::discover_coolers(scan_ble_secs.clamp(1, 10)).await;
        let active_transport = if let Some(c) = self.client.read().await.clone() {
            let snap = c.snapshot_state().await;
            if snap.connected { snap.transport } else { None }
        } else {
            None
        };
        if let Some(ref tr) = active_transport {
            let active_id_low = tr.device_id.to_ascii_lowercase();
            for item in &mut found {
                if tr.kind == TransportKind::Usb && item.transport_kind == TransportKind::Usb {
                    if let Some(p) = item.id.strip_prefix("usb:") {
                        if p.eq_ignore_ascii_case(&tr.device_id) {
                            item.connected = true;
                        }
                    }
                } else if tr.kind == TransportKind::Ble && item.transport_kind == TransportKind::Ble {
                    if let Some(id) = item.id.strip_prefix("ble:id:") {
                        if id.to_ascii_lowercase() == active_id_low {
                            item.connected = true;
                        }
                    } else if let Some(rest) = item.id.strip_prefix("ble:addr:") {
                        let addr_hex = rest.split(':').next().unwrap_or("").to_ascii_lowercase();
                        if !addr_hex.is_empty() && active_id_low.replace(':', "").contains(&addr_hex) {
                            item.connected = true;
                        }
                    }
                }
            }
        }
        found
    }

    pub fn list_drivers(&self) -> Vec<DriverDescriptor> {
        DriverRegistry::default().list_descriptors()
    }

    pub async fn sync_device_gears(&self) -> Result<Vec<GearPreset>, String> {
        let client = self
            .client
            .read()
            .await
            .clone()
            .ok_or_else(|| "散热器未连接".to_string())?;
        // Read 0x26 on-demand without permanently overwriting verified brand defaults,
        // because dynamic curve writes can alter BRB02's stored gear slot values.
        let mut gears = client.snapshot_state().await.capabilities.gears;
        let mut updated_any = false;
        for g in gears.iter_mut() {
            match client.query_any_cooling_config(0, g.gear).await {
                Ok(CoolingConfig::Fixed { rpm, .. }) if (300..=8000).contains(&rpm) => {
                    g.rpm = rpm;
                    updated_any = true;
                }
                Ok(_) => {}
                Err(_) => {
                    if !updated_any {
                        break;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        if !updated_any {
            return Err("当前设备未响应 0x26 原版档位查询，已保持品牌或自定义默认值".to_string());
        }
        Ok(gears)
    }

    pub async fn status(&self) -> EngineStatus {
        let cfg = self.config.read().await.clone();
        let mut st = self.status.read().await.clone();
        if let Some(client) = self.client.read().await.clone() {
            st.device = client.snapshot_state().await;
        }
        let (key, source, gears) = resolve_effective_gears(&cfg, &st.device);
        st.gear_profile_key = key;
        st.gear_source = source;
        st.effective_gears = gears;
        st
    }

    pub async fn thermal_history(&self, minutes: u32) -> ThermalHistoryResponse {
        self.thermal_tracker.lock().await.snapshot(minutes)
    }

    pub async fn toggle_manual_session(&self, label: Option<String>) -> ThermalHistoryResponse {
        let snap = self.status().await;
        let cooling_label = format_cooling_label(
            snap.evaluation
                .as_ref()
                .and_then(|e| e.resolved_action.cooling.as_ref()),
            &snap.effective_gears,
        );
        let mut tracker = self.thermal_tracker.lock().await;
        tracker.toggle_manual_session(label, cooling_label, now_ms());
        tracker.snapshot(30)
    }

    pub async fn clear_thermal_sessions(&self) {
        self.thermal_tracker.lock().await.clear_sessions();
    }

    pub async fn finalize_active_session(&self) {
        self.thermal_tracker
            .lock()
            .await
            .finalize_if_active(now_ms());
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

    /// Notifier signaled when `global_hotkeys_enabled` changes in config.
    pub fn hotkeys_notifier(&self) -> Arc<Notify> {
        Arc::clone(&self.hotkeys_notify)
    }

    /// Signals the desktop shell to restore and focus the main window.
    pub fn request_show_window(&self) {
        self.show_window_notify.notify_one();
    }

    /// Best-effort suspend hook: pauses sync loop and stops the cooler fan before sleep.
    pub async fn handle_system_suspend(&self) {
        self.suspended.store(true, Ordering::SeqCst);
        let sleep_fan_off = self.config.read().await.general.sleep_fan_off;
        if !sleep_fan_off {
            return;
        }
        if let Some(client) = self.client.read().await.clone() {
            match tokio::time::timeout(
                Duration::from_millis(1200),
                client.set_fan_switch(false),
            )
            .await
            {
                Ok(Ok(())) => {
                    *self.last_applied_rpm.lock().await = Some(0);
                    info!("system suspending: cooler fan stopped");
                }
                Ok(Err(e)) => warn!("system suspend fan-off failed: {e}"),
                Err(_) => warn!("system suspend fan-off timed out"),
            }
        }
    }

    /// Resume hook: drops stale BLE/USB handle and triggers an immediate reconnect.
    pub async fn handle_system_resume(&self) {
        let now = now_ms();
        let was_suspended = self.suspended.swap(false, Ordering::SeqCst);
        let prev = self.last_resume_ms.swap(now, Ordering::SeqCst);
        if !was_suspended && now.saturating_sub(prev) < 3000 {
            debug!("ignoring duplicate system resume notification");
            return;
        }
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
                "brand": st.device.brand,
                "driver_id": st.device.driver_id,
                "capabilities": st.device.capabilities,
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
                "preferred_device_id": cfg.general.preferred_device_id,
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
        let (prev_startup, prev_admin, prev_min, prev_hotkeys) = {
            let g = self.config.read().await;
            (
                g.general.launch_on_startup,
                g.general.launch_as_admin,
                g.general.start_minimized,
                g.general.global_hotkeys_enabled,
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
        let next_hotkeys = new_cfg.general.global_hotkeys_enabled;
        new_cfg.save_atomic(&self.config_path)?;
        if let Ok(mut g) = self.lhm_url_shared.lock() {
            *g = new_cfg.general.lhm_url.clone();
        }
        *self.config.write().await = new_cfg.clone();
        if prev_hotkeys != next_hotkeys {
            self.hotkeys_notify.notify_one();
        }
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
        let cached = self.latest_processes.read().await.clone();
        if !cached.is_empty() {
            return cached;
        }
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
        *self.baseline_lcd_sw.lock().await = Some(on);
        *self.rule_lcd_sw_overridden.lock().await = false;

        // Clear legacy default lcd_switch pins so the background loop doesn't revert direct toggles.
        let need_clear_defaults = {
            let cfg = self.config.read().await;
            cfg.ac_default.lcd_switch.is_some() || cfg.battery_default.lcd_switch.is_some()
        };
        if need_clear_defaults {
            let mut next_cfg = self.config.read().await.clone();
            next_cfg.ac_default.lcd_switch = None;
            next_cfg.battery_default.lcd_switch = None;
            if let Err(e) = next_cfg.save_atomic(&self.config_path) {
                warn!("failed to clear default lcd_switch in config: {e}");
            }
            *self.config.write().await = next_cfg;
            self.evaluate_now().await;
        }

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

/// Resolves the active gear RPM table with strict 4-tier priority:
/// 1. User Custom (`cfg.gear_profiles[profile_key]`)
/// 2. Live Device Firmware Readback (`dev.firmware_gears` from `0x26`)
/// 3. Brand / Model Default (`brand_default_gears`)
/// 4. Universal Fallback Default (`1200 / 2134 / 3067 / 3534`)
pub fn resolve_effective_gears(
    cfg: &AppConfig,
    dev: &DeviceSnapshot,
) -> (String, String, Vec<GearPreset>) {
    let profile_key = if dev.connected {
        gear_profile_key(dev.driver_id.as_deref(), dev.brand.as_deref(), dev.model)
    } else if let Some(ref last_key) = cfg.general.last_gear_profile_key {
        if !last_key.trim().is_empty() {
            last_key.clone()
        } else {
            "default".into()
        }
    } else {
        "default".into()
    };

    if let Some(custom) = cfg.gear_profiles.get(&profile_key) {
        if !custom.is_empty() {
            return (profile_key, "custom".into(), custom.clone());
        }
    }

    if dev.connected {
        if let Some(ref fw) = dev.firmware_gears {
            if !fw.is_empty() {
                return (profile_key, "device_firmware".into(), fw.clone());
            }
        }
        let (brand_gears, _, _, is_brand_specific) =
            brand_default_gears(dev.brand.as_deref(), dev.model);
        if is_brand_specific {
            return (profile_key, "brand_default".into(), brand_gears);
        }
    }

    let (fallback, _, _, _) = brand_default_gears(None, CoolerModel::Unknown);
    (profile_key, "default".into(), fallback)
}

pub fn gear_to_rpm_with_presets(gear: u8, gears: &[GearPreset]) -> u16 {
    gears
        .iter()
        .find(|g| g.gear == gear)
        .map(|g| g.rpm)
        .unwrap_or_else(|| CoolingAction::gear_to_rpm(gear))
}

fn format_cooling_label(action: Option<&CoolingAction>, gears: &[GearPreset]) -> String {
    match action {
        Some(CoolingAction::Gear(g)) => {
            let rpm = gear_to_rpm_with_presets(*g, gears);
            format!("{g}档 ({rpm} RPM)")
        }
        Some(CoolingAction::FixedRpm(rpm)) => format!("{rpm} RPM"),
        Some(CoolingAction::Curve(id)) => format!("曲线:{id}"),
        Some(CoolingAction::FanOff) => "停转".into(),
        None => "默认".into(),
    }
}

pub fn rpm_to_gear_with_presets(rpm: u16, gears: &[GearPreset]) -> u8 {
    gears
        .iter()
        .min_by_key(|g| (g.rpm as i32 - rpm as i32).unsigned_abs())
        .map(|g| g.gear)
        .unwrap_or_else(|| {
            if rpm <= 1650 {
                1
            } else if rpm <= 2600 {
                2
            } else if rpm <= 3300 {
                3
            } else {
                4
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bs_transport::make_four_gears;

    #[test]
    fn four_tier_gear_resolution_and_mapping() {
        let mut cfg = AppConfig::default();

        // Tier 4: disconnected, no saved profile -> universal default
        let offline = DeviceSnapshot::default();
        let (k, src, g) = resolve_effective_gears(&cfg, &offline);
        assert_eq!(k, "default");
        assert_eq!(src, "default");
        assert_eq!(gear_to_rpm_with_presets(2, &g), 2134);

        // Tier 3: connected Flydigi -> brand default
        let mut dev = DeviceSnapshot {
            connected: true,
            brand: Some("Flydigi".into()),
            model: CoolerModel::Unknown,
            ..Default::default()
        };
        let (k3, src3, g3) = resolve_effective_gears(&cfg, &dev);
        assert_eq!(k3, "flydigi:Unknown");
        assert_eq!(src3, "brand_default");
        assert_eq!(g3.iter().map(|p| p.rpm).collect::<Vec<_>>(), vec![1400, 2000, 2600, 3000]);
        assert_eq!(rpm_to_gear_with_presets(2050, &g3), 2);
        assert_eq!(rpm_to_gear_with_presets(2900, &g3), 4);

        // Tier 2: connected with firmware 0x26 readback overrides brand default
        dev.firmware_gears = Some(make_four_gears([1300, 2100, 2900, 3600]));
        let (_, src2, g2) = resolve_effective_gears(&cfg, &dev);
        assert_eq!(src2, "device_firmware");
        assert_eq!(gear_to_rpm_with_presets(1, &g2), 1300);

        // Tier 1: user custom overrides firmware readback
        cfg.gear_profiles
            .insert(k3.clone(), make_four_gears([1100, 1900, 2700, 3300]));
        let (_, src1, g1) = resolve_effective_gears(&cfg, &dev);
        assert_eq!(src1, "custom");
        assert_eq!(gear_to_rpm_with_presets(2, &g1), 1900);
        assert_eq!(rpm_to_gear_with_presets(2750, &g1), 3);
    }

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

    #[test]
    fn startup_task_xml_and_helpers() {
        let sid = current_user_sid().expect("current_user_sid must succeed");
        assert!(sid.starts_with("S-1-"), "unexpected SID: {sid}");

        let path = r"D:\项目管理\Shark & Box <Test>\sharkbox-desktop.exe";
        let xml_normal = build_startup_task_xml(path, false, &sid);
        assert!(xml_normal.contains(r"<Command>D:\项目管理\Shark &amp; Box &lt;Test&gt;\sharkbox-desktop.exe</Command>"));
        assert!(!xml_normal.contains("<Arguments>"));
        assert!(xml_normal.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml_normal.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"));
        assert!(xml_normal.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml_normal.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml_normal.contains("<LogonType>InteractiveToken</LogonType>"));

        let xml_min = build_startup_task_xml(path, true, &sid);
        assert!(xml_min.contains("<Arguments>--minimized</Arguments>"));

        let encoded = encode_utf16le_bom(&xml_min);
        assert_eq!(&encoded[..2], &[0xFF, 0xFE]);
        let units: Vec<u16> = encoded[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(String::from_utf16(&units).unwrap(), xml_min);

        assert_eq!(decode_windows_output(b"  hello utf8 \r\n"), "hello utf8");
        assert_eq!(decode_windows_output(b""), "");
        let non_utf8: &[u8] = &[0xB4, 0xED, 0xCE, 0xF3]; // GBK "错误"
        let decoded = decode_windows_output(non_utf8);
        assert!(!decoded.is_empty());
    }

    #[test]
    fn rgb_sync_plan_prevents_flicker_and_respects_night_quiet() {
        let eff = RgbEffectConfig {
            mode: 2,
            sub_mode: 1,
            param: 2750,
            brightness: 80,
            speed: 20,
            r: 0x10,
            g: 0xD9,
            b: 0x98,
        };
        let base_eff = RgbEffectConfig {
            mode: 1,
            sub_mode: 0,
            param: 0,
            brightness: 50,
            speed: 10,
            r: 0xFF,
            g: 0xFF,
            b: 0xFF,
        };

        // 1. Baseline RGB OFF + rule with rgb_effect only:
        //    Tick 1 turns switch ON + sends effect.
        let p1 = plan_rgb_sync(
            None,
            Some(&eff),
            Some(false),
            Some(&base_eff),
            Some(false),
            Some(&base_eff),
            false,
            false,
        );
        assert_eq!(p1.send_switch, Some(true));
        assert_eq!(p1.sleep_after_switch_ms, 50);
        assert!(p1.next_rule_sw_overridden);
        assert_eq!(p1.send_effect, Some(eff.clone()));
        assert!(p1.next_rule_eff_overridden);

        //    Tick 2 with same state must send NOTHING (no infinite flicker loop!).
        let p2 = plan_rgb_sync(
            None,
            Some(&eff),
            Some(true),
            Some(&eff),
            Some(false),
            Some(&base_eff),
            p1.next_rule_sw_overridden,
            p1.next_rule_eff_overridden,
        );
        assert_eq!(p2.send_switch, None);
        assert_eq!(p2.send_effect, None);
        assert!(p2.next_rule_sw_overridden);
        assert!(p2.next_rule_eff_overridden);

        //    Tick 3 when rule exits restores baseline switch OFF and clears overrides.
        let p3 = plan_rgb_sync(
            None,
            None,
            Some(true),
            Some(&eff),
            Some(false),
            Some(&base_eff),
            p2.next_rule_sw_overridden,
            p2.next_rule_eff_overridden,
        );
        assert_eq!(p3.send_switch, Some(false));
        assert!(!p3.next_rule_sw_overridden);
        assert_eq!(p3.send_effect, Some(base_eff.clone()));
        assert!(!p3.next_rule_eff_overridden);

        // 2. Night Quiet overlay (rgb_switch=Some(false)) + game rule (rgb_effect=Some(eff))
        //    must turn switch OFF and suppress effect writes.
        let p_night = plan_rgb_sync(
            Some(false),
            Some(&eff),
            Some(true),
            Some(&base_eff),
            Some(true),
            Some(&base_eff),
            false,
            false,
        );
        assert_eq!(p_night.send_switch, Some(false));
        assert_eq!(p_night.send_effect, None);
    }
}
