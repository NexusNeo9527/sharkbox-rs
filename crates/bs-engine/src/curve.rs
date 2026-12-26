use bs_protocol::CurvePoint;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SensorSource {
    Cpu,
    Gpu,
    MaxCpuGpu,
    Weighted { cpu_weight: f32, gpu_weight: f32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FanCurve {
    pub id: String,
    pub name: String,
    pub sensor_source: SensorSource,
    pub hysteresis_c: f32,
    pub ramp_up_rpm_per_sec: u16,
    pub ramp_down_rpm_per_sec: u16,
    pub points: Vec<CurvePoint>,
}

impl FanCurve {
    pub fn quiet_preset() -> Self {
        Self {
            id: "quiet".into(),
            name: "静音曲线 Quiet".into(),
            sensor_source: SensorSource::MaxCpuGpu,
            hysteresis_c: 4.0,
            ramp_up_rpm_per_sec: 200,
            ramp_down_rpm_per_sec: 120,
            points: vec![
                CurvePoint { temp_c: 35, rpm: 1200 },
                CurvePoint { temp_c: 55, rpm: 1450 },
                CurvePoint { temp_c: 70, rpm: 1850 },
                CurvePoint { temp_c: 85, rpm: 2400 },
            ],
        }
    }

    pub fn balanced_preset() -> Self {
        Self {
            id: "balanced".into(),
            name: "平衡曲线 Balanced".into(),
            sensor_source: SensorSource::MaxCpuGpu,
            hysteresis_c: 3.0,
            ramp_up_rpm_per_sec: 350,
            ramp_down_rpm_per_sec: 180,
            points: vec![
                CurvePoint { temp_c: 30, rpm: 1200 },
                CurvePoint { temp_c: 50, rpm: 1600 },
                CurvePoint { temp_c: 68, rpm: 2200 },
                CurvePoint { temp_c: 82, rpm: 2800 },
            ],
        }
    }

    pub fn turbo_preset() -> Self {
        Self {
            id: "turbo".into(),
            name: "狂暴游戏曲线 Turbo".into(),
            sensor_source: SensorSource::MaxCpuGpu,
            hysteresis_c: 2.0,
            ramp_up_rpm_per_sec: 600,
            ramp_down_rpm_per_sec: 200,
            points: vec![
                CurvePoint { temp_c: 35, rpm: 1600 },
                CurvePoint { temp_c: 55, rpm: 2200 },
                CurvePoint { temp_c: 70, rpm: 2800 },
                CurvePoint { temp_c: 80, rpm: 3200 },
            ],
        }
    }

    /// Computes effective input temperature from available CPU/GPU readings.
    pub fn pick_temp(&self, cpu_temp: Option<f32>, gpu_temp: Option<f32>) -> Option<f32> {
        match self.sensor_source {
            SensorSource::Cpu => cpu_temp.or(gpu_temp),
            SensorSource::Gpu => gpu_temp.or(cpu_temp),
            SensorSource::MaxCpuGpu => match (cpu_temp, gpu_temp) {
                (Some(c), Some(g)) => Some(c.max(g)),
                (Some(c), None) => Some(c),
                (None, Some(g)) => Some(g),
                (None, None) => None,
            },
            SensorSource::Weighted {
                cpu_weight,
                gpu_weight,
            } => match (cpu_temp, gpu_temp) {
                (Some(c), Some(g)) => {
                    let sum = (cpu_weight + gpu_weight).max(0.001);
                    Some((c * cpu_weight + g * gpu_weight) / sum)
                }
                (Some(c), None) => Some(c),
                (None, Some(g)) => Some(g),
                (None, None) => None,
            },
        }
    }

    /// Piecewise-linear interpolation across sorted anchor points.
    pub fn interpolate_rpm(&self, temp_c: f32) -> u16 {
        if self.points.is_empty() {
            return 1200;
        }
        let mut pts = self.points.clone();
        pts.sort_by_key(|p| p.temp_c);

        if temp_c <= pts[0].temp_c as f32 {
            return pts[0].rpm;
        }
        if temp_c >= pts[pts.len() - 1].temp_c as f32 {
            return pts[pts.len() - 1].rpm;
        }
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            if temp_c >= a.temp_c as f32 && temp_c <= b.temp_c as f32 {
                let span = (b.temp_c as f32 - a.temp_c as f32).max(0.001);
                let ratio = (temp_c - a.temp_c as f32) / span;
                let rpm = a.rpm as f32 + (b.rpm as f32 - a.rpm as f32) * ratio;
                return rpm.round().clamp(0.0, 5000.0) as u16;
            }
        }
        pts[pts.len() - 1].rpm
    }
}

/// Stateful curve evaluator applying hysteresis and ramp-up/ramp-down rate limiting
/// so the fan never hunts when temperatures hover around a threshold.
#[derive(Debug, Default)]
pub struct CurveEvaluator {
    active_curve_id: Option<String>,
    latched_temp_c: Option<f32>,
    current_rpm: Option<u16>,
    last_eval_ms: Option<i64>,
}

impl CurveEvaluator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.active_curve_id = None;
        self.latched_temp_c = None;
        self.current_rpm = None;
        self.last_eval_ms = None;
    }

    pub fn evaluate(
        &mut self,
        curve: &FanCurve,
        cpu_temp: Option<f32>,
        gpu_temp: Option<f32>,
        now_ms: i64,
    ) -> (u16, Option<f32>) {
        if self.active_curve_id.as_deref() != Some(&curve.id) {
            self.active_curve_id = Some(curve.id.clone());
            self.latched_temp_c = None;
        }

        let raw_temp = curve.pick_temp(cpu_temp, gpu_temp);
        let Some(temp) = raw_temp else {
            let fallback = curve.points.first().map(|p| p.rpm).unwrap_or(1200);
            self.current_rpm = Some(fallback);
            self.last_eval_ms = Some(now_ms);
            return (fallback, None);
        };

        let eff_temp = match self.latched_temp_c {
            None => {
                self.latched_temp_c = Some(temp);
                temp
            }
            Some(prev) => {
                // Always rise immediately when temperature increases; require hysteresis drop to step down.
                if temp > prev {
                    self.latched_temp_c = Some(temp);
                    temp
                } else if (prev - temp) >= curve.hysteresis_c {
                    self.latched_temp_c = Some(temp);
                    temp
                } else {
                    prev
                }
            }
        };

        let target_rpm = curve.interpolate_rpm(eff_temp);
        let dt_secs = self
            .last_eval_ms
            .map(|prev| ((now_ms - prev).max(0) as f32) / 1000.0)
            .unwrap_or(1.0)
            .clamp(0.05, 10.0);
        self.last_eval_ms = Some(now_ms);

        let next_rpm = match self.current_rpm {
            None => target_rpm,
            Some(cur) if target_rpm > cur => {
                let step = (curve.ramp_up_rpm_per_sec as f32 * dt_secs).round().max(1.0) as u16;
                cur.saturating_add(step).min(target_rpm)
            }
            Some(cur) if target_rpm < cur => {
                let step = (curve.ramp_down_rpm_per_sec as f32 * dt_secs).round().max(1.0) as u16;
                cur.saturating_sub(step).max(target_rpm)
            }
            Some(cur) => cur,
        };
        self.current_rpm = Some(next_rpm);
        (next_rpm, Some(eff_temp))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_interpolation_and_clamping() {
        let curve = FanCurve::balanced_preset();
        assert_eq!(curve.interpolate_rpm(20.0), 1200);
        assert_eq!(curve.interpolate_rpm(30.0), 1200);
        assert_eq!(curve.interpolate_rpm(40.0), 1400);
        assert_eq!(curve.interpolate_rpm(50.0), 1600);
        assert_eq!(curve.interpolate_rpm(95.0), 2800);
    }

    #[test]
    fn hysteresis_prevents_fan_hunting_and_ramps_smoothly() {
        let curve = FanCurve {
            id: "t".into(),
            name: "test".into(),
            sensor_source: SensorSource::MaxCpuGpu,
            hysteresis_c: 4.0,
            ramp_up_rpm_per_sec: 300,
            ramp_down_rpm_per_sec: 100,
            points: vec![
                CurvePoint { temp_c: 40, rpm: 1200 },
                CurvePoint { temp_c: 60, rpm: 2200 },
            ],
        };
        let mut ev = CurveEvaluator::new();
        let (r0, t0) = ev.evaluate(&curve, Some(60.0), None, 1000);
        assert_eq!(r0, 2200);
        assert_eq!(t0, Some(60.0));

        // Drop of 2°C is within hysteresis (4°C) -> holds at 60°C / 2200 RPM
        let (r1, t1) = ev.evaluate(&curve, Some(58.0), None, 2000);
        assert_eq!(t1, Some(60.0));
        assert_eq!(r1, 2200);

        // Drop of 5°C exceeds hysteresis -> latches 55°C (target 1950), ramps down by 100 RPM/s -> 2100
        let (r2, t2) = ev.evaluate(&curve, Some(55.0), None, 3000);
        assert_eq!(t2, Some(55.0));
        assert_eq!(r2, 2100);
    }

    #[test]
    fn weighted_sensor_source() {
        let mut curve = FanCurve::balanced_preset();
        curve.sensor_source = SensorSource::Weighted {
            cpu_weight: 0.3,
            gpu_weight: 0.7,
        };
        let t = curve.pick_temp(Some(60.0), Some(80.0)).unwrap();
        assert!((t - 74.0).abs() < 0.01);
    }
}
