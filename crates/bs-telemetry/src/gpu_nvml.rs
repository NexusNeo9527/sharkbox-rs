use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use nvml_wrapper::Nvml;
use tracing::{info, warn};

pub struct GpuReading {
    pub name: String,
    pub driver_version: Option<String>,
    pub load_pct: Option<f32>,
    pub temp_c: Option<f32>,
    pub mem_used_mb: Option<u64>,
    pub mem_total_mb: Option<u64>,
}

pub struct NvmlMonitor {
    nvml: Option<Nvml>,
}

impl Default for NvmlMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl NvmlMonitor {
    pub fn new() -> Self {
        match Nvml::init() {
            Ok(nvml) => {
                if let Ok(dev) = nvml.device_by_index(0) {
                    if let Ok(name) = dev.name() {
                        info!(gpu = %name, "NVML initialized");
                    }
                }
                Self { nvml: Some(nvml) }
            }
            Err(e) => {
                warn!("NVML unavailable (non-NVIDIA GPU or driver missing): {e}");
                Self { nvml: None }
            }
        }
    }

    pub fn read(&self) -> Option<GpuReading> {
        let nvml = self.nvml.as_ref()?;
        let device = nvml.device_by_index(0).ok()?;
        let name = device.name().ok().unwrap_or_else(|| "NVIDIA GPU".into());
        let driver_version = nvml.sys_driver_version().ok();
        let temp_c = device
            .temperature(TemperatureSensor::Gpu)
            .ok()
            .map(|t| t as f32);
        let load_pct = device.utilization_rates().ok().map(|u| u.gpu as f32);
        let (mem_used_mb, mem_total_mb) = match device.memory_info() {
            Ok(m) => (
                Some(m.used / (1024 * 1024)),
                Some(m.total / (1024 * 1024)),
            ),
            Err(_) => (None, None),
        };
        Some(GpuReading {
            name,
            driver_version,
            load_pct,
            temp_c,
            mem_used_mb,
            mem_total_mb,
        })
    }
}
