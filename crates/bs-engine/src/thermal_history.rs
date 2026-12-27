use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const MAX_HISTORY_SAMPLES: usize = 1800; // 30 minutes at 1Hz
const MAX_COMPLETED_SESSIONS: usize = 20;
const MAX_SESSION_POINTS: usize = 90;
const MIN_AUTO_SESSION_SECS: u64 = 10;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThermalSample {
    pub timestamp_ms: i64,
    pub cpu_temp_c: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    pub rpm: Option<u16>,
    pub target_rpm: Option<u16>,
    pub active_rule: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThermalSessionReport {
    pub id: String,
    pub rule_name: String,
    pub cooling_label: String,
    pub manual: bool,
    pub started_ms: i64,
    pub ended_ms: Option<i64>,
    pub duration_secs: u64,
    pub sample_count: u32,
    pub avg_cpu_temp_c: Option<f32>,
    pub max_cpu_temp_c: Option<f32>,
    pub avg_gpu_temp_c: Option<f32>,
    pub max_gpu_temp_c: Option<f32>,
    pub avg_rpm: Option<u16>,
    pub max_rpm: Option<u16>,
    pub samples: Vec<ThermalSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThermalHistoryResponse {
    pub samples: Vec<ThermalSample>,
    pub active_session: Option<ThermalSessionReport>,
    pub sessions: Vec<ThermalSessionReport>,
}

#[derive(Debug, Clone)]
struct ActiveSessionAcc {
    id: String,
    rule_id: Option<String>,
    rule_name: String,
    cooling_label: String,
    manual: bool,
    started_ms: i64,
    sample_count: u32,
    cpu_sum: f64,
    cpu_cnt: u32,
    cpu_max: Option<f32>,
    gpu_sum: f64,
    gpu_cnt: u32,
    gpu_max: Option<f32>,
    rpm_sum: u64,
    rpm_cnt: u32,
    rpm_max: Option<u16>,
    samples: VecDeque<ThermalSample>,
}

impl ActiveSessionAcc {
    fn new(
        rule_id: Option<String>,
        rule_name: String,
        cooling_label: String,
        manual: bool,
        started_ms: i64,
    ) -> Self {
        Self {
            id: format!("sess-{started_ms}"),
            rule_id,
            rule_name,
            cooling_label,
            manual,
            started_ms,
            sample_count: 0,
            cpu_sum: 0.0,
            cpu_cnt: 0,
            cpu_max: None,
            gpu_sum: 0.0,
            gpu_cnt: 0,
            gpu_max: None,
            rpm_sum: 0,
            rpm_cnt: 0,
            rpm_max: None,
            samples: VecDeque::new(),
        }
    }

    fn push(&mut self, sample: ThermalSample, cooling_label: &str) {
        if !cooling_label.is_empty() {
            self.cooling_label = cooling_label.to_string();
        }
        self.sample_count += 1;
        if let Some(c) = sample.cpu_temp_c {
            self.cpu_sum += c as f64;
            self.cpu_cnt += 1;
            self.cpu_max = Some(self.cpu_max.map_or(c, |m| m.max(c)));
        }
        if let Some(g) = sample.gpu_temp_c {
            self.gpu_sum += g as f64;
            self.gpu_cnt += 1;
            self.gpu_max = Some(self.gpu_max.map_or(g, |m| m.max(g)));
        }
        if let Some(r) = sample.rpm {
            self.rpm_sum += r as u64;
            self.rpm_cnt += 1;
            self.rpm_max = Some(self.rpm_max.map_or(r, |m| m.max(r)));
        }
        self.samples.push_back(sample);
        if self.samples.len() > MAX_HISTORY_SAMPLES {
            self.samples.pop_front();
        }
    }

    fn to_report(&self, ended_ms: Option<i64>) -> ThermalSessionReport {
        let end_t = ended_ms.unwrap_or_else(|| {
            self.samples
                .back()
                .map(|s| s.timestamp_ms)
                .unwrap_or(self.started_ms)
        });
        let duration_secs = ((end_t - self.started_ms).max(0) / 1000) as u64;
        let round1 = |v: f64| ((v * 10.0).round() / 10.0) as f32;
        let samples = downsample_deque(&self.samples, MAX_SESSION_POINTS);

        ThermalSessionReport {
            id: self.id.clone(),
            rule_name: self.rule_name.clone(),
            cooling_label: self.cooling_label.clone(),
            manual: self.manual,
            started_ms: self.started_ms,
            ended_ms,
            duration_secs,
            sample_count: self.sample_count,
            avg_cpu_temp_c: (self.cpu_cnt > 0).then(|| round1(self.cpu_sum / self.cpu_cnt as f64)),
            max_cpu_temp_c: self.cpu_max.map(|v| round1(v as f64)),
            avg_gpu_temp_c: (self.gpu_cnt > 0).then(|| round1(self.gpu_sum / self.gpu_cnt as f64)),
            max_gpu_temp_c: self.gpu_max.map(|v| round1(v as f64)),
            avg_rpm: (self.rpm_cnt > 0).then(|| (self.rpm_sum / self.rpm_cnt as u64) as u16),
            max_rpm: self.rpm_max,
            samples,
        }
    }
}

fn downsample_deque(src: &VecDeque<ThermalSample>, max_points: usize) -> Vec<ThermalSample> {
    if src.len() <= max_points || max_points < 2 {
        return src.iter().cloned().collect();
    }
    let last_idx = src.len() - 1;
    let mut out = Vec::with_capacity(max_points);
    for i in 0..max_points {
        let idx = (i * last_idx) / (max_points - 1);
        out.push(src[idx].clone());
    }
    out
}

pub struct ThermalTracker {
    sessions_path: PathBuf,
    history: VecDeque<ThermalSample>,
    active_session: Option<ActiveSessionAcc>,
    completed_sessions: VecDeque<ThermalSessionReport>,
}

impl ThermalTracker {
    pub fn load(sessions_path: PathBuf) -> Self {
        let completed_sessions: VecDeque<ThermalSessionReport> =
            match std::fs::read_to_string(&sessions_path) {
                Ok(text) => serde_json::from_str::<Vec<ThermalSessionReport>>(&text)
                    .map(|mut v| {
                        v.truncate(MAX_COMPLETED_SESSIONS);
                        v.into_iter().collect()
                    })
                    .unwrap_or_default(),
                Err(_) => VecDeque::new(),
            };
        Self {
            sessions_path,
            history: VecDeque::with_capacity(MAX_HISTORY_SAMPLES),
            active_session: None,
            completed_sessions,
        }
    }

    fn persist(&self) {
        if let Some(parent) = self.sessions_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let list: Vec<&ThermalSessionReport> = self.completed_sessions.iter().collect();
        if let Ok(json) = serde_json::to_string(&list) {
            let tmp = self.sessions_path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &self.sessions_path);
            }
        }
    }

    fn finalize_active(&mut self, ended_ms: i64, force_keep: bool) -> Option<ThermalSessionReport> {
        let acc = self.active_session.take()?;
        // For auto sessions, cap end timestamp at the last recorded sample so sleep gaps don't inflate duration.
        let effective_end = if acc.manual {
            ended_ms
        } else {
            acc.samples
                .back()
                .map(|s| s.timestamp_ms)
                .unwrap_or(ended_ms)
        };
        let report = acc.to_report(Some(effective_end));
        let keep = if acc.manual || force_keep {
            report.sample_count > 0
        } else {
            report.duration_secs >= MIN_AUTO_SESSION_SECS && report.sample_count > 0
        };
        if keep {
            self.completed_sessions.push_front(report.clone());
            while self.completed_sessions.len() > MAX_COMPLETED_SESSIONS {
                self.completed_sessions.pop_back();
            }
            self.persist();
            Some(report)
        } else {
            None
        }
    }

    pub fn finalize_if_active(&mut self, ended_ms: i64) {
        if self.active_session.is_some() {
            self.finalize_active(ended_ms, false);
        }
    }

    pub fn record_sample(
        &mut self,
        sample: ThermalSample,
        winning_rule_id: Option<&str>,
        winning_rule_name: Option<&str>,
        cooling_label: &str,
    ) {
        let ts = sample.timestamp_ms;
        if self.history.len() >= MAX_HISTORY_SAMPLES {
            self.history.pop_front();
        }
        self.history.push_back(sample.clone());

        if let Some(ref mut acc) = self.active_session {
            if acc.manual {
                acc.push(sample, cooling_label);
                return;
            }
        }

        match winning_rule_id {
            Some(rid) => {
                let same_rule = self
                    .active_session
                    .as_ref()
                    .and_then(|a| a.rule_id.as_deref())
                    == Some(rid);
                if !same_rule {
                    self.finalize_active(ts, false);
                    let mut acc = ActiveSessionAcc::new(
                        Some(rid.to_string()),
                        winning_rule_name.unwrap_or(rid).to_string(),
                        cooling_label.to_string(),
                        false,
                        ts,
                    );
                    acc.push(sample, cooling_label);
                    self.active_session = Some(acc);
                } else if let Some(ref mut acc) = self.active_session {
                    acc.push(sample, cooling_label);
                }
            }
            None => {
                if self.active_session.is_some() {
                    self.finalize_active(ts, false);
                }
            }
        }
    }

    /// Toggles a manual benchmark session: stops & saves if running, otherwise starts a new one.
    pub fn toggle_manual_session(
        &mut self,
        label: Option<String>,
        cooling_label: String,
        ts_ms: i64,
    ) -> Option<ThermalSessionReport> {
        let is_manual = self
            .active_session
            .as_ref()
            .map(|a| a.manual)
            .unwrap_or(false);
        if is_manual {
            return self.finalize_active(ts_ms, true);
        }
        // Finalize any active auto session before starting manual benchmark recording.
        self.finalize_active(ts_ms, false);
        let name = label
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "手动压温记录".to_string());
        self.active_session = Some(ActiveSessionAcc::new(
            None,
            name,
            cooling_label,
            true,
            ts_ms,
        ));
        None
    }

    pub fn clear_sessions(&mut self) {
        self.completed_sessions.clear();
        self.persist();
    }

    pub fn snapshot(&self, minutes: u32) -> ThermalHistoryResponse {
        let win_ms = (minutes.clamp(1, 30) as i64) * 60_000;
        let cutoff = self
            .history
            .back()
            .map(|s| s.timestamp_ms - win_ms)
            .unwrap_or_else(|| now_ms() - win_ms);
        let samples: Vec<ThermalSample> = self
            .history
            .iter()
            .filter(|s| s.timestamp_ms >= cutoff)
            .cloned()
            .collect();
        let active_session = self
            .active_session
            .as_ref()
            .map(|a| a.to_report(None));
        let sessions = self.completed_sessions.iter().cloned().collect();
        ThermalHistoryResponse {
            samples,
            active_session,
            sessions,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_sample(ts_ms: i64, cpu: f32, gpu: f32, rpm: u16, rule: &str) -> ThermalSample {
        ThermalSample {
            timestamp_ms: ts_ms,
            cpu_temp_c: Some(cpu),
            gpu_temp_c: Some(gpu),
            rpm: Some(rpm),
            target_rpm: Some(rpm),
            active_rule: rule.into(),
        }
    }

    #[test]
    fn rolling_cap_and_window_slicing() {
        let path = std::env::temp_dir().join(format!("sb-th-cap-{}.json", now_ms()));
        let mut tr = ThermalTracker::load(path);
        for i in 0..1850 {
            tr.record_sample(
                mk_sample(i * 1000, 50.0, 45.0, 2200, "默认"),
                None,
                None,
                "2档",
            );
        }
        assert_eq!(tr.history.len(), MAX_HISTORY_SAMPLES);
        let snap5 = tr.snapshot(5);
        assert_eq!(snap5.samples.len(), 301); // 0..=300s inclusive
        assert!(tr.completed_sessions.is_empty());
    }

    #[test]
    fn auto_session_records_and_finalizes_stats() {
        let path = std::env::temp_dir().join(format!("sb-th-auto-{}.json", now_ms()));
        let mut tr = ThermalTracker::load(path.clone());
        for i in 0..15 {
            tr.record_sample(
                mk_sample(i * 1000, 70.0 + i as f32, 60.0 + i as f32, 2600 + i as u16 * 10, "游戏规则"),
                Some("game-rule"),
                Some("游戏库自动 3 档散热"),
                "3档 (2617 RPM)",
            );
        }
        // End auto session
        tr.record_sample(mk_sample(16_000, 55.0, 48.0, 2200, "默认"), None, None, "2档");

        let snap = tr.snapshot(5);
        assert!(snap.active_session.is_none());
        assert_eq!(snap.sessions.len(), 1);
        let s = &snap.sessions[0];
        assert_eq!(s.rule_name, "游戏库自动 3 档散热");
        assert_eq!(s.duration_secs, 14);
        assert_eq!(s.sample_count, 15);
        assert_eq!(s.avg_cpu_temp_c, Some(77.0));
        assert_eq!(s.max_cpu_temp_c, Some(84.0));
        assert_eq!(s.avg_gpu_temp_c, Some(67.0));
        assert_eq!(s.max_gpu_temp_c, Some(74.0));

        // Verify persistence round-trip
        let reloaded = ThermalTracker::load(path.clone());
        assert_eq!(reloaded.completed_sessions.len(), 1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn manual_session_toggle_overrides_auto() {
        let path = std::env::temp_dir().join(format!("sb-th-man-{}.json", now_ms()));
        let mut tr = ThermalTracker::load(path.clone());
        assert!(tr.toggle_manual_session(Some("2档对比".into()), "2档 (2200 RPM)".into(), 1000).is_none());
        tr.record_sample(mk_sample(2000, 68.0, 64.0, 2200, "默认"), None, None, "2档 (2200 RPM)");
        tr.record_sample(mk_sample(3000, 72.0, 66.0, 2200, "默认"), None, None, "2档 (2200 RPM)");
        let done = tr.toggle_manual_session(None, "2档 (2200 RPM)".into(), 4000).expect("should finish manual");
        assert!(done.manual);
        assert_eq!(done.rule_name, "2档对比");
        assert_eq!(done.avg_cpu_temp_c, Some(70.0));
        assert_eq!(done.max_gpu_temp_c, Some(66.0));
        tr.clear_sessions();
        assert!(tr.completed_sessions.is_empty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn sleep_gap_does_not_inflate_auto_session_duration() {
        let path = std::env::temp_dir().join(format!("sb-th-sleep-{}.json", now_ms()));
        let mut tr = ThermalTracker::load(path.clone());
        for i in 0..12 {
            tr.record_sample(
                mk_sample(i * 1000, 75.0, 68.0, 3000, "game"),
                Some("game"),
                Some("Game"),
                "3档",
            );
        }
        // Simulate 8-hour sleep gap before next idle sample arrives
        tr.record_sample(
            mk_sample(8 * 3600 * 1000, 42.0, 38.0, 1200, "默认"),
            None,
            None,
            "1档",
        );
        let snap = tr.snapshot(5);
        assert_eq!(snap.sessions.len(), 1);
        assert_eq!(snap.sessions[0].duration_secs, 11);
        let _ = std::fs::remove_file(path);
    }
}
