use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bs_protocol::{
    encode_rgba_to_rgb565_be, CoolingConfig, DecorativeLightConfig, GearLightConfig, LcdShowItem,
    Request, RgbEffectConfig, LCD_DEFAULT_SLOT_X, LCD_DEFAULT_SLOT_Y, LCD_IMAGE_BYTE_LEN,
    LCD_SCREEN_HEIGHT, LCD_SCREEN_WIDTH, LONG_FRAME_MAX_CHUNK,
};
use bs_telemetry::{
    scan_game_directories, AudioSpectrumMonitor, HardwareSpecs, ProcessMonitor, RunningProcess,
    TelemetryCollector, TelemetrySnapshot,
};
use bs_transport::{
    detect_official_conflicts, stop_official_conflicts, ConflictingProcess, CoolerClient,
    DeviceSnapshot, StopResult, TransportKind, TransportPreference, UsbHotplugEvent,
    UsbHotplugWatcher,
};
use chrono::{Local, Timelike};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, RwLock};
use tracing::{debug, info, warn};
use windows::core::{w, HSTRING};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_SZ,
};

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

pub fn set_launch_on_startup(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = format!("\"{}\"", exe.to_string_lossy());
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
        let res = if enabled {
            let wide: Vec<u16> = HSTRING::from(exe_str).as_wide().iter().copied().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(hkey, w!("SharkBoxRS"), 0, REG_SZ, Some(bytes))
        } else {
            RegDeleteValueW(hkey, w!("SharkBoxRS"))
        };
        let _ = RegCloseKey(hkey);
        if res.is_err() && enabled {
            return Err(format!("RegSetValueExW failed: {res:?}"));
        }
        Ok(())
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

#[derive(Clone)]
pub struct EngineHandle {
    config_path: PathBuf,
    config: Arc<RwLock<AppConfig>>,
    client: Arc<RwLock<Option<Arc<CoolerClient>>>>,
    status: Arc<RwLock<EngineStatus>>,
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
        };
        Self {
            config_path,
            config: Arc::new(RwLock::new(config)),
            client: Arc::new(RwLock::new(None)),
            status: Arc::new(RwLock::new(initial_status)),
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

    pub fn spawn_background(self) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let lhm_url = self.config.read().await.general.lhm_url.clone();
            let mut collector = TelemetryCollector::new(lhm_url);
            let mut proc_mon = ProcessMonitor::new();
            let specs = collector.hardware_specs();
            *self.specs.write().await = Some(specs);

            let mut last_reconnect_attempt = 0i64;
            let mut last_lcd_push = 0i64;
            let mut last_conflict_scan = 0i64;
            let mut audio_monitor: Option<AudioSpectrumMonitor> = None;
            let mut last_audio_level = 0u8;
            let mut last_audio_push = 0i64;

            // Best-effort USB HID hotplug watcher (VID_E2B7) for instant wired/wireless switching.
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

                // Periodic conflict check (every 5s)
                if tick_ms - last_conflict_scan >= 5000 {
                    last_conflict_scan = tick_ms;
                    let conflicts = detect_official_conflicts();
                    self.status.write().await.conflicts = conflicts;
                }

                // Auto-connect / reconnect BRB02 every 5s when disconnected
                let client_opt = self.client.read().await.clone();
                let connected = if let Some(ref c) = client_opt {
                    c.snapshot_state().await.connected
                } else {
                    false
                };
                if !connected && tick_ms - last_reconnect_attempt >= 5000 {
                    last_reconnect_attempt = tick_ms;
                    if let Err(e) = self.try_connect().await {
                        debug!("auto-connect BRB02 skipped/failed: {e}");
                    }
                }

                // Sample telemetry & processes off the async runtime thread
                collector.set_lhm_url(cfg.general.lhm_url.clone());
                let tel = collector.sample();
                let (_fg, procs) = proc_mon.snapshot();

                // Evaluate Pavise-style priority rule engine
                let ctx = EvalContext::now_with(
                    procs,
                    tel.power,
                    tel.cpu_temp_c,
                    tel.gpu_temp_c,
                );
                let (eval, history) = {
                    let mut eng = self.rule_engine.lock().await;
                    let res = eng.evaluate(&ctx, &cfg, tick_ms);
                    (res, eng.history())
                };

                // Resolve target RPM from cooling action + optional cap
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
                                .evaluate(curve, tel.cpu_temp_c, tel.gpu_temp_c, tick_ms);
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

                // Push changes to connected BRB02 cooler (only when delta changes to avoid BLE spam)
                let dev_snap = if let Some(client) = self.client.read().await.clone() {
                    if let Some(rpm) = target_rpm {
                        let mut last = self.last_applied_rpm.lock().await;
                        if last.map_or(true, |prev| prev != rpm) {
                            let gear = rpm_to_gear(rpm);
                            if rpm == 0 {
                                if let Err(e) = client.set_fan_switch(false).await {
                                    warn!("set_fan_switch(false) failed: {e}");
                                }
                            } else {
                                let cfg_cmd = CoolingConfig::Fixed {
                                    flag: 0,
                                    gear,
                                    rpm,
                                };
                                if let Err(e) = client.set_cooling_config(cfg_cmd).await {
                                    warn!("set_cooling_config({rpm}) failed: {e}");
                                }
                            }
                            *last = Some(rpm);
                        }
                    }

                    if let Some(rgb_sw) = eval.resolved_action.rgb_switch {
                        *self.rule_rgb_sw_overridden.lock().await = true;
                        let mut last = self.last_applied_rgb_sw.lock().await;
                        if *last != Some(rgb_sw) {
                            if let Err(e) = client.set_rgb_switch(rgb_sw).await {
                                warn!("set_rgb_switch({rgb_sw}) failed: {e}");
                            }
                            *last = Some(rgb_sw);
                        }
                    } else {
                        let was_overridden = {
                            let mut ov = self.rule_rgb_sw_overridden.lock().await;
                            let prev = *ov;
                            *ov = false;
                            prev
                        };
                        if was_overridden {
                            if let Some(base_sw) = *self.baseline_rgb_sw.lock().await {
                                let mut last = self.last_applied_rgb_sw.lock().await;
                                if *last != Some(base_sw) {
                                    if let Err(e) = client.set_rgb_switch(base_sw).await {
                                        warn!("restore baseline set_rgb_switch({base_sw}) failed: {e}");
                                    }
                                    *last = Some(base_sw);
                                }
                            }
                        }
                    }

                    if let Some(ref eff) = eval.resolved_action.rgb_effect {
                        *self.rule_rgb_eff_overridden.lock().await = true;
                        // Ensure RGB switch turns ON if rule sets an effect without explicitly disabling RGB
                        if eval.resolved_action.rgb_switch.is_none() {
                            let mut last_sw = self.last_applied_rgb_sw.lock().await;
                            if *last_sw == Some(false) {
                                if let Err(e) = client.set_rgb_switch(true).await {
                                    warn!("auto set_rgb_switch(true) for effect failed: {e}");
                                }
                                *last_sw = Some(true);
                                *self.rule_rgb_sw_overridden.lock().await = true;
                                tokio::time::sleep(Duration::from_millis(50)).await;
                            }
                        }
                        let mut last = self.last_applied_rgb_eff.lock().await;
                        if last.as_ref() != Some(eff) {
                            if let Err(e) = client.set_rgb_effect(eff.clone()).await {
                                warn!("set_rgb_effect failed: {e}");
                            }
                            *last = Some(eff.clone());
                        }
                    } else {
                        let was_overridden = {
                            let mut ov = self.rule_rgb_eff_overridden.lock().await;
                            let prev = *ov;
                            *ov = false;
                            prev
                        };
                        if was_overridden {
                            if let Some(base_eff) = self.baseline_rgb_eff.lock().await.clone() {
                                let mut last = self.last_applied_rgb_eff.lock().await;
                                if last.as_ref() != Some(&base_eff) {
                                    if let Err(e) = client.set_rgb_effect(base_eff.clone()).await {
                                        warn!("restore baseline set_rgb_effect failed: {e}");
                                    }
                                    *last = Some(base_eff);
                                }
                            }
                        }
                    }

                    if let Some(lcd_sw) = eval.resolved_action.lcd_switch {
                        let mut last = self.last_applied_lcd_sw.lock().await;
                        if *last != Some(lcd_sw) {
                            if let Err(e) = client.set_lcd_switch(lcd_sw).await {
                                warn!("set_lcd_switch({lcd_sw}) failed: {e}");
                            }
                            *last = Some(lcd_sw);
                        }
                    }

                    // Periodic LCD telemetry push (0x07)
                    if cfg.general.lcd_push_enabled
                        && tick_ms - last_lcd_push >= cfg.general.lcd_push_interval_ms as i64
                    {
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

                    client.snapshot_state().await
                } else {
                    DeviceSnapshot::default()
                };

                // Determine whether WASAPI AudioSync streaming should be active right now.
                let eff_rgb_sw = dev_snap.rgb_switch.unwrap_or(false);
                let eff_rgb_mode = dev_snap.rgb_effect.as_ref().map(|e| e.mode).unwrap_or(0);
                let want_audio_sync =
                    dev_snap.connected && cfg.general.audio_sync_enabled && eff_rgb_sw && eff_rgb_mode == 7;
                if want_audio_sync {
                    if let Some(ref mon) = audio_monitor {
                        mon.set_sensitivity(cfg.general.audio_sync_sensitivity);
                    } else {
                        audio_monitor = Some(AudioSpectrumMonitor::start(cfg.general.audio_sync_sensitivity));
                    }
                } else if audio_monitor.take().is_some() {
                    last_audio_level = 0;
                    self.status.write().await.audio_level = 0;
                }
                let dev_connected = dev_snap.connected;
                let dev_transport_kind = dev_snap.transport_kind;

                // Update shared UI status snapshot
                {
                    let mut st = self.status.write().await;
                    st.timestamp_ms = tick_ms;
                    st.device = dev_snap;
                    st.telemetry = Some(tel);
                    st.evaluation = Some(eval);
                    st.target_rpm = target_rpm;
                    st.active_curve_temp_c = curve_temp;
                    st.history = history;
                    if !want_audio_sync {
                        st.audio_level = 0;
                    }
                }

                // Wait up to 1000ms, waking early for USB hotplug events or 50ms AudioSync updates.
                let deadline = tokio::time::Instant::now() + Duration::from_millis(1000);
                loop {
                    let now_inst = tokio::time::Instant::now();
                    if now_inst >= deadline {
                        break;
                    }
                    let wait_dur = if audio_monitor.is_some() {
                        (deadline - now_inst).min(Duration::from_millis(50))
                    } else {
                        deadline - now_inst
                    };

                    if let Some(ref mut rx) = hotplug_rx {
                        tokio::select! {
                            ev = rx.recv() => {
                                match ev {
                                    Some(UsbHotplugEvent::Arrived(sym)) => {
                                        info!(path = %sym, "USB cooler arrived");
                                        if !dev_connected
                                            || (cfg.general.transport_preference == TransportPreference::Auto
                                                && dev_transport_kind == Some(TransportKind::Ble))
                                        {
                                            last_reconnect_attempt = 0;
                                            break;
                                        }
                                    }
                                    Some(UsbHotplugEvent::Removed(sym)) => {
                                        info!(path = %sym, "USB cooler removed");
                                        if dev_transport_kind == Some(TransportKind::Usb) {
                                            last_reconnect_attempt = 0;
                                            break;
                                        }
                                    }
                                    None => {
                                        hotplug_rx = None;
                                    }
                                }
                            }
                            _ = tokio::time::sleep(wait_dur) => {}
                        }
                    } else {
                        tokio::time::sleep(wait_dur).await;
                    }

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
        // Force re-apply next tick so rules sync immediately on reconnect
        *self.last_applied_rpm.lock().await = None;
        *self.last_applied_rgb_sw.lock().await = None;
        *self.last_applied_lcd_sw.lock().await = None;
        *self.last_applied_rgb_eff.lock().await = None;
        info!(
            model = %snap.model.display_name(),
            transport = ?snap.transport_kind,
            fw = ?snap.firmware_version,
            "connected to Black Shark cooler"
        );
        Ok(snap)
    }

    pub async fn status(&self) -> EngineStatus {
        self.status.read().await.clone()
    }

    pub async fn hardware_specs(&self) -> Option<HardwareSpecs> {
        self.specs.read().await.clone()
    }

    pub async fn get_config(&self) -> AppConfig {
        self.config.read().await.clone()
    }

    pub async fn update_config(&self, new_cfg: AppConfig) -> Result<AppConfig, ConfigError> {
        let prev_startup = self.config.read().await.general.launch_on_startup;
        new_cfg.save_atomic(&self.config_path)?;
        if prev_startup != new_cfg.general.launch_on_startup {
            let _ = set_launch_on_startup(new_cfg.general.launch_on_startup);
        }
        *self.config.write().await = new_cfg.clone();
        Ok(new_cfg)
    }

    pub async fn simulate(&self, sim: SimulationInput) -> RuleEvaluationResult {
        let cfg = self.config.read().await.clone();
        RuleEngine::simulate(&sim, &cfg)
    }

    pub async fn apply_override(&self, req: OverrideRequest) {
        let t = now_ms();
        let mut eng = self.rule_engine.lock().await;
        if req.clear.unwrap_or(false) {
            eng.clear_manual_override(t);
            return;
        }
        if let Some(action) = req.action {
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
