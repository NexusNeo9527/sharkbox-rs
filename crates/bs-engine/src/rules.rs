use std::collections::{HashMap, VecDeque};

use bs_protocol::RgbEffectConfig;
use bs_telemetry::{PowerStatus, RunningProcess};
use chrono::{Local, Timelike};
use globset::{GlobBuilder, GlobMatcher};
use serde::{Deserialize, Serialize};

use crate::config::AppConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleCombineMode {
    Exclusive,
    OverlayConstraint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchScope {
    Running,
    Foreground,
    Fullscreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerCondition {
    Any,
    AcOnly,
    BatteryOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeWindow {
    /// Inclusive start hour (0..=23).
    pub start_hour: u8,
    /// Inclusive start minute (0..=59).
    pub start_minute: u8,
    /// Exclusive end hour (0..=23).
    pub end_hour: u8,
    /// Exclusive end minute (0..=59).
    pub end_minute: u8,
}

impl TimeWindow {
    pub fn contains(&self, hour: u8, minute: u8) -> bool {
        let cur = (hour as u16) * 60 + (minute as u16);
        let start = (self.start_hour as u16) * 60 + (self.start_minute as u16);
        let end = (self.end_hour as u16) * 60 + (self.end_minute as u16);
        if start <= end {
            cur >= start && cur < end
        } else {
            // Wraps past midnight (e.g. 23:00 -> 07:00)
            cur >= start || cur < end
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RuleMatcher {
    #[serde(default)]
    pub process_names: Vec<String>,
    #[serde(default)]
    pub exclude_process_names: Vec<String>,
    #[serde(default)]
    pub path_globs: Vec<String>,
    #[serde(default)]
    pub window_title_contains: Vec<String>,
    pub scope: MatchScope,
    pub power: PowerCondition,
    #[serde(default)]
    pub time_window: Option<TimeWindow>,
    #[serde(default)]
    pub min_temp_c: Option<f32>,
}

impl Default for MatchScope {
    fn default() -> Self {
        Self::Running
    }
}

impl Default for PowerCondition {
    fn default() -> Self {
        Self::Any
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum CoolingAction {
    /// Gear 1..=4 (mapped to 1200 / 1600 / 2200 / 2800 RPM defaults).
    Gear(u8),
    FixedRpm(u16),
    Curve(String),
    FanOff,
}

impl CoolingAction {
    /// Default BRB02 factory fixed-gear RPMs (verified live via `0x26`).
    pub fn gear_to_rpm(gear: u8) -> u16 {
        match gear {
            1 => 1200,
            2 => 2134,
            3 => 3067,
            4 => 3534,
            _ => 2134,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProfileAction {
    #[serde(default)]
    pub cooling: Option<CoolingAction>,
    #[serde(default)]
    pub max_rpm_cap: Option<u16>,
    #[serde(default)]
    pub rgb_switch: Option<bool>,
    #[serde(default)]
    pub rgb_effect: Option<RgbEffectConfig>,
    #[serde(default)]
    pub lcd_switch: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriorityRule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub priority: i32,
    pub combine_mode: RuleCombineMode,
    pub matchers: RuleMatcher,
    pub action: ProfileAction,
    #[serde(default)]
    pub enter_delay_secs: u32,
    #[serde(default)]
    pub exit_hold_secs: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode")]
pub enum OverrideMode {
    Permanent,
    UntilTimestamp { expires_ms: i64 },
    UntilRuleChange,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualOverride {
    pub action: ProfileAction,
    pub mode: OverrideMode,
    pub set_at_ms: i64,
    #[serde(default)]
    pub baseline_rule_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct EvalContext {
    pub processes: Vec<RunningProcess>,
    pub power: PowerStatus,
    pub cpu_temp_c: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    pub hour: u8,
    pub minute: u8,
}

impl EvalContext {
    pub fn now_with(
        processes: Vec<RunningProcess>,
        power: PowerStatus,
        cpu_temp_c: Option<f32>,
        gpu_temp_c: Option<f32>,
    ) -> Self {
        let local = Local::now();
        Self {
            processes,
            power,
            cpu_temp_c,
            gpu_temp_c,
            hour: local.hour() as u8,
            minute: local.minute() as u8,
        }
    }

    pub fn max_temp_c(&self) -> Option<f32> {
        match (self.cpu_temp_c, self.gpu_temp_c) {
            (Some(c), Some(g)) => Some(c.max(g)),
            (Some(c), None) => Some(c),
            (None, Some(g)) => Some(g),
            (None, None) => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulationInput {
    #[serde(default)]
    pub process_names: Vec<String>,
    #[serde(default)]
    pub exe_paths: Vec<String>,
    #[serde(default)]
    pub window_title: String,
    #[serde(default)]
    pub is_fullscreen: bool,
    #[serde(default = "default_true")]
    pub on_ac: bool,
    #[serde(default)]
    pub cpu_temp_c: Option<f32>,
    #[serde(default)]
    pub gpu_temp_c: Option<f32>,
    #[serde(default = "default_hour")]
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
}

fn default_true() -> bool {
    true
}
fn default_hour() -> u8 {
    14
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleMatchStatus {
    Disabled,
    NotMatched,
    PendingEnter,
    Active,
    CoolingDown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleTraceItem {
    pub rule_id: String,
    pub rule_name: String,
    pub priority: i32,
    pub combine_mode: RuleCombineMode,
    pub status: RuleMatchStatus,
    pub raw_matched: bool,
    pub matched_by: Option<String>,
    pub detail: String,
    pub remaining_timer_secs: Option<u32>,
    pub selected_as_winner: bool,
    pub applied_as_overlay: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleEvaluationResult {
    pub manual_override_active: bool,
    pub winning_rule_id: Option<String>,
    pub winning_rule_name: Option<String>,
    pub winning_priority: Option<i32>,
    pub applied_overlay_names: Vec<String>,
    pub fallback_label: String,
    pub resolved_action: ProfileAction,
    pub summary: String,
    pub traces: Vec<RuleTraceItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchEvent {
    pub timestamp_ms: i64,
    pub source: String,
    pub rule_id: Option<String>,
    pub reason: String,
    pub resolved_action: ProfileAction,
}

#[derive(Debug, Default)]
struct RuleTimerState {
    first_matched_ms: Option<i64>,
    last_matched_ms: Option<i64>,
    active: bool,
}

fn compile_glob(pattern: &str) -> Option<GlobMatcher> {
    let normalized = pattern.replace('/', "\\");
    GlobBuilder::new(&normalized)
        .case_insensitive(true)
        .build()
        .ok()
        .map(|g| g.compile_matcher())
}

/// Background utilities and launchers that frequently reside inside Steam/WeGame/game
/// library folders but should never trigger game-library `path_globs` rules.
fn is_builtin_non_game_utility(name_low: &str) -> bool {
    matches!(
        name_low,
        "wallpaper32.exe"
            | "wallpaper64.exe"
            | "webwallpaper32.exe"
            | "ui32.exe"
            | "applicationwallpaperinject32.exe"
            | "applicationwallpaperinject64.exe"
            | "losslessscaling.exe"
            | "translucenttb.exe"
            | "soundpad.exe"
            | "crosshairx.exe"
            | "steamwebhelper.exe"
            | "steam.exe"
            | "crashpad_handler.exe"
            | "crashreporter.exe"
            | "unitycrashhandler64.exe"
            | "unitycrashhandler32.exe"
            | "unrealcefsubprocess.exe"
            | "wegame.exe"
            | "tgp_daemon.exe"
            | "rail.exe"
            | "crossproxy.exe"
            | "eadesktop.exe"
            | "epicgameslauncher.exe"
            | "upc.exe"
            | "battle.net.exe"
    )
}

fn check_rule_raw_match(rule: &PriorityRule, ctx: &EvalContext) -> (bool, Option<String>) {
    let m = &rule.matchers;

    // 1. Power condition
    match m.power {
        PowerCondition::AcOnly if !ctx.power.on_ac => {
            return (false, Some("当前使用电池（规则仅限插电）".into()));
        }
        PowerCondition::BatteryOnly if ctx.power.on_ac => {
            return (false, Some("当前已插电（规则仅限电池）".into()));
        }
        _ => {}
    }

    // 2. Time window
    if let Some(tw) = &m.time_window {
        if !tw.contains(ctx.hour, ctx.minute) {
            return (
                false,
                Some(format!(
                    "不在时间段 {:02}:{:02}-{:02}:{:02}",
                    tw.start_hour, tw.start_minute, tw.end_hour, tw.end_minute
                )),
            );
        }
    }

    // 3. Temperature threshold
    if let Some(min_t) = m.min_temp_c {
        match ctx.max_temp_c() {
            Some(t) if t >= min_t => {}
            Some(t) => {
                return (
                    false,
                    Some(format!("当前最高温 {t:.1}℃ < 阈值 {min_t:.1}℃")),
                );
            }
            None => return (false, Some("暂无温度传感器读数".into())),
        }
    }

    let has_proc_filter = !m.process_names.is_empty()
        || !m.path_globs.is_empty()
        || !m.window_title_contains.is_empty()
        || m.scope == MatchScope::Fullscreen;

    if !has_proc_filter {
        // Pure environment rule (e.g. Night Quiet cap or Battery Silent rule)
        return (true, Some("环境条件命中".into()));
    }

    let globs: Vec<(String, GlobMatcher)> = m
        .path_globs
        .iter()
        .filter_map(|p| compile_glob(p).map(|g| (p.clone(), g)))
        .collect();

    for proc_ in &ctx.processes {
        match m.scope {
            MatchScope::Running => {}
            MatchScope::Foreground if !proc_.is_foreground => continue,
            MatchScope::Fullscreen if !(proc_.is_foreground && proc_.is_fullscreen) => continue,
            _ => {}
        }

        let name_low = proc_.name.to_ascii_lowercase();
        if m.exclude_process_names
            .iter()
            .any(|ex| ex.trim().eq_ignore_ascii_case(&name_low))
        {
            continue;
        }

        // If the rule ONLY specifies scope=Fullscreen without name/path/title filters:
        if m.process_names.is_empty()
            && m.path_globs.is_empty()
            && m.window_title_contains.is_empty()
            && m.scope == MatchScope::Fullscreen
        {
            return (
                true,
                Some(format!("全屏应用: {}", proc_.name)),
            );
        }
        for target in &m.process_names {
            let t_low = target.trim().to_ascii_lowercase();
            if !t_low.is_empty() && name_low == t_low {
                return (true, Some(format!("进程命中: {}", proc_.name)));
            }
        }

        if !proc_.exe_path.is_empty() && !is_builtin_non_game_utility(&name_low) {
            let path_norm = proc_.exe_path.replace('/', "\\");
            for (pat, matcher) in &globs {
                if matcher.is_match(&path_norm) {
                    return (true, Some(format!("目录命中: {} ({pat})", proc_.name)));
                }
            }
        }

        if !proc_.window_title.is_empty() {
            let title_low = proc_.window_title.to_ascii_lowercase();
            for kw in &m.window_title_contains {
                let kw_low = kw.trim().to_ascii_lowercase();
                if !kw_low.is_empty() && title_low.contains(&kw_low) {
                    return (true, Some(format!("窗口标题命中: {}", kw)));
                }
            }
        }
    }

    (false, Some("未检测到匹配进程或窗口".into()))
}

fn merge_action(base: &mut ProfileAction, overlay: &ProfileAction) {
    if overlay.cooling.is_some() {
        base.cooling = overlay.cooling.clone();
    }
    if let Some(cap) = overlay.max_rpm_cap {
        base.max_rpm_cap = Some(base.max_rpm_cap.map_or(cap, |prev| prev.min(cap)));
    }
    if overlay.rgb_switch.is_some() {
        base.rgb_switch = overlay.rgb_switch;
    }
    if overlay.rgb_effect.is_some() {
        base.rgb_effect = overlay.rgb_effect.clone();
    }
    if overlay.lcd_switch.is_some() {
        base.lcd_switch = overlay.lcd_switch;
    }
}

pub struct RuleEngine {
    timers: HashMap<String, RuleTimerState>,
    manual_override: Option<ManualOverride>,
    current_winning_rule_id: Option<String>,
    last_winning_rule_id: Option<String>,
    last_resolved_action: Option<ProfileAction>,
    history: VecDeque<SwitchEvent>,
}

impl Default for RuleEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl RuleEngine {
    pub fn new() -> Self {
        Self {
            timers: HashMap::new(),
            manual_override: None,
            current_winning_rule_id: None,
            last_winning_rule_id: None,
            last_resolved_action: None,
            history: VecDeque::with_capacity(120),
        }
    }

    pub fn set_manual_override(
        &mut self,
        action: ProfileAction,
        mode: OverrideMode,
        now_ms: i64,
    ) {
        self.manual_override = Some(ManualOverride {
            action: action.clone(),
            mode,
            set_at_ms: now_ms,
            baseline_rule_id: self.current_winning_rule_id.clone(),
        });
        self.push_history(SwitchEvent {
            timestamp_ms: now_ms,
            source: "manual".into(),
            rule_id: None,
            reason: "手动接管控制权".into(),
            resolved_action: action,
        });
    }

    pub fn clear_manual_override(&mut self, now_ms: i64) {
        if self.manual_override.take().is_some() {
            self.last_resolved_action = None;
            self.push_history(SwitchEvent {
                timestamp_ms: now_ms,
                source: "auto".into(),
                rule_id: None,
                reason: "退出手动接管，恢复自动规则调度".into(),
                resolved_action: ProfileAction::default(),
            });
        }
    }

    pub fn manual_override(&self) -> Option<&ManualOverride> {
        self.manual_override.as_ref()
    }

    pub fn history(&self) -> Vec<SwitchEvent> {
        self.history.iter().cloned().collect()
    }

    fn push_history(&mut self, ev: SwitchEvent) {
        if self.history.len() >= 100 {
            self.history.pop_back();
        }
        self.history.push_front(ev);
    }

    /// Evaluates all rules with enter-delay / exit-hold debouncing and returns
    /// both the effective action and the full Rule Debugger trace.
    pub fn evaluate(
        &mut self,
        ctx: &EvalContext,
        config: &AppConfig,
        now_ms: i64,
    ) -> RuleEvaluationResult {
        // Sort a view by priority DESC
        let mut sorted: Vec<&PriorityRule> = config.rules.iter().collect();
        sorted.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.name.cmp(&b.name)));

        let mut traces = Vec::with_capacity(sorted.len());
        let mut active_indices: Vec<usize> = Vec::new();

        for (idx, rule) in sorted.iter().enumerate() {
            if !rule.enabled {
                traces.push(RuleTraceItem {
                    rule_id: rule.id.clone(),
                    rule_name: rule.name.clone(),
                    priority: rule.priority,
                    combine_mode: rule.combine_mode,
                    status: RuleMatchStatus::Disabled,
                    raw_matched: false,
                    matched_by: None,
                    detail: "已禁用".into(),
                    remaining_timer_secs: None,
                    selected_as_winner: false,
                    applied_as_overlay: false,
                });
                self.timers.remove(&rule.id);
                continue;
            }

            let (raw_matched, reason) = check_rule_raw_match(rule, ctx);
            let timer = self.timers.entry(rule.id.clone()).or_default();

            let (status, remaining_secs) = if raw_matched {
                timer.last_matched_ms = Some(now_ms);
                if timer.active {
                    (RuleMatchStatus::Active, None)
                } else {
                    let first = *timer.first_matched_ms.get_or_insert(now_ms);
                    let elapsed_ms = (now_ms - first).max(0);
                    let required_ms = (rule.enter_delay_secs as i64) * 1000;
                    if elapsed_ms >= required_ms {
                        timer.active = true;
                        (RuleMatchStatus::Active, None)
                    } else {
                        let rem = ((required_ms - elapsed_ms) as f32 / 1000.0).ceil() as u32;
                        (RuleMatchStatus::PendingEnter, Some(rem))
                    }
                }
            } else {
                timer.first_matched_ms = None;
                if timer.active {
                    let last = timer.last_matched_ms.unwrap_or(now_ms);
                    let elapsed_ms = (now_ms - last).max(0);
                    let hold_ms = (rule.exit_hold_secs as i64) * 1000;
                    if elapsed_ms < hold_ms {
                        let rem = ((hold_ms - elapsed_ms) as f32 / 1000.0).ceil() as u32;
                        (RuleMatchStatus::CoolingDown, Some(rem))
                    } else {
                        timer.active = false;
                        (RuleMatchStatus::NotMatched, None)
                    }
                } else {
                    (RuleMatchStatus::NotMatched, None)
                }
            };

            if matches!(status, RuleMatchStatus::Active | RuleMatchStatus::CoolingDown) {
                active_indices.push(idx);
            }

            let detail = match status {
                RuleMatchStatus::PendingEnter => {
                    format!("满足条件，防抖生效中（剩余 {}s）", remaining_secs.unwrap_or(0))
                }
                RuleMatchStatus::CoolingDown => {
                    format!("程序已退出，余热保持中（剩余 {}s）", remaining_secs.unwrap_or(0))
                }
                _ => reason.clone().unwrap_or_default(),
            };

            traces.push(RuleTraceItem {
                rule_id: rule.id.clone(),
                rule_name: rule.name.clone(),
                priority: rule.priority,
                combine_mode: rule.combine_mode,
                status,
                raw_matched,
                matched_by: if raw_matched { reason } else { None },
                detail,
                remaining_timer_secs: remaining_secs,
                selected_as_winner: false,
                applied_as_overlay: false,
            });
        }

        // Arbitrate base action from fallback
        let (mut resolved, fallback_label) = if ctx.power.on_ac {
            (config.ac_default.clone(), "全局插电默认策略".to_string())
        } else {
            (config.battery_default.clone(), "全局电池默认策略".to_string())
        };

        // Pick highest-priority Exclusive rule as base winner
        let mut winning_rule_id: Option<String> = None;
        let mut winning_rule_name: Option<String> = None;
        let mut winning_priority: Option<i32> = None;

        for &idx in &active_indices {
            if sorted[idx].combine_mode == RuleCombineMode::Exclusive {
                winning_rule_id = Some(sorted[idx].id.clone());
                winning_rule_name = Some(sorted[idx].name.clone());
                winning_priority = Some(sorted[idx].priority);
                traces[idx].selected_as_winner = true;
                merge_action(&mut resolved, &sorted[idx].action);
                break;
            }
        }

        // Apply OverlayConstraint rules in ascending priority order (so higher priority overlay wins ties,
        // and max_rpm_cap always takes the stricter minimum cap!).
        let mut applied_overlay_names = Vec::new();
        for &idx in active_indices.iter().rev() {
            if sorted[idx].combine_mode == RuleCombineMode::OverlayConstraint {
                traces[idx].applied_as_overlay = true;
                applied_overlay_names.push(sorted[idx].name.clone());
                merge_action(&mut resolved, &sorted[idx].action);
            }
        }

        // Always track the live winning rule so consecutive manual overrides capture the real baseline.
        self.current_winning_rule_id = winning_rule_id.clone();

        // Check manual override expiry / auto-release
        let mut manual_active = false;
        if let Some(ov) = self.manual_override.clone() {
            let expired = match ov.mode {
                OverrideMode::Permanent => false,
                OverrideMode::UntilTimestamp { expires_ms } => now_ms >= expires_ms,
                OverrideMode::UntilRuleChange => ov.baseline_rule_id != winning_rule_id,
            };
            if expired {
                self.manual_override = None;
                self.push_history(SwitchEvent {
                    timestamp_ms: now_ms,
                    source: "auto".into(),
                    rule_id: winning_rule_id.clone(),
                    reason: "手动接管到期/规则变化，已自动交还规则引擎".into(),
                    resolved_action: resolved.clone(),
                });
            } else {
                manual_active = true;
                if ov.action.cooling.is_some() {
                    resolved.cooling = ov.action.cooling.clone();
                    if ov.action.max_rpm_cap.is_none() {
                        resolved.max_rpm_cap = None;
                    }
                }
                if ov.action.max_rpm_cap.is_some() {
                    resolved.max_rpm_cap = ov.action.max_rpm_cap;
                }
                if ov.action.rgb_switch.is_some() {
                    resolved.rgb_switch = ov.action.rgb_switch;
                }
                if ov.action.rgb_effect.is_some() {
                    resolved.rgb_effect = ov.action.rgb_effect.clone();
                }
                if ov.action.lcd_switch.is_some() {
                    resolved.lcd_switch = ov.action.lcd_switch;
                }
            }
        }

        let summary = if manual_active {
            "手动接管中（覆盖自动规则）".into()
        } else if let Some(ref wname) = winning_rule_name {
            let p = winning_priority.unwrap_or(0);
            if applied_overlay_names.is_empty() {
                format!("[P{p}] {wname}")
            } else {
                format!("[P{p}] {wname} + 叠加: {}", applied_overlay_names.join(", "))
            }
        } else if !applied_overlay_names.is_empty() {
            format!("{fallback_label} + 叠加: {}", applied_overlay_names.join(", "))
        } else {
            fallback_label.clone()
        };

        // Record switch history on transitions
        if !manual_active
            && (self.last_winning_rule_id != winning_rule_id
                || self.last_resolved_action.as_ref() != Some(&resolved))
        {
            self.push_history(SwitchEvent {
                timestamp_ms: now_ms,
                source: "auto".into(),
                rule_id: winning_rule_id.clone(),
                reason: summary.clone(),
                resolved_action: resolved.clone(),
            });
            self.last_winning_rule_id = winning_rule_id.clone();
            self.last_resolved_action = Some(resolved.clone());
        }

        RuleEvaluationResult {
            manual_override_active: manual_active,
            winning_rule_id,
            winning_rule_name,
            winning_priority,
            applied_overlay_names,
            fallback_label,
            resolved_action: resolved,
            summary,
            traces,
        }
    }

    /// Stateless dry-run simulation for the Rule Debugger UI (ignores enter/exit delays).
    pub fn simulate(sim: &SimulationInput, config: &AppConfig) -> RuleEvaluationResult {
        let mut processes = Vec::new();
        let count = sim.process_names.len().max(sim.exe_paths.len());
        for i in 0..count {
            let name = sim
                .process_names
                .get(i)
                .cloned()
                .or_else(|| {
                    sim.exe_paths
                        .get(i)
                        .and_then(|p| std::path::Path::new(p).file_name())
                        .map(|n| n.to_string_lossy().to_string())
                })
                .unwrap_or_default();
            let exe_path = sim.exe_paths.get(i).cloned().unwrap_or_default();
            processes.push(RunningProcess {
                pid: 1000 + i as u32,
                name,
                exe_path,
                is_foreground: i == 0,
                is_fullscreen: i == 0 && sim.is_fullscreen,
                window_title: if i == 0 {
                    sim.window_title.clone()
                } else {
                    String::new()
                },
            });
        }
        if processes.is_empty() && (sim.is_fullscreen || !sim.window_title.is_empty()) {
            processes.push(RunningProcess {
                pid: 999,
                name: "SimApp.exe".into(),
                exe_path: String::new(),
                is_foreground: true,
                is_fullscreen: sim.is_fullscreen,
                window_title: sim.window_title.clone(),
            });
        }

        let ctx = EvalContext {
            processes,
            power: PowerStatus {
                on_ac: sim.on_ac,
                battery_pct: if sim.on_ac { Some(100) } else { Some(60) },
            },
            cpu_temp_c: sim.cpu_temp_c,
            gpu_temp_c: sim.gpu_temp_c,
            hour: sim.hour,
            minute: sim.minute,
        };

        // Clone config with zero delays so simulation shows instant match outcome
        let mut sim_cfg = config.clone();
        for r in &mut sim_cfg.rules {
            r.enter_delay_secs = 0;
            r.exit_hold_secs = 0;
        }
        let mut temp_engine = RuleEngine::new();
        temp_engine.evaluate(&ctx, &sim_cfg, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_proc(name: &str, exe_path: &str, fg: bool, fs: bool) -> RunningProcess {
        RunningProcess {
            pid: 1,
            name: name.into(),
            exe_path: exe_path.into(),
            is_foreground: fg,
            is_fullscreen: fs,
            window_title: String::new(),
        }
    }

    #[test]
    fn priority_and_overlay_cap_arbitration() {
        let mut cfg = AppConfig::default();
        cfg.rules = vec![
            PriorityRule {
                id: "steam".into(),
                name: "Steam Games".into(),
                enabled: true,
                priority: 500,
                combine_mode: RuleCombineMode::Exclusive,
                matchers: RuleMatcher {
                    path_globs: vec![r"D:\SteamLibrary\steamapps\common\**".into()],
                    scope: MatchScope::Running,
                    power: PowerCondition::Any,
                    ..Default::default()
                },
                action: ProfileAction {
                    cooling: Some(CoolingAction::Gear(3)),
                    ..Default::default()
                },
                enter_delay_secs: 0,
                exit_hold_secs: 0,
            },
            PriorityRule {
                id: "cp2077".into(),
                name: "Cyberpunk 2077".into(),
                enabled: true,
                priority: 650,
                combine_mode: RuleCombineMode::Exclusive,
                matchers: RuleMatcher {
                    process_names: vec!["Cyberpunk2077.exe".into()],
                    scope: MatchScope::Running,
                    power: PowerCondition::Any,
                    ..Default::default()
                },
                action: ProfileAction {
                    cooling: Some(CoolingAction::Gear(4)),
                    rgb_switch: Some(true),
                    ..Default::default()
                },
                enter_delay_secs: 0,
                exit_hold_secs: 0,
            },
            PriorityRule {
                id: "night".into(),
                name: "Night Quiet Cap".into(),
                enabled: true,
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
        ];

        let mut engine = RuleEngine::new();
        let ctx_day = EvalContext {
            processes: vec![mk_proc(
                "Cyberpunk2077.exe",
                r"D:\SteamLibrary\steamapps\common\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe",
                true,
                true,
            )],
            power: PowerStatus {
                on_ac: true,
                battery_pct: Some(100),
            },
            cpu_temp_c: Some(72.0),
            gpu_temp_c: Some(76.0),
            hour: 15,
            minute: 0,
        };
        let res_day = engine.evaluate(&ctx_day, &cfg, 1000);
        assert_eq!(res_day.winning_rule_id.as_deref(), Some("cp2077"));
        assert_eq!(res_day.resolved_action.cooling, Some(CoolingAction::Gear(4)));
        assert_eq!(res_day.resolved_action.rgb_switch, Some(true));
        assert_eq!(res_day.resolved_action.max_rpm_cap, None);

        // Midnight: P650 Cyberpunk still wins base cooling, but P900 Night Overlay caps RPM at 1600 and turns RGB off!
        let mut ctx_night = ctx_day.clone();
        ctx_night.hour = 1;
        let res_night = engine.evaluate(&ctx_night, &cfg, 2000);
        assert_eq!(res_night.winning_rule_id.as_deref(), Some("cp2077"));
        assert_eq!(res_night.resolved_action.max_rpm_cap, Some(1600));
        assert_eq!(res_night.resolved_action.rgb_switch, Some(false));
        assert_eq!(res_night.applied_overlay_names, vec!["Night Quiet Cap"]);
    }

    #[test]
    fn enter_delay_and_exit_cooldown_timers() {
        let mut cfg = AppConfig::default();
        cfg.rules = vec![PriorityRule {
            id: "game".into(),
            name: "Test Game".into(),
            enabled: true,
            priority: 600,
            combine_mode: RuleCombineMode::Exclusive,
            matchers: RuleMatcher {
                process_names: vec!["game.exe".into()],
                ..Default::default()
            },
            action: ProfileAction {
                cooling: Some(CoolingAction::Gear(4)),
                ..Default::default()
            },
            enter_delay_secs: 3,
            exit_hold_secs: 20,
        }];
        let mut engine = RuleEngine::new();
        let active_ctx = EvalContext {
            processes: vec![mk_proc("game.exe", "", true, false)],
            power: PowerStatus { on_ac: true, battery_pct: None },
            cpu_temp_c: None,
            gpu_temp_c: None,
            hour: 12,
            minute: 0,
        };
        let idle_ctx = EvalContext {
            processes: vec![],
            power: PowerStatus { on_ac: true, battery_pct: None },
            cpu_temp_c: None,
            gpu_temp_c: None,
            hour: 12,
            minute: 0,
        };

        // t=0s: starts PendingEnter
        let r0 = engine.evaluate(&active_ctx, &cfg, 0);
        assert_eq!(r0.winning_rule_id, None);
        assert_eq!(r0.traces[0].status, RuleMatchStatus::PendingEnter);

        // t=4s: becomes Active
        let r1 = engine.evaluate(&active_ctx, &cfg, 4000);
        assert_eq!(r1.winning_rule_id.as_deref(), Some("game"));
        assert_eq!(r1.traces[0].status, RuleMatchStatus::Active);

        // t=10s: process exited, stays Active via CoolingDown (20s hold)
        let r2 = engine.evaluate(&idle_ctx, &cfg, 10_000);
        assert_eq!(r2.winning_rule_id.as_deref(), Some("game"));
        assert_eq!(r2.traces[0].status, RuleMatchStatus::CoolingDown);

        // t=26s: 22s after last match (t=4s) -> released back to default
        let r3 = engine.evaluate(&idle_ctx, &cfg, 26_000);
        assert_eq!(r3.winning_rule_id, None);
        assert_eq!(r3.traces[0].status, RuleMatchStatus::NotMatched);
    }

    #[test]
    fn manual_override_until_rule_change() {
        let mut cfg = AppConfig::default();
        cfg.rules = vec![PriorityRule {
            id: "g".into(),
            name: "Game".into(),
            enabled: true,
            priority: 600,
            combine_mode: RuleCombineMode::Exclusive,
            matchers: RuleMatcher {
                process_names: vec!["eldenring.exe".into()],
                ..Default::default()
            },
            action: ProfileAction {
                cooling: Some(CoolingAction::Gear(4)),
                ..Default::default()
            },
            enter_delay_secs: 0,
            exit_hold_secs: 0,
        }];
        let mut engine = RuleEngine::new();
        let idle = EvalContext {
            processes: vec![],
            power: PowerStatus { on_ac: true, battery_pct: None },
            cpu_temp_c: None,
            gpu_temp_c: None,
            hour: 12,
            minute: 0,
        };
        engine.evaluate(&idle, &cfg, 0);
        engine.set_manual_override(
            ProfileAction {
                cooling: Some(CoolingAction::FixedRpm(2400)),
                ..Default::default()
            },
            OverrideMode::UntilRuleChange,
            1000,
        );
        let r_ov = engine.evaluate(&idle, &cfg, 2000);
        assert!(r_ov.manual_override_active);
        assert_eq!(r_ov.resolved_action.cooling, Some(CoolingAction::FixedRpm(2400)));

        // Starting game changes baseline rule -> automatically releases manual override
        let game = EvalContext {
            processes: vec![mk_proc("EldenRing.exe", "", true, true)],
            ..idle
        };
        let r_rel = engine.evaluate(&game, &cfg, 3000);
        assert!(!r_rel.manual_override_active);
        assert_eq!(r_rel.winning_rule_id.as_deref(), Some("g"));
    }

    #[test]
    fn simulation_is_stateless_and_midnight_window_wraps() {
        let tw = TimeWindow {
            start_hour: 23,
            start_minute: 0,
            end_hour: 7,
            end_minute: 30,
        };
        assert!(tw.contains(23, 15));
        assert!(tw.contains(0, 0));
        assert!(tw.contains(7, 29));
        assert!(!tw.contains(7, 30));
        assert!(!tw.contains(14, 0));

        let cfg = AppConfig::default();
        let sim = SimulationInput {
            process_names: vec![],
            exe_paths: vec![],
            window_title: String::new(),
            is_fullscreen: false,
            on_ac: false,
            cpu_temp_c: Some(50.0),
            gpu_temp_c: Some(50.0),
            hour: 14,
            minute: 0,
        };
        let out = RuleEngine::simulate(&sim, &cfg);
        assert_eq!(out.fallback_label, "全局电池默认策略");
    }

    #[test]
    fn rgb_effect_rule_and_night_overlay_arbitration() {
        let game_eff = RgbEffectConfig {
            mode: 2,
            sub_mode: 1,
            param: 2750,
            brightness: 90,
            speed: 35,
            r: 0xE5,
            g: 0x48,
            b: 0x4D,
        };
        let mut cfg = AppConfig::default();
        cfg.rules = vec![
            PriorityRule {
                id: "game-rgb".into(),
                name: "Game RGB".into(),
                enabled: true,
                priority: 500,
                combine_mode: RuleCombineMode::Exclusive,
                matchers: RuleMatcher {
                    process_names: vec!["valorant.exe".into()],
                    ..Default::default()
                },
                action: ProfileAction {
                    cooling: Some(CoolingAction::Gear(3)),
                    rgb_switch: Some(true),
                    rgb_effect: Some(game_eff.clone()),
                    lcd_switch: Some(true),
                    ..Default::default()
                },
                enter_delay_secs: 0,
                exit_hold_secs: 0,
            },
            PriorityRule {
                id: "night-off".into(),
                name: "Night Off".into(),
                enabled: true,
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
                    rgb_switch: Some(false),
                    lcd_switch: Some(false),
                    ..Default::default()
                },
                enter_delay_secs: 0,
                exit_hold_secs: 0,
            },
        ];

        let mut engine = RuleEngine::new();
        let ctx_day = EvalContext {
            processes: vec![mk_proc("VALORANT.exe", "", true, true)],
            power: PowerStatus {
                on_ac: true,
                battery_pct: Some(100),
            },
            cpu_temp_c: Some(68.0),
            gpu_temp_c: Some(72.0),
            hour: 16,
            minute: 0,
        };
        let day = engine.evaluate(&ctx_day, &cfg, 0);
        assert_eq!(day.resolved_action.rgb_switch, Some(true));
        assert_eq!(day.resolved_action.rgb_effect, Some(game_eff.clone()));
        assert_eq!(day.resolved_action.lcd_switch, Some(true));

        let mut ctx_night = ctx_day;
        ctx_night.hour = 23;
        ctx_night.minute = 30;
        let night = engine.evaluate(&ctx_night, &cfg, 1000);
        assert_eq!(night.resolved_action.rgb_switch, Some(false));
        assert_eq!(night.resolved_action.lcd_switch, Some(false));
        assert_eq!(night.resolved_action.rgb_effect, Some(game_eff));
    }

    #[test]
    fn path_glob_skips_wallpaper_engine_and_excluded_processes() {
        let mut cfg = AppConfig::default();
        cfg.rules = vec![PriorityRule {
            id: "game-lib".into(),
            name: "Game Library".into(),
            enabled: true,
            priority: 500,
            combine_mode: RuleCombineMode::Exclusive,
            matchers: RuleMatcher {
                path_globs: vec![r"D:\Steam\steamapps\common\**".into()],
                exclude_process_names: vec!["myhelper.exe".into()],
                scope: MatchScope::Running,
                power: PowerCondition::AcOnly,
                ..Default::default()
            },
            action: ProfileAction {
                cooling: Some(CoolingAction::Gear(3)),
                ..Default::default()
            },
            enter_delay_secs: 0,
            exit_hold_secs: 0,
        }];

        let mut engine = RuleEngine::new();
        let power = PowerStatus {
            on_ac: true,
            battery_pct: Some(100),
        };

        // Wallpaper Engine inside Steam folder must NOT trigger Gear 3
        let wp_ctx = EvalContext {
            processes: vec![mk_proc(
                "wallpaper64.exe",
                r"D:\Steam\steamapps\common\wallpaper_engine\wallpaper64.exe",
                false,
                false,
            )],
            power: power.clone(),
            cpu_temp_c: Some(45.0),
            gpu_temp_c: Some(40.0),
            hour: 18,
            minute: 0,
        };
        assert_eq!(engine.evaluate(&wp_ctx, &cfg, 0).winning_rule_id, None);

        // Explicitly excluded process must NOT trigger Gear 3
        let ex_ctx = EvalContext {
            processes: vec![mk_proc(
                "MyHelper.exe",
                r"D:\Steam\steamapps\common\SomeTool\MyHelper.exe",
                false,
                false,
            )],
            power: power.clone(),
            cpu_temp_c: Some(45.0),
            gpu_temp_c: Some(40.0),
            hour: 18,
            minute: 0,
        };
        assert_eq!(engine.evaluate(&ex_ctx, &cfg, 1000).winning_rule_id, None);

        // Actual game inside Steam folder DOES trigger Gear 3
        let game_ctx = EvalContext {
            processes: vec![mk_proc(
                "Cyberpunk2077.exe",
                r"D:\Steam\steamapps\common\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe",
                false,
                false,
            )],
            power,
            cpu_temp_c: Some(72.0),
            gpu_temp_c: Some(74.0),
            hour: 18,
            minute: 0,
        };
        assert_eq!(
            engine.evaluate(&game_ctx, &cfg, 2000).winning_rule_id.as_deref(),
            Some("game-lib")
        );
    }

    #[test]
    fn fullscreen_only_rule_respects_exclude_process_names() {
        let mut cfg = AppConfig::default();
        cfg.rules = vec![PriorityRule {
            id: "fs".into(),
            name: "Fullscreen".into(),
            enabled: true,
            priority: 400,
            combine_mode: RuleCombineMode::Exclusive,
            matchers: RuleMatcher {
                scope: MatchScope::Fullscreen,
                power: PowerCondition::AcOnly,
                exclude_process_names: vec!["chrome.exe".into()],
                ..Default::default()
            },
            action: ProfileAction {
                cooling: Some(CoolingAction::Gear(3)),
                ..Default::default()
            },
            enter_delay_secs: 0,
            exit_hold_secs: 0,
        }];
        let mut engine = RuleEngine::new();
        let power = PowerStatus {
            on_ac: true,
            battery_pct: Some(100),
        };
        let chrome_fs = EvalContext {
            processes: vec![mk_proc("Chrome.exe", "", true, true)],
            power: power.clone(),
            cpu_temp_c: Some(50.0),
            gpu_temp_c: Some(45.0),
            hour: 15,
            minute: 0,
        };
        assert_eq!(engine.evaluate(&chrome_fs, &cfg, 0).winning_rule_id, None);

        let game_fs = EvalContext {
            processes: vec![mk_proc("game.exe", "", true, true)],
            power,
            cpu_temp_c: Some(70.0),
            gpu_temp_c: Some(72.0),
            hour: 15,
            minute: 0,
        };
        assert_eq!(
            engine.evaluate(&game_fs, &cfg, 1000).winning_rule_id.as_deref(),
            Some("fs")
        );
    }

    #[test]
    fn until_rule_change_over_permanent_override_captures_live_baseline() {
        let mut cfg = AppConfig::default();
        cfg.rules = vec![PriorityRule {
            id: "game".into(),
            name: "Game".into(),
            enabled: true,
            priority: 500,
            combine_mode: RuleCombineMode::Exclusive,
            matchers: RuleMatcher {
                process_names: vec!["eldenring.exe".into()],
                ..Default::default()
            },
            action: ProfileAction {
                cooling: Some(CoolingAction::Gear(4)),
                ..Default::default()
            },
            enter_delay_secs: 0,
            exit_hold_secs: 0,
        }];
        let mut engine = RuleEngine::new();
        let idle = EvalContext {
            processes: vec![],
            power: PowerStatus {
                on_ac: true,
                battery_pct: Some(100),
            },
            cpu_temp_c: Some(45.0),
            gpu_temp_c: Some(40.0),
            hour: 12,
            minute: 0,
        };
        let game = EvalContext {
            processes: vec![mk_proc("eldenring.exe", "", true, true)],
            ..idle.clone()
        };

        // 1. Evaluate idle, set permanent override
        engine.evaluate(&idle, &cfg, 0);
        engine.set_manual_override(
            ProfileAction {
                cooling: Some(CoolingAction::Gear(1)),
                ..Default::default()
            },
            OverrideMode::Permanent,
            1000,
        );

        // 2. Game starts while permanent override is active -> current_winning_rule_id updates
        let r_perm = engine.evaluate(&game, &cfg, 2000);
        assert!(r_perm.manual_override_active);
        assert_eq!(r_perm.winning_rule_id.as_deref(), Some("game"));

        // 3. Switch to UntilRuleChange -> captures "game" as baseline, must NOT self-expire
        engine.set_manual_override(
            ProfileAction {
                cooling: Some(CoolingAction::Gear(3)),
                ..Default::default()
            },
            OverrideMode::UntilRuleChange,
            3000,
        );
        let r_hold = engine.evaluate(&game, &cfg, 3100);
        assert!(r_hold.manual_override_active);
        assert_eq!(r_hold.resolved_action.cooling, Some(CoolingAction::Gear(3)));

        // 4. Game closes -> baseline changes from "game" to None -> override releases
        let r_rel = engine.evaluate(&idle, &cfg, 4000);
        assert!(!r_rel.manual_override_active);
        assert_eq!(r_rel.winning_rule_id, None);
    }

    #[test]
    fn cooling_only_override_preserves_rule_rgb_and_clears_cap() {
        let game_eff = RgbEffectConfig {
            mode: 2,
            sub_mode: 1,
            param: 2750,
            brightness: 90,
            speed: 35,
            r: 0x10,
            g: 0xD9,
            b: 0x98,
        };
        let mut cfg = AppConfig::default();
        cfg.rules = vec![
            PriorityRule {
                id: "game".into(),
                name: "Game".into(),
                enabled: true,
                priority: 500,
                combine_mode: RuleCombineMode::Exclusive,
                matchers: RuleMatcher {
                    process_names: vec!["game.exe".into()],
                    ..Default::default()
                },
                action: ProfileAction {
                    cooling: Some(CoolingAction::Gear(3)),
                    rgb_switch: Some(true),
                    rgb_effect: Some(game_eff.clone()),
                    lcd_switch: Some(true),
                    ..Default::default()
                },
                enter_delay_secs: 0,
                exit_hold_secs: 0,
            },
            PriorityRule {
                id: "cap".into(),
                name: "Cap".into(),
                enabled: true,
                priority: 900,
                combine_mode: RuleCombineMode::OverlayConstraint,
                matchers: RuleMatcher::default(),
                action: ProfileAction {
                    max_rpm_cap: Some(1600),
                    ..Default::default()
                },
                enter_delay_secs: 0,
                exit_hold_secs: 0,
            },
        ];
        let mut engine = RuleEngine::new();
        let ctx = EvalContext {
            processes: vec![mk_proc("game.exe", "", true, true)],
            power: PowerStatus {
                on_ac: true,
                battery_pct: Some(100),
            },
            cpu_temp_c: Some(70.0),
            gpu_temp_c: Some(72.0),
            hour: 23,
            minute: 30,
        };
        engine.evaluate(&ctx, &cfg, 0);
        engine.set_manual_override(
            ProfileAction {
                cooling: Some(CoolingAction::FixedRpm(3200)),
                ..Default::default()
            },
            OverrideMode::Permanent,
            1000,
        );
        let res = engine.evaluate(&ctx, &cfg, 2000);
        assert!(res.manual_override_active);
        assert_eq!(res.resolved_action.cooling, Some(CoolingAction::FixedRpm(3200)));
        assert_eq!(res.resolved_action.max_rpm_cap, None);
        assert_eq!(res.resolved_action.rgb_switch, Some(true));
        assert_eq!(res.resolved_action.rgb_effect, Some(game_eff));
        assert_eq!(res.resolved_action.lcd_switch, Some(true));
    }
}
