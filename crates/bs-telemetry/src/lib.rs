pub mod audio_spectrum;
pub mod cpu_temp;
pub mod gpu_nvml;
pub mod power;
pub mod process;

use std::time::Instant;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sysinfo::{Components, Disks, Networks, System};

pub use audio_spectrum::{
    compute_spectrum_level_from_mono, compute_spectrum_level_from_pcm16_stereo,
    AudioSpectrumMonitor,
};
pub use gpu_nvml::NvmlMonitor;
pub use power::{read_power_status, PowerStatus};
pub use process::{get_foreground_info, scan_game_directories, ForegroundInfo, ProcessMonitor, RunningProcess};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub timestamp_ms: i64,
    pub cpu_load_pct: f32,
    pub cpu_temp_c: Option<f32>,
    pub cpu_temp_source: String,
    pub gpu_name: Option<String>,
    pub gpu_load_pct: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    pub gpu_mem_used_mb: Option<u64>,
    pub gpu_mem_total_mb: Option<u64>,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
    pub mem_usage_pct: f32,
    pub disk_usage_pct: f32,
    pub disk_used_gb: f32,
    pub disk_total_gb: f32,
    pub net_rx_kbps: f32,
    pub net_tx_kbps: f32,
    pub power: PowerStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskSpec {
    pub name: String,
    pub mount_point: String,
    pub total_gb: f32,
    pub available_gb: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareSpecs {
    pub hostname: String,
    pub os_name: String,
    pub cpu_brand: String,
    pub cpu_cores: usize,
    pub cpu_freq_mhz: u64,
    pub gpu_name: Option<String>,
    pub gpu_driver: Option<String>,
    pub gpu_vram_mb: Option<u64>,
    pub mem_total_gb: f32,
    pub disks: Vec<DiskSpec>,
    pub network_interfaces: Vec<String>,
}

pub struct TelemetryCollector {
    sys: System,
    disks: Disks,
    networks: Networks,
    components: Components,
    cpu_reader: cpu_temp::CpuTempReader,
    nvml: NvmlMonitor,
    last_net_instant: Instant,
    lhm_url: Option<String>,
}

impl TelemetryCollector {
    pub fn new(lhm_url: Option<String>) -> Self {
        let mut sys = System::new_all();
        sys.refresh_cpu_all();
        sys.refresh_memory();
        let disks = Disks::new_with_refreshed_list();
        let networks = Networks::new_with_refreshed_list();
        let components = Components::new_with_refreshed_list();
        let cpu_reader = cpu_temp::CpuTempReader::new();
        let nvml = NvmlMonitor::new();
        Self {
            sys,
            disks,
            networks,
            components,
            cpu_reader,
            nvml,
            last_net_instant: Instant::now(),
            lhm_url,
        }
    }

    pub fn set_lhm_url(&mut self, url: Option<String>) {
        self.lhm_url = url;
    }

    pub fn sample(&mut self) -> TelemetrySnapshot {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.disks.refresh(false);
        self.networks.refresh(false);

        let now = Instant::now();
        let elapsed_secs = now
            .duration_since(self.last_net_instant)
            .as_secs_f32()
            .max(0.1);
        self.last_net_instant = now;

        let cpu_load_pct = self.sys.global_cpu_usage();
        let (cpu_temp_c, cpu_temp_source, fallback_gpu_temp) =
            self.cpu_reader
                .read_with_gpu(self.lhm_url.as_deref(), &mut self.components);

        let gpu = self.nvml.read();
        let gpu_temp_c = gpu.as_ref().and_then(|g| g.temp_c).or(fallback_gpu_temp);
        let mem_total = self.sys.total_memory() as f64;
        let mem_used = self.sys.used_memory() as f64;
        let mem_total_gb = (mem_total / (1024.0 * 1024.0 * 1024.0)) as f32;
        let mem_used_gb = (mem_used / (1024.0 * 1024.0 * 1024.0)) as f32;
        let mem_usage_pct = if mem_total > 0.0 {
            ((mem_used / mem_total) * 100.0) as f32
        } else {
            0.0
        };

        let (mut disk_total, mut disk_avail) = (0u64, 0u64);
        for d in self.disks.list() {
            disk_total += d.total_space();
            disk_avail += d.available_space();
        }
        let disk_used = disk_total.saturating_sub(disk_avail);
        let disk_total_gb = disk_total as f32 / (1024.0 * 1024.0 * 1024.0);
        let disk_used_gb = disk_used as f32 / (1024.0 * 1024.0 * 1024.0);
        let disk_usage_pct = if disk_total > 0 {
            (disk_used as f64 / disk_total as f64 * 100.0) as f32
        } else {
            0.0
        };

        let mut rx_bytes = 0u64;
        let mut tx_bytes = 0u64;
        for (_, data) in self.networks.list() {
            rx_bytes += data.received();
            tx_bytes += data.transmitted();
        }
        let net_rx_kbps = (rx_bytes as f32 / 1024.0) / elapsed_secs;
        let net_tx_kbps = (tx_bytes as f32 / 1024.0) / elapsed_secs;

        let power = power::read_power_status();

        TelemetrySnapshot {
            timestamp_ms: Utc::now().timestamp_millis(),
            cpu_load_pct,
            cpu_temp_c,
            cpu_temp_source,
            gpu_name: gpu.as_ref().map(|g| g.name.clone()),
            gpu_load_pct: gpu.as_ref().and_then(|g| g.load_pct),
            gpu_temp_c,
            gpu_mem_used_mb: gpu.as_ref().and_then(|g| g.mem_used_mb),
            gpu_mem_total_mb: gpu.as_ref().and_then(|g| g.mem_total_mb),
            mem_used_gb,
            mem_total_gb,
            mem_usage_pct,
            disk_usage_pct,
            disk_used_gb,
            disk_total_gb,
            net_rx_kbps,
            net_tx_kbps,
            power,
        }
    }

    pub fn hardware_specs(&mut self) -> HardwareSpecs {
        self.sys.refresh_cpu_all();
        self.sys.refresh_memory();
        self.disks.refresh(true);
        let gpu = self.nvml.read();

        let cpu_brand = self
            .sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_else(|| "Unknown CPU".into());
        let cpu_freq_mhz = self.sys.cpus().first().map(|c| c.frequency()).unwrap_or(0);
        let disks = self
            .disks
            .list()
            .iter()
            .map(|d| DiskSpec {
                name: d.name().to_string_lossy().to_string(),
                mount_point: d.mount_point().to_string_lossy().to_string(),
                total_gb: d.total_space() as f32 / (1024.0 * 1024.0 * 1024.0),
                available_gb: d.available_space() as f32 / (1024.0 * 1024.0 * 1024.0),
            })
            .collect();
        let network_interfaces = self
            .networks
            .list()
            .iter()
            .map(|(name, _)| name.clone())
            .collect();

        HardwareSpecs {
            hostname: System::host_name().unwrap_or_else(|| "Unknown".into()),
            os_name: System::long_os_version().unwrap_or_else(|| "Windows".into()),
            cpu_brand,
            cpu_cores: self.sys.cpus().len(),
            cpu_freq_mhz,
            gpu_name: gpu.as_ref().map(|g| g.name.clone()),
            gpu_driver: gpu.as_ref().and_then(|g| g.driver_version.clone()),
            gpu_vram_mb: gpu.as_ref().and_then(|g| g.mem_total_mb),
            mem_total_gb: self.sys.total_memory() as f32 / (1024.0 * 1024.0 * 1024.0),
            disks,
            network_interfaces,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_collector_samples_real_metrics() {
        let mut c = TelemetryCollector::new(None);
        let snap = c.sample();
        assert!(snap.mem_total_gb > 0.0);
        assert!(snap.disk_total_gb > 0.0);
        assert!(snap.mem_usage_pct >= 0.0 && snap.mem_usage_pct <= 100.0);
        let specs = c.hardware_specs();
        assert!(specs.cpu_cores > 0);
        assert!(!specs.cpu_brand.is_empty());
    }
}
