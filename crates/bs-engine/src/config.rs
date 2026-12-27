use std::collections::HashMap;
use std::path::PathBuf;

use bs_protocol::{
    LcdMetricKind, LcdShowItem, LCD_DEFAULT_SLOT_X, LCD_DEFAULT_SLOT_Y, LCD_SCREEN_HEIGHT,
    LCD_SCREEN_WIDTH,
};
use bs_transport::{GearPreset, TransportPreference};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::curve::FanCurve;
use crate::rules::{
    CoolingAction, MatchScope, PowerCondition, PriorityRule, ProfileAction, RuleCombineMode,
    RuleMatcher, TimeWindow,
};

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

fn default_true() -> bool {
    true
}

fn default_sensitivity() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneralSettings {
    pub language: String,
    pub theme: String,
    pub temp_unit: String,
    pub close_to_tray: bool,
    pub launch_on_startup: bool,
    #[serde(default)]
    pub launch_as_admin: bool,
    #[serde(default)]
    pub start_minimized: bool,
    #[serde(default = "default_true")]
    pub sleep_fan_off: bool,
    #[serde(default = "default_true")]
    pub global_hotkeys_enabled: bool,
    #[serde(default = "default_true")]
    pub notify_on_rule_switch: bool,
    #[serde(default)]
    pub notify_sound_enabled: bool,
    #[serde(default)]
    pub show_mini_widget_on_startup: bool,
    pub lcd_push_enabled: bool,
    pub lcd_push_interval_ms: u64,
    pub lhm_url: Option<String>,
    pub api_port: u16,
    pub smart_start_stop: bool,
    #[serde(default)]
    pub transport_preference: TransportPreference,
    #[serde(default)]
    pub preferred_device_id: Option<String>,
    #[serde(default)]
    pub last_gear_profile_key: Option<String>,
    #[serde(default = "default_true")]
    pub audio_sync_enabled: bool,
    #[serde(default = "default_sensitivity")]
    pub audio_sync_sensitivity: f32,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            language: "zh-CN".into(),
            theme: "dark".into(),
            temp_unit: "C".into(),
            close_to_tray: true,
            launch_on_startup: false,
            launch_as_admin: false,
            start_minimized: false,
            sleep_fan_off: true,
            global_hotkeys_enabled: true,
            notify_on_rule_switch: true,
            notify_sound_enabled: false,
            show_mini_widget_on_startup: false,
            lcd_push_enabled: true,
            lcd_push_interval_ms: 2000,
            lhm_url: None,
            api_port: 28920,
            smart_start_stop: true,
            transport_preference: TransportPreference::Auto,
            preferred_device_id: None,
            last_gear_profile_key: None,
            audio_sync_enabled: true,
            audio_sync_sensitivity: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LcdSlotConfig {
    pub metric: LcdMetricKind,
    pub x: u16,
    pub y: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LcdLayoutTemplate {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub flag: u8,
    pub slots: Vec<LcdSlotConfig>,
}

impl LcdLayoutTemplate {
    pub fn from_metrics(id: &str, name: &str, flag: u8, metrics: &[LcdMetricKind]) -> Self {
        let slots = metrics
            .iter()
            .enumerate()
            .map(|(i, &metric)| LcdSlotConfig {
                metric,
                x: LCD_DEFAULT_SLOT_X
                    .get(i)
                    .copied()
                    .unwrap_or(LCD_DEFAULT_SLOT_X[LCD_DEFAULT_SLOT_X.len() - 1]),
                y: LCD_DEFAULT_SLOT_Y,
            })
            .collect();
        Self {
            id: id.into(),
            name: name.into(),
            flag,
            slots,
        }
    }

    pub fn builtin_presets() -> Vec<Self> {
        vec![
            Self::from_metrics(
                "gaming",
                "游戏监控",
                0,
                &[
                    LcdMetricKind::GpuTemp,
                    LcdMetricKind::FanRpm,
                    LcdMetricKind::CpuTemp,
                ],
            ),
            Self::from_metrics(
                "default",
                "默认布局",
                0,
                &[
                    LcdMetricKind::CpuTemp,
                    LcdMetricKind::CpuLoad,
                    LcdMetricKind::TimeMinutes,
                ],
            ),
            Self::from_metrics(
                "system",
                "系统负载",
                0,
                &[
                    LcdMetricKind::CpuLoad,
                    LcdMetricKind::GpuLoad,
                    LcdMetricKind::MemoryUsage,
                ],
            ),
            Self::from_metrics(
                "minimal",
                "简洁时钟",
                0,
                &[
                    LcdMetricKind::FanRpm,
                    LcdMetricKind::GpuTemp,
                    LcdMetricKind::TimeMinutes,
                ],
            ),
        ]
    }

    pub fn to_lcd_show_items(&self) -> Vec<LcdShowItem> {
        self.slots
            .iter()
            .map(|s| LcdShowItem {
                pos: s.metric as u8,
                value: s.x.min(LCD_SCREEN_WIDTH),
                extra: s.y.min(LCD_SCREEN_HEIGHT),
            })
            .collect()
    }
}

fn default_active_lcd_template_id() -> String {
    "gaming".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    pub version: u32,
    pub general: GeneralSettings,
    pub ac_default: ProfileAction,
    pub battery_default: ProfileAction,
    pub curves: Vec<FanCurve>,
    pub rules: Vec<PriorityRule>,
    #[serde(default = "default_active_lcd_template_id")]
    pub active_lcd_template_id: String,
    #[serde(default = "LcdLayoutTemplate::builtin_presets")]
    pub lcd_templates: Vec<LcdLayoutTemplate>,
    #[serde(default)]
    pub gear_profiles: HashMap<String, Vec<GearPreset>>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: 1,
            general: GeneralSettings::default(),
            ac_default: ProfileAction {
                cooling: Some(CoolingAction::Curve("balanced".into())),
                max_rpm_cap: None,
                rgb_switch: None,
                rgb_effect: None,
                lcd_switch: None,
            },
            battery_default: ProfileAction {
                cooling: Some(CoolingAction::Gear(1)),
                max_rpm_cap: Some(1600),
                rgb_switch: Some(false),
                rgb_effect: None,
                lcd_switch: None,
            },
            curves: vec![
                FanCurve::quiet_preset(),
                FanCurve::balanced_preset(),
                FanCurve::turbo_preset(),
            ],
            rules: vec![
                PriorityRule {
                    id: "preset-fullscreen-game".into(),
                    name: "全屏应用自动强化散热".into(),
                    enabled: true,
                    priority: 400,
                    combine_mode: RuleCombineMode::Exclusive,
                    matchers: RuleMatcher {
                        scope: MatchScope::Fullscreen,
                        power: PowerCondition::AcOnly,
                        ..Default::default()
                    },
                    action: ProfileAction {
                        cooling: Some(CoolingAction::Gear(3)),
                        ..Default::default()
                    },
                    enter_delay_secs: 3,
                    exit_hold_secs: 20,
                },
                PriorityRule {
                    id: "preset-steam-library".into(),
                    name: "Steam 游戏库批量提速".into(),
                    enabled: false,
                    priority: 500,
                    combine_mode: RuleCombineMode::Exclusive,
                    matchers: RuleMatcher {
                        path_globs: vec![r"*\SteamLibrary\steamapps\common\**".into()],
                        scope: MatchScope::Running,
                        power: PowerCondition::AcOnly,
                        ..Default::default()
                    },
                    action: ProfileAction {
                        cooling: Some(CoolingAction::Curve("turbo".into())),
                        rgb_switch: Some(true),
                        ..Default::default()
                    },
                    enter_delay_secs: 2,
                    exit_hold_secs: 25,
                },
                PriorityRule {
                    id: "preset-night-quiet".into(),
                    name: "夜间静音上限约束".into(),
                    enabled: false,
                    priority: 900,
                    combine_mode: RuleCombineMode::OverlayConstraint,
                    matchers: RuleMatcher {
                        time_window: Some(TimeWindow {
                            start_hour: 23,
                            start_minute: 0,
                            end_hour: 7,
                            end_minute: 0,
                        }),
                        ..Default::default()
                    },
                    action: ProfileAction {
                        max_rpm_cap: Some(1600),
                        rgb_switch: Some(false),
                        ..Default::default()
                    },
                    enter_delay_secs: 0,
                    exit_hold_secs: 0,
                },
            ],
            active_lcd_template_id: default_active_lcd_template_id(),
            lcd_templates: LcdLayoutTemplate::builtin_presets(),
            gear_profiles: HashMap::new(),
        }
    }
}

impl AppConfig {
    pub fn default_path() -> PathBuf {
        let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        PathBuf::from(base).join("SharkBoxRS").join("config.json")
    }

    pub fn load_or_default(path: &PathBuf) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(cfg) => cfg,
                Err(e) => {
                    let ts = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let backup = path.with_extension(format!("json.corrupt.{ts}"));
                    let _ = std::fs::copy(path, &backup);
                    tracing::warn!(
                        err = %e,
                        backup = %backup.display(),
                        "corrupt config.json backed up; loading defaults"
                    );
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    pub fn save_atomic(&self, path: &PathBuf) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(self)?;
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_json() {
        let cfg = AppConfig::default();
        let json = serde_json::to_string_pretty(&cfg).unwrap();
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg, back);
    }

    #[test]
    fn legacy_v1_config_loads_with_defaults() {
        let legacy = r#"{
            "version": 1,
            "general": {
                "language": "zh-CN",
                "theme": "dark",
                "temp_unit": "C",
                "close_to_tray": true,
                "launch_on_startup": false,
                "lcd_push_enabled": true,
                "lcd_push_interval_ms": 2000,
                "lhm_url": null,
                "api_port": 28920,
                "smart_start_stop": true
            },
            "ac_default": {},
            "battery_default": {},
            "curves": [],
            "rules": []
        }"#;
        let parsed: AppConfig = serde_json::from_str(legacy).expect("legacy v1 JSON must load");
        assert_eq!(parsed.general.transport_preference, TransportPreference::Auto);
        assert_eq!(parsed.active_lcd_template_id, "gaming");
        assert_eq!(parsed.lcd_templates.len(), 4);
    }
}
