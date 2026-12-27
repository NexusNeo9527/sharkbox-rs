pub mod api;
pub mod config;
pub mod curve;
pub mod rules;
pub mod runtime;
pub mod thermal_history;
pub mod updater;

pub use api::{build_router, serve_local_api, serve_local_api_with_shutdown};
pub use config::{AppConfig, ConfigError, GeneralSettings, LcdLayoutTemplate, LcdSlotConfig};
pub use curve::{CurveEvaluator, FanCurve, SensorSource};
pub use rules::{
    CoolingAction, EvalContext, ManualOverride, MatchScope, OverrideMode, PowerCondition,
    PriorityRule, ProfileAction, RuleCombineMode, RuleEngine, RuleEvaluationResult, RuleMatchStatus,
    RuleMatcher, RuleTraceItem, SimulationInput, SwitchEvent, TimeWindow,
};
pub use runtime::{
    is_process_elevated, relaunch_as_admin, set_launch_on_startup, EngineHandle, EngineStatus,
    LcdLayoutRequest, LcdWallpaperRequest, OverrideRequest, WallpaperUploadState,
};
pub use thermal_history::{
    ThermalHistoryResponse, ThermalSample, ThermalSessionReport, ThermalTracker,
};
pub use updater::{check_github_latest_release, decode_base64, is_newer_version, UpdateCheckResult};
