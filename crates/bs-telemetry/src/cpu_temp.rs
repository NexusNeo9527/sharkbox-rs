use std::ffi::CStr;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use sysinfo::Components;
use windows::core::{w, BSTR, PCWSTR, VARIANT};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ,
    MEMORY_BASIC_INFORMATION,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};

const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;

/// Converts a Windows PDH Thermal Zone Kelvin reading into Celsius.
/// `High Precision Temperature` is reported in tenths of a Kelvin (e.g. `3010` = `27.85°C`);
/// standard `Temperature` is whole Kelvin (e.g. `320` = `46.85°C`).
pub fn kelvin_counter_to_celsius(raw: f64, high_precision: bool) -> Option<f32> {
    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }
    let c = if high_precision || raw > 1000.0 {
        (raw / 10.0 - 273.15) as f32
    } else {
        (raw - 273.15) as f32
    };
    if (1.0..=125.0).contains(&c) {
        Some(c)
    } else {
        None
    }
}

/// Persistent Win32 PDH reader for `\Thermal Zone Information(*)\High Precision Temperature`
/// (readable without Administrator privileges on Windows 10/11).
pub struct PdhThermalReader {
    query: isize,
    counter: isize,
    high_precision: bool,
}

impl PdhThermalReader {
    pub fn new() -> Option<Self> {
        unsafe {
            let mut query: isize = 0;
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut counter: isize = 0;
            let hp = PdhAddEnglishCounterW(
                query,
                w!("\\Thermal Zone Information(*)\\High Precision Temperature"),
                0,
                &mut counter,
            );
            let high_precision = if hp == 0 {
                true
            } else {
                let std_st = PdhAddEnglishCounterW(
                    query,
                    w!("\\Thermal Zone Information(*)\\Temperature"),
                    0,
                    &mut counter,
                );
                if std_st != 0 {
                    let _ = PdhCloseQuery(query);
                    return None;
                }
                false
            };
            Some(Self {
                query,
                counter,
                high_precision,
            })
        }
    }

    pub fn read_max_celsius(&mut self) -> Option<f32> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let mut buf_size: u32 = 0;
            let mut item_count: u32 = 0;
            let st = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                None,
            );
            if st != PDH_MORE_DATA || buf_size == 0 {
                return None;
            }
            // Allocate as Vec<u64> so alignment satisfies PDH_FMT_COUNTERVALUE_ITEM_W on x64.
            let mut aligned = vec![0u64; (buf_size as usize).div_ceil(8)];
            let ptr = aligned.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            let st2 = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                Some(ptr),
            );
            if st2 != 0 || item_count == 0 {
                return None;
            }
            let items = std::slice::from_raw_parts(ptr, item_count as usize);
            let mut best: Option<f32> = None;
            for item in items {
                if item.FmtValue.CStatus != 0 {
                    continue;
                }
                let raw = item.FmtValue.Anonymous.doubleValue;
                if let Some(c) = kelvin_counter_to_celsius(raw, self.high_precision) {
                    best = Some(best.map_or(c, |prev| prev.max(c)));
                }
            }
            best
        }
    }
}

impl Drop for PdhThermalReader {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

struct WmiSource {
    services: Option<IWbemServices>,
    last_attempt: Option<Instant>,
}

impl Default for WmiSource {
    fn default() -> Self {
        Self {
            services: None,
            last_attempt: None,
        }
    }
}

impl WmiSource {
    fn ensure_connected(&mut self, namespace: &str) -> Option<&IWbemServices> {
        if self.services.is_some() {
            return self.services.as_ref();
        }
        // Rate-limit retries on missing/access-denied namespaces to once every 30s.
        if let Some(prev) = self.last_attempt {
            if prev.elapsed() < Duration::from_secs(30) {
                return None;
            }
        }
        self.last_attempt = Some(Instant::now());
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let svc = locator
                .ConnectServer(
                    &BSTR::from(namespace),
                    &BSTR::default(),
                    &BSTR::default(),
                    &BSTR::default(),
                    0,
                    &BSTR::default(),
                    None,
                )
                .ok()?;
            let _ = CoSetProxyBlanket(
                &svc,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            );
            self.services = Some(svc);
        }
        self.services.as_ref()
    }

    fn invalidate(&mut self) {
        self.services = None;
    }
}

fn variant_to_f32(v: &VARIANT) -> Option<f32> {
    if let Ok(x) = f64::try_from(v) {
        return Some(x as f32);
    }
    if let Ok(x) = i32::try_from(v) {
        return Some(x as f32);
    }
    if let Ok(x) = u32::try_from(v) {
        return Some(x as f32);
    }
    if let Ok(x) = i16::try_from(v) {
        return Some(x as f32);
    }
    if let Ok(x) = u16::try_from(v) {
        return Some(x as f32);
    }
    if let Ok(x) = i64::try_from(v) {
        return Some(x as f32);
    }
    if let Ok(x) = u64::try_from(v) {
        return Some(x as f32);
    }
    if let Ok(b) = BSTR::try_from(v) {
        return b.to_string().trim().parse::<f32>().ok();
    }
    None
}

fn variant_to_string(v: &VARIANT) -> Option<String> {
    BSTR::try_from(v).ok().map(|b| b.to_string())
}

fn query_hwmon_wmi_cpu_temp(svc: &IWbemServices) -> Result<Option<f32>, ()> {
    unsafe {
        let enumerator = svc
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT Name, Value FROM Sensor WHERE SensorType='Temperature'"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .map_err(|_| ())?;

        let mut best_pkg: Option<f32> = None;
        let mut best_core: Option<f32> = None;
        loop {
            let mut objs: [Option<IWbemClassObject>; 1] = [None];
            let mut returned: u32 = 0;
            let hr = enumerator.Next(WBEM_INFINITE, &mut objs, &mut returned);
            if hr.is_err() || returned == 0 {
                break;
            }
            if let Some(obj) = objs[0].take() {
                let mut name_v = VARIANT::default();
                let mut val_v = VARIANT::default();
                let name_ok = obj.Get(w!("Name"), 0, &mut name_v, None, None).is_ok();
                let val_ok = obj.Get(w!("Value"), 0, &mut val_v, None, None).is_ok();
                if name_ok && val_ok {
                    let name = variant_to_string(&name_v)
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    if let Some(t) = variant_to_f32(&val_v) {
                        if (1.0..=125.0).contains(&t) {
                            if name.contains("cpu package")
                                || name.contains("tctl/tdie")
                                || name.contains("cpu (tctl")
                                || name.contains("cpu die")
                                || name.contains("core average")
                            {
                                best_pkg = Some(t);
                                break;
                            } else if name.contains("core max")
                                || name.contains("cpu core")
                                || name == "cpu"
                            {
                                best_core = Some(best_core.map_or(t, |p| p.max(t)));
                            }
                        }
                    }
                }
            }
        }
        Ok(best_pkg.or(best_core))
    }
}

fn query_lenovo_wmi_cpu_temp(svc: &IWbemServices) -> Result<Option<f32>, ()> {
    unsafe {
        let enumerator = svc
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT __RELPATH FROM LENOVO_GAMEZONE_DATA"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .map_err(|_| ())?;

        let mut objs: [Option<IWbemClassObject>; 1] = [None];
        let mut returned: u32 = 0;
        let hr = enumerator.Next(WBEM_INFINITE, &mut objs, &mut returned);
        if hr.is_err() || returned == 0 {
            return Ok(None);
        }
        let Some(obj) = objs[0].take() else {
            return Ok(None);
        };
        let mut relpath_v = VARIANT::default();
        if obj.Get(w!("__RELPATH"), 0, &mut relpath_v, None, None).is_err() {
            return Ok(None);
        }
        let Some(relpath) = variant_to_string(&relpath_v) else {
            return Ok(None);
        };

        let mut out_params: Option<IWbemClassObject> = None;
        svc.ExecMethod(
            &BSTR::from(relpath.as_str()),
            &BSTR::from("GetCPUTemp"),
            Default::default(),
            None,
            None,
            Some(&mut out_params),
            None,
        )
        .map_err(|_| ())?;

        if let Some(out) = out_params {
            let mut data_v = VARIANT::default();
            if out.Get(w!("Data"), 0, &mut data_v, None, None).is_ok() {
                if let Some(t) = variant_to_f32(&data_v) {
                    if (1.0..=125.0).contains(&t) {
                        return Ok(Some(t));
                    }
                }
            }
        }
        Ok(None)
    }
}

#[derive(Default)]
pub struct WmiTempReader {
    lhm: WmiSource,
    ohm: WmiSource,
    lenovo: WmiSource,
}

impl WmiTempReader {
    pub fn read(&mut self) -> Option<(f32, &'static str)> {
        if let Some(svc) = self.lhm.ensure_connected(r"root\LibreHardwareMonitor") {
            match query_hwmon_wmi_cpu_temp(svc) {
                Ok(Some(t)) => return Some((t, "LHM WMI")),
                Ok(None) => {}
                Err(()) => self.lhm.invalidate(),
            }
        }
        if let Some(svc) = self.ohm.ensure_connected(r"root\OpenHardwareMonitor") {
            match query_hwmon_wmi_cpu_temp(svc) {
                Ok(Some(t)) => return Some((t, "OHM WMI")),
                Ok(None) => {}
                Err(()) => self.ohm.invalidate(),
            }
        }
        if let Some(svc) = self.lenovo.ensure_connected(r"root\WMI") {
            match query_lenovo_wmi_cpu_temp(svc) {
                Ok(Some(t)) => return Some((t, "Lenovo WMI")),
                Ok(None) => {}
                Err(()) => self.lenovo.invalidate(),
            }
        }
        None
    }
}

/// Reads CPU and fallback GPU temperatures from HWiNFO64 shared memory (`Global\HWiNFO_SENS_SM2`)
/// with strict `VirtualQuery` bounds validation.
pub fn read_hwinfo_temps() -> Option<(Option<f32>, Option<f32>)> {
    unsafe {
        let handle = OpenFileMappingW(FILE_MAP_READ.0, false, w!("Global\\HWiNFO_SENS_SM2")).ok()?;
        let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
        if view.Value.is_null() {
            let _ = CloseHandle(handle);
            return None;
        }
        let mut mbi = MEMORY_BASIC_INFORMATION::default();
        let vq_len = VirtualQuery(
            Some(view.Value),
            &mut mbi,
            std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
        );
        let region_size = if vq_len > 0 { mbi.RegionSize } else { 0 };
        if region_size < 44 {
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(handle);
            return None;
        }

        let base = view.Value as *const u8;
        let read_u32 = |off: usize| -> u32 {
            let ptr = base.add(off) as *const u32;
            std::ptr::read_unaligned(ptr)
        };
        let read_f64 = |off: usize| -> f64 {
            let ptr = base.add(off) as *const f64;
            std::ptr::read_unaligned(ptr)
        };

        let sig = read_u32(0);
        if sig != 0x5369_5748 {
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(handle);
            return None;
        }

        let reading_off = read_u32(32) as usize;
        let reading_size = read_u32(36) as usize;
        let reading_count = read_u32(40) as usize;

        let mut best_pkg: Option<f32> = None;
        let mut best_core: Option<f32> = None;
        let mut best_gpu: Option<f32> = None;
        let mut best_gpu_hot: Option<f32> = None;

        if reading_size >= 292 && reading_count < 8192 {
            for i in 0..reading_count {
                let Some(entry_delta) = i.checked_mul(reading_size) else {
                    break;
                };
                let Some(entry) = reading_off.checked_add(entry_delta) else {
                    break;
                };
                let Some(entry_end) = entry.checked_add(292) else {
                    break;
                };
                if entry_end > region_size {
                    break;
                }
                let r_type = read_u32(entry);
                if r_type != 1 {
                    continue;
                }
                let label_bytes = std::slice::from_raw_parts(base.add(entry + 12), 128);
                let label = CStr::from_bytes_until_nul(label_bytes)
                    .ok()
                    .and_then(|c| c.to_str().ok())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let val = read_f64(entry + 284) as f32;
                if !val.is_finite() || !(0.0..=125.0).contains(&val) {
                    continue;
                }
                if label.contains("cpu package")
                    || label.contains("tctl/tdie")
                    || label.contains("cpu (tctl")
                    || label.contains("cpu die")
                {
                    best_pkg = Some(val);
                } else if label.contains("core max") || label.contains("cpu core") || label == "cpu"
                {
                    best_core = Some(best_core.map_or(val, |prev| prev.max(val)));
                } else if label.contains("gpu temperature")
                    || label.contains("gpu core")
                    || label.contains("gpu edge")
                    || label.contains("gpu thermal diode")
                {
                    best_gpu = Some(best_gpu.map_or(val, |prev| prev.max(val)));
                } else if label.contains("gpu hotspot") || label.contains("gpu hot spot") {
                    best_gpu_hot = Some(best_gpu_hot.map_or(val, |prev| prev.max(val)));
                }
            }
        }

        let _ = UnmapViewOfFile(view);
        let _ = CloseHandle(handle);
        let cpu = best_pkg.or(best_core);
        let gpu = best_gpu.or(best_gpu_hot);
        if cpu.is_some() || gpu.is_some() {
            Some((cpu, gpu))
        } else {
            None
        }
    }
}

/// Reads CPU temperature from HWiNFO64 shared memory (`Global\HWiNFO_SENS_SM2`).
pub fn read_hwinfo_cpu_temp() -> Option<f32> {
    read_hwinfo_temps().and_then(|(cpu, _)| cpu)
}

fn parse_lhm_temp_value(val: &str) -> Option<f32> {
    if !val.contains('C') {
        return None;
    }
    let trimmed = val.trim_start();
    let num_str: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .map(|c| if c == ',' { '.' } else { c })
        .collect();
    let t = num_str.parse::<f32>().ok()?;
    if t.is_finite() && (0.0..=125.0).contains(&t) {
        Some(t)
    } else {
        None
    }
}

/// Optional quick poll against a local LibreHardwareMonitor web server (`/data.json`)
/// with hostname resolution, 2 MB response cap, and strict timeouts.
pub fn read_lhm_http_temps(url: &str) -> Option<(Option<f32>, Option<f32>)> {
    let trimmed = url.trim().trim_start_matches("http://");
    let (host_port, path) = match trimmed.find('/') {
        Some(idx) => (&trimmed[..idx], &trimmed[idx..]),
        None => (trimmed, "/data.json"),
    };
    let addr = host_port.to_socket_addrs().ok()?.next()?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(60)).ok()?;
    stream.set_read_timeout(Some(Duration::from_millis(120))).ok()?;
    let req = format!("GET {path} HTTP/1.0\r\nHost: {host_port}\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    stream.take(2 * 1024 * 1024).read_to_end(&mut raw).ok()?;
    let text = String::from_utf8_lossy(&raw);
    let body = text.split("\r\n\r\n").nth(1)?;
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let mut cpu = None;
    let mut gpu = None;
    find_lhm_temps(&json, &mut cpu, &mut gpu);
    if cpu.is_some() || gpu.is_some() {
        Some((cpu, gpu))
    } else {
        None
    }
}

/// Optional quick poll against a local LibreHardwareMonitor web server (`/data.json`)
/// returning the CPU temperature.
pub fn read_lhm_http_cpu_temp(url: &str) -> Option<f32> {
    read_lhm_http_temps(url).and_then(|(cpu, _)| cpu)
}

fn find_lhm_temps(node: &serde_json::Value, cpu: &mut Option<f32>, gpu: &mut Option<f32>) {
    let text = node.get("Text").and_then(|v| v.as_str()).unwrap_or("");
    let val = node.get("Value").and_then(|v| v.as_str()).unwrap_or("");
    let low = text.to_ascii_lowercase();
    if let Some(t) = parse_lhm_temp_value(val) {
        if cpu.is_none()
            && (low.contains("cpu package")
                || low.contains("core average")
                || low.contains("tctl/tdie"))
        {
            *cpu = Some(t);
        } else if gpu.is_none()
            && (low.contains("gpu core")
                || low.contains("gpu temperature")
                || low.contains("gpu edge")
                || low.contains("gpu package"))
        {
            *gpu = Some(t);
        }
    }
    if cpu.is_some() && gpu.is_some() {
        return;
    }
    if let Some(children) = node.get("Children").and_then(|v| v.as_array()) {
        for ch in children {
            find_lhm_temps(ch, cpu, gpu);
            if cpu.is_some() && gpu.is_some() {
                return;
            }
        }
    }
}

fn read_sysinfo_temp(components: &mut Components) -> Option<f32> {
    components.refresh(false);
    let mut best_cpu: Option<f32> = None;
    let mut best_acpi: Option<f32> = None;
    for c in components.iter() {
        let label = c.label().to_ascii_lowercase();
        let Some(t) = c.temperature() else { continue };
        if !(1.0..=125.0).contains(&t) {
            continue;
        }
        if label.contains("cpu")
            || label.contains("package")
            || label.contains("core")
            || label.contains("tctl")
            || label.contains("tdie")
        {
            best_cpu = Some(best_cpu.map_or(t, |p| p.max(t)));
        } else if label.contains("acpi") || label.contains("thermal") || label.contains("tz") {
            best_acpi = Some(best_acpi.map_or(t, |p| p.max(t)));
        }
    }
    best_cpu.or(best_acpi)
}

/// Multi-tier native CPU temperature reader:
/// 1. HWiNFO64 shared memory (`"HWiNFO64"`)
/// 2. Optional LibreHardwareMonitor HTTP JSON (`"LibreHardwareMonitor"`)
/// 3. Native WMI (`"LHM WMI"` / `"OHM WMI"` / `"Lenovo WMI"` when elevated)
/// 4. `sysinfo::Components` (CPU/package labels first, then ACPI thermal zones) (`"sysinfo"`)
/// 5. Win32 PDH `\Thermal Zone Information` (non-admin ACPI fallback) (`"Windows ACPI"`)
pub struct CpuTempReader {
    pdh: Option<PdhThermalReader>,
    wmi: WmiTempReader,
    lhm_last_url: Option<String>,
    lhm_last_fail: Option<Instant>,
}

impl Default for CpuTempReader {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuTempReader {
    pub fn new() -> Self {
        Self {
            pdh: PdhThermalReader::new(),
            wmi: WmiTempReader::default(),
            lhm_last_url: None,
            lhm_last_fail: None,
        }
    }

    pub fn read_with_gpu(
        &mut self,
        lhm_url: Option<&str>,
        components: &mut Components,
    ) -> (Option<f32>, String, Option<f32>) {
        let mut fallback_gpu: Option<f32> = None;

        if let Some((hw_cpu, hw_gpu)) = read_hwinfo_temps() {
            if hw_gpu.is_some() {
                fallback_gpu = hw_gpu;
            }
            if let Some(t) = hw_cpu {
                return (Some(t), "HWiNFO64".into(), fallback_gpu);
            }
        }

        if let Some(url) = lhm_url.map(|u| u.trim()).filter(|u| !u.is_empty()) {
            if self.lhm_last_url.as_deref() != Some(url) {
                self.lhm_last_url = Some(url.to_string());
                self.lhm_last_fail = None;
            }
            let backed_off = self
                .lhm_last_fail
                .map(|t| t.elapsed() < Duration::from_secs(30))
                .unwrap_or(false);
            if !backed_off {
                match read_lhm_http_temps(url) {
                    Some((lhm_cpu, lhm_gpu)) => {
                        self.lhm_last_fail = None;
                        if fallback_gpu.is_none() {
                            fallback_gpu = lhm_gpu;
                        }
                        if let Some(t) = lhm_cpu {
                            return (Some(t), "LibreHardwareMonitor".into(), fallback_gpu);
                        }
                    }
                    None => {
                        self.lhm_last_fail = Some(Instant::now());
                    }
                }
            }
        } else {
            self.lhm_last_url = None;
            self.lhm_last_fail = None;
        }

        if let Some((t, src)) = self.wmi.read() {
            return (Some(t), src.into(), fallback_gpu);
        }
        if let Some(t) = read_sysinfo_temp(components) {
            return (Some(t), "sysinfo".into(), fallback_gpu);
        }
        if let Some(ref mut pdh) = self.pdh {
            if let Some(t) = pdh.read_max_celsius() {
                return (Some(t), "Windows ACPI".into(), fallback_gpu);
            }
        }
        (None, "Unavailable".into(), fallback_gpu)
    }

    pub fn read(
        &mut self,
        lhm_url: Option<&str>,
        components: &mut Components,
    ) -> (Option<f32>, String) {
        let (cpu, src, _) = self.read_with_gpu(lhm_url, components);
        (cpu, src)
    }
}

/// Compatibility wrapper for one-shot CPU temperature probing.
pub fn read_cpu_temp_hybrid(
    lhm_url: Option<&str>,
    components: &mut Components,
) -> (Option<f32>, String) {
    let mut reader = CpuTempReader::new();
    reader.read(lhm_url, components)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kelvin_counter_conversion_and_bounds() {
        let hp = kelvin_counter_to_celsius(3010.0, true).expect("3010 decikelvin valid");
        assert!((hp - 27.85).abs() < 0.05);

        let std_k = kelvin_counter_to_celsius(320.0, false).expect("320 kelvin valid");
        assert!((std_k - 46.85).abs() < 0.05);

        let auto_hp = kelvin_counter_to_celsius(3282.0, false).expect("auto high precision");
        assert!((auto_hp - 55.05).abs() < 0.05);

        assert!(kelvin_counter_to_celsius(0.0, true).is_none());
        assert!(kelvin_counter_to_celsius(f64::NAN, true).is_none());
        assert!(kelvin_counter_to_celsius(5000.0, true).is_none());
        assert!(kelvin_counter_to_celsius(200.0, false).is_none());
    }

    #[test]
    fn pdh_reader_initializes_without_panic() {
        let mut reader = PdhThermalReader::new();
        if let Some(ref mut r) = reader {
            let _ = r.read_max_celsius();
        }
    }

    #[test]
    fn parse_lhm_temp_handles_dot_comma_and_rejects_invalid() {
        assert_eq!(parse_lhm_temp_value("65.5 °C"), Some(65.5));
        assert_eq!(parse_lhm_temp_value("  72,25 °C"), Some(72.25));
        assert_eq!(parse_lhm_temp_value("140 °F"), None);
        assert_eq!(parse_lhm_temp_value("N/A"), None);
        assert_eq!(parse_lhm_temp_value("150.0 °C"), None);
    }

    #[test]
    fn find_lhm_temps_extracts_cpu_and_gpu() {
        let sample = serde_json::json!({
            "Text": "Computer",
            "Children": [
                {
                    "Text": "AMD Ryzen 7",
                    "Children": [
                        { "Text": "CPU (Tctl/Tdie)", "Value": "74,5 °C", "Children": [] }
                    ]
                },
                {
                    "Text": "AMD Radeon RX 7800M",
                    "Children": [
                        { "Text": "GPU Core", "Value": "61.0 °C", "Children": [] }
                    ]
                }
            ]
        });
        let mut cpu = None;
        let mut gpu = None;
        find_lhm_temps(&sample, &mut cpu, &mut gpu);
        assert_eq!(cpu, Some(74.5));
        assert_eq!(gpu, Some(61.0));
    }
}
