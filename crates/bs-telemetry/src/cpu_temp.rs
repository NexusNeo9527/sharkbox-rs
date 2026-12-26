use std::ffi::CStr;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use sysinfo::Components;
use windows::core::w;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ,
};

/// Reads CPU temperature from HWiNFO64 shared memory (`Global\HWiNFO_SENS_SM2`).
/// Header layout (HWiNFO v5+):
/// - offset 0:  signature u32 (`0x53695748` = "HWiS")
/// - offset 4:  version u32
/// - offset 8:  revision u32
/// - offset 12: poll_time i64
/// - offset 20: sensor_section_offset u32
/// - offset 24: sensor_element_size u32
/// - offset 28: sensor_element_count u32
/// - offset 32: reading_section_offset u32
/// - offset 36: reading_element_size u32
/// - offset 40: reading_element_count u32
///
/// Reading element layout (packed):
/// - offset 0:   reading_type u32 (1 = Temp)
/// - offset 4:   sensor_index u32
/// - offset 8:   reading_id u32
/// - offset 12:  label_orig [u8; 128]
/// - offset 140: label_user [u8; 128]
/// - offset 268: unit [u8; 16]
/// - offset 284: value f64
pub fn read_hwinfo_cpu_temp() -> Option<f32> {
    unsafe {
        let handle = OpenFileMappingW(FILE_MAP_READ.0, false, w!("Global\\HWiNFO_SENS_SM2")).ok()?;
        let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
        if view.Value.is_null() {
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

        if reading_size >= 292 && reading_count < 8192 {
            for i in 0..reading_count {
                let entry = reading_off + i * reading_size;
                let r_type = read_u32(entry);
                if r_type != 1 {
                    // 1 == SENSOR_TYPE_TEMP
                    continue;
                }
                let label_bytes = std::slice::from_raw_parts(base.add(entry + 12), 128);
                let label = CStr::from_bytes_until_nul(label_bytes)
                    .ok()
                    .and_then(|c| c.to_str().ok())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let val = read_f64(entry + 284) as f32;
                if !(0.0..=125.0).contains(&val) {
                    continue;
                }
                if label.contains("cpu package")
                    || label.contains("tctl/tdie")
                    || label.contains("cpu (tctl")
                    || label.contains("cpu die")
                {
                    best_pkg = Some(val);
                    break;
                } else if label.contains("core max") || label.contains("cpu core") || label == "cpu"
                {
                    best_core = Some(best_core.map_or(val, |prev| prev.max(val)));
                }
            }
        }

        let _ = UnmapViewOfFile(view);
        let _ = CloseHandle(handle);
        best_pkg.or(best_core)
    }
}

/// Optional quick poll against a local LibreHardwareMonitor web server (`/data.json`)
/// with a strict 60ms connect timeout so it never stalls the telemetry loop.
pub fn read_lhm_http_cpu_temp(url: &str) -> Option<f32> {
    let trimmed = url.trim().trim_start_matches("http://");
    let (host_port, path) = match trimmed.find('/') {
        Some(idx) => (&trimmed[..idx], &trimmed[idx..]),
        None => (trimmed, "/data.json"),
    };
    let addr: SocketAddr = host_port.parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(60)).ok()?;
    stream.set_read_timeout(Some(Duration::from_millis(120))).ok()?;
    let req = format!("GET {path} HTTP/1.0\r\nHost: {host_port}\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).ok()?;
    let text = String::from_utf8_lossy(&raw);
    let body = text.split("\r\n\r\n").nth(1)?;
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    find_lhm_cpu_temp(&json)
}

fn find_lhm_cpu_temp(node: &serde_json::Value) -> Option<f32> {
    let text = node.get("Text").and_then(|v| v.as_str()).unwrap_or("");
    let val = node.get("Value").and_then(|v| v.as_str()).unwrap_or("");
    let low = text.to_ascii_lowercase();
    if (low.contains("cpu package") || low.contains("core average") || low.contains("tctl/tdie"))
        && val.contains('C')
    {
        let num_str: String = val
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if let Ok(t) = num_str.parse::<f32>() {
            if (0.0..=125.0).contains(&t) {
                return Some(t);
            }
        }
    }
    if let Some(children) = node.get("Children").and_then(|v| v.as_array()) {
        for ch in children {
            if let Some(found) = find_lhm_cpu_temp(ch) {
                return Some(found);
            }
        }
    }
    None
}

/// Hybrid CPU temperature query: HWiNFO64 shared memory -> optional LHM HTTP -> sysinfo.
pub fn read_cpu_temp_hybrid(
    lhm_url: Option<&str>,
    components: &mut Components,
) -> (Option<f32>, String) {
    if let Some(t) = read_hwinfo_cpu_temp() {
        return (Some(t), "HWiNFO64".into());
    }
    if let Some(url) = lhm_url {
        if !url.trim().is_empty() {
            if let Some(t) = read_lhm_http_cpu_temp(url) {
                return (Some(t), "LibreHardwareMonitor".into());
            }
        }
    }
    components.refresh(false);
    let mut best: Option<f32> = None;
    for c in components.iter() {
        let label = c.label().to_ascii_lowercase();
        if let Some(t) = c.temperature() {
            if (0.0..=125.0).contains(&t)
                && (label.contains("cpu") || label.contains("package") || label.contains("core"))
            {
                best = Some(best.map_or(t, |p| p.max(t)));
            }
        }
    }
    if let Some(t) = best {
        return (Some(t), "sysinfo".into());
    }
    (None, "Unavailable".into())
}
