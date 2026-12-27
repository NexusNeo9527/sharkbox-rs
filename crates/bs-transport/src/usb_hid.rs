use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use tokio::sync::mpsc;
use tracing::{debug, info, warn};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Register_Notification, CM_Unregister_Notification, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL,
    CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
    CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_2, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
    CR_SUCCESS, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HCMNOTIFICATION, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetManufacturerString,
    HidD_GetPreparsedData, HidD_GetProductString, HidD_GetSerialNumberString, HidP_GetCaps,
    HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_INSUFFICIENT_BUFFER, ERROR_IO_PENDING,
    ERROR_NO_MORE_ITEMS, ERROR_OPERATION_ABORTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
    WAIT_EVENT, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{
    CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE,
};

use crate::{
    is_blocked_hid_usage_page, is_cooler_candidate_usb, CoolerModel, CoolerTransport,
    DriverRegistry, RawPacket, TransportError, TransportInfo, TransportKind, UsbDeviceInfo,
    BRB02_USB_PID, BRB03_USB_PID, USB_VENDOR_ID,
};

/// Default Windows HID interrupt report length (1-byte Report ID `0x00` + 64-byte payload).
pub const DEFAULT_HID_REPORT_LEN: usize = 65;

const WRITE_TIMEOUT_MS: u32 = 3000;

/// Packs raw `0xA5` frame bytes into fixed-length Windows HID output reports
/// prefixed with Report ID `0x00` and zero-padded to `report_len` bytes.
pub fn pack_hid_output_reports(frame_bytes: &[u8], report_len: usize) -> Vec<Vec<u8>> {
    if frame_bytes.is_empty() {
        return Vec::new();
    }
    let effective_len = if report_len <= 1 {
        DEFAULT_HID_REPORT_LEN
    } else {
        report_len
    };
    let payload_cap = effective_len - 1;
    let mut reports = Vec::with_capacity(frame_bytes.len().div_ceil(payload_cap));
    for chunk in frame_bytes.chunks(payload_cap) {
        let mut buf = vec![0u8; effective_len];
        buf[0] = 0x00; // Report ID 0
        buf[1..1 + chunk.len()].copy_from_slice(chunk);
        reports.push(buf);
    }
    reports
}

/// Strips the leading Report ID `0x00` from a raw Windows HID input report.
pub fn unpack_hid_input_report(raw: &[u8], expected_report_len: usize) -> Vec<u8> {
    if raw.is_empty() {
        return Vec::new();
    }
    if expected_report_len > 1 && raw.len() == expected_report_len && raw[0] == 0x00 {
        return raw[1..].to_vec();
    }
    if raw.len() > 1 && raw[0] == 0x00 {
        return raw[1..].to_vec();
    }
    raw.to_vec()
}

/// Thread-safe RAII wrapper for a Win32 `HANDLE`.
struct OwnedHandle(HANDLE);

unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}

impl OwnedHandle {
    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn utf16_buf_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

fn query_hid_strings(handle: HANDLE) -> (Option<String>, Option<String>, Option<String>) {
    let mut mfg_buf = [0u16; 128];
    let manufacturer = unsafe {
        if HidD_GetManufacturerString(
            handle,
            mfg_buf.as_mut_ptr() as *mut c_void,
            (mfg_buf.len() * 2) as u32,
        )
        .as_bool()
        {
            let s = utf16_buf_to_string(&mfg_buf);
            if s.is_empty() { None } else { Some(s) }
        } else {
            None
        }
    };

    let mut prod_buf = [0u16; 128];
    let product = unsafe {
        if HidD_GetProductString(
            handle,
            prod_buf.as_mut_ptr() as *mut c_void,
            (prod_buf.len() * 2) as u32,
        )
        .as_bool()
        {
            let s = utf16_buf_to_string(&prod_buf);
            if s.is_empty() { None } else { Some(s) }
        } else {
            None
        }
    };

    let mut serial_buf = [0u16; 128];
    let serial = unsafe {
        if HidD_GetSerialNumberString(
            handle,
            serial_buf.as_mut_ptr() as *mut c_void,
            (serial_buf.len() * 2) as u32,
        )
        .as_bool()
        {
            let s = utf16_buf_to_string(&serial_buf);
            if s.is_empty() { None } else { Some(s) }
        } else {
            None
        }
    };

    (manufacturer, product, serial)
}

fn query_hid_caps(handle: HANDLE) -> Option<HIDP_CAPS> {
    unsafe {
        let mut preparsed = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(handle, &mut preparsed).as_bool() {
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        let status = HidP_GetCaps(preparsed, &mut caps);
        let _ = HidD_FreePreparsedData(preparsed);
        if status == HIDP_STATUS_SUCCESS {
            Some(caps)
        } else {
            None
        }
    }
}

fn probe_hid_path(path: &str, include_all_vendor: bool) -> Option<UsbDeviceInfo> {
    let wide = to_wide_null(path);
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0, // Non-exclusive metadata query
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?
    };
    let owned = OwnedHandle(handle);

    let mut attrs = HIDD_ATTRIBUTES {
        Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    let got_attrs = unsafe { HidD_GetAttributes(owned.raw(), &mut attrs).as_bool() };
    if !got_attrs || attrs.VendorID != USB_VENDOR_ID {
        return None;
    }

    let is_known_pid = attrs.ProductID == BRB02_USB_PID || attrs.ProductID == BRB03_USB_PID;
    if !include_all_vendor && !is_known_pid {
        return None;
    }

    let caps = query_hid_caps(owned.raw());
    let (usage_page, usage, in_len, out_len) = match caps {
        Some(c) => (
            c.UsagePage,
            c.Usage,
            c.InputReportByteLength as usize,
            c.OutputReportByteLength as usize,
        ),
        None => (0, 0, DEFAULT_HID_REPORT_LEN, DEFAULT_HID_REPORT_LEN),
    };

    if !include_all_vendor && usage_page < 0xFF00 {
        return None;
    }
    if in_len == 0 && out_len == 0 {
        return None;
    }

    let (manufacturer, product_name, serial_number) = query_hid_strings(owned.raw());
    let mut model = CoolerModel::from_usb_pid(attrs.ProductID);
    if model == CoolerModel::Unknown {
        if let Some(ref name) = product_name {
            model = CoolerModel::from_name(name);
        }
    }

    Some(UsbDeviceInfo {
        path: path.to_string(),
        vid: attrs.VendorID,
        pid: attrs.ProductID,
        usage_page,
        usage,
        input_report_len: if in_len > 0 {
            in_len
        } else {
            DEFAULT_HID_REPORT_LEN
        },
        output_report_len: if out_len > 0 {
            out_len
        } else {
            DEFAULT_HID_REPORT_LEN
        },
        manufacturer,
        product_name,
        serial_number,
        model,
    })
}

fn probe_hid_cooler_candidate(path: &str, registry: &DriverRegistry) -> Option<UsbDeviceInfo> {
    let wide = to_wide_null(path);
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0, // Non-exclusive metadata query
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?
    };
    let owned = OwnedHandle(handle);

    let mut attrs = HIDD_ATTRIBUTES {
        Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    if !unsafe { HidD_GetAttributes(owned.raw(), &mut attrs).as_bool() } {
        return None;
    }

    let caps = query_hid_caps(owned.raw())?;
    let usage_page = caps.UsagePage;
    let in_len = caps.InputReportByteLength as usize;
    let out_len = caps.OutputReportByteLength as usize;

    // Strictly block mice/keyboards/gamepads/consumer/standard HID pages.
    if is_blocked_hid_usage_page(usage_page) || (in_len == 0 && out_len == 0) {
        return None;
    }

    let (manufacturer, product_name, serial_number) = query_hid_strings(owned.raw());
    let mut info = UsbDeviceInfo {
        path: path.to_string(),
        vid: attrs.VendorID,
        pid: attrs.ProductID,
        usage_page,
        usage: caps.Usage,
        input_report_len: in_len,
        output_report_len: out_len,
        manufacturer: manufacturer.clone(),
        product_name: product_name.clone(),
        serial_number,
        model: CoolerModel::from_usb_pid(attrs.ProductID),
    };

    if let Some((_desc, model, _caps)) = registry.match_usb(&info) {
        info.model = model;
        return Some(info);
    }

    if is_cooler_candidate_usb(
        attrs.VendorID,
        usage_page,
        manufacturer.as_deref(),
        product_name.as_deref(),
    ) {
        if info.model == CoolerModel::Unknown {
            if let Some(ref name) = product_name {
                info.model = CoolerModel::from_name(name);
            }
        }
        return Some(info);
    }

    None
}

fn enumerate_hid_interfaces() -> Result<Vec<String>, TransportError> {
    let hid_guid = unsafe { HidD_GetHidGuid() };
    let dev_info = unsafe {
        SetupDiGetClassDevsW(
            Some(&hid_guid),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
        .map_err(|e| TransportError::Usb(format!("SetupDiGetClassDevsW failed: {e}")))?
    };

    let mut paths = Vec::new();
    let mut index = 0u32;

    loop {
        let mut iface_data = SP_DEVICE_INTERFACE_DATA {
            cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };

        let ok = unsafe {
            SetupDiEnumDeviceInterfaces(
                dev_info,
                None,
                &hid_guid,
                index,
                &mut iface_data,
            )
        };
        if let Err(e) = ok {
            let err_code = unsafe { GetLastError() };
            if err_code == ERROR_NO_MORE_ITEMS {
                break;
            }
            debug!(index, err = %e, "SetupDiEnumDeviceInterfaces stopped");
            break;
        }
        index += 1;

        let mut required_size = 0u32;
        let _ = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                None,
                0,
                Some(&mut required_size),
                None,
            )
        };
        let err = unsafe { GetLastError() };
        if required_size == 0 || (err != ERROR_INSUFFICIENT_BUFFER && err.0 != 0) {
            continue;
        }

        // Allocate 8-byte-aligned backing storage for SP_DEVICE_INTERFACE_DETAIL_DATA_W
        let words = (required_size as usize).div_ceil(8);
        let mut aligned_buf = vec![0u64; words.max(1)];
        let detail_ptr = aligned_buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        unsafe {
            // Must be 8 on x64 and 6 on x86 (size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>()).
            (*detail_ptr).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        }

        let got_detail = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                Some(detail_ptr),
                required_size,
                None,
                None,
            )
        };
        if got_detail.is_err() {
            continue;
        }

        let path_ptr = unsafe { ptr::addr_of!((*detail_ptr).DevicePath) as *const u16 };
        let path_str = unsafe { PWSTR(path_ptr as *mut u16).to_string() };
        if let Ok(p) = path_str {
            if !p.is_empty() {
                paths.push(p);
            }
        }
    }

    unsafe {
        let _ = SetupDiDestroyDeviceInfoList(dev_info);
    }

    Ok(paths)
}

/// Enumerates connected Black Shark USB HID coolers (`VID 0xE2B7`, `PID 0x7001 / 0x7002`).
pub async fn discover_usb_coolers(
    include_all_vendor: bool,
) -> Result<Vec<UsbDeviceInfo>, TransportError> {
    tokio::task::spawn_blocking(move || {
        let paths = enumerate_hid_interfaces()?;
        let mut found: Vec<UsbDeviceInfo> = paths
            .into_iter()
            .filter_map(|p| probe_hid_path(&p, include_all_vendor))
            .collect();

        found.sort_by_key(|d| {
            let vendor_page_rank = if d.usage_page >= 0xFF00 { 0u8 } else { 1u8 };
            let pid_rank = match d.pid {
                BRB02_USB_PID => 0u8,
                BRB03_USB_PID => 1u8,
                _ => 2u8,
            };
            (vendor_page_rank, pid_rank, d.vid, d.pid)
        });
        Ok(found)
    })
    .await?
}

/// Enumerates cooler-only USB HID devices across all vendors (strictly blocking
/// mice, keyboards, headsets, gamepads, and standard HID input pages).
pub async fn discover_cooler_usb_devices() -> Result<Vec<UsbDeviceInfo>, TransportError> {
    tokio::task::spawn_blocking(move || {
        let registry = DriverRegistry::default();
        let paths = enumerate_hid_interfaces()?;
        let mut by_key: std::collections::HashMap<(u16, u16, String), UsbDeviceInfo> =
            std::collections::HashMap::new();

        for p in paths {
            let Some(dev) = probe_hid_cooler_candidate(&p, &registry) else {
                continue;
            };
            let key = (
                dev.vid,
                dev.pid,
                dev.serial_number
                    .clone()
                    .or_else(|| dev.product_name.clone())
                    .unwrap_or_default(),
            );
            let score = |d: &UsbDeviceInfo| {
                let both_io = if d.input_report_len > 0 && d.output_report_len > 0 {
                    2u8
                } else {
                    0u8
                };
                let matched = if registry.match_usb(d).is_some() {
                    4u8
                } else {
                    0u8
                };
                matched + both_io
            };
            match by_key.get(&key) {
                Some(prev) if score(prev) >= score(&dev) => {}
                _ => {
                    by_key.insert(key, dev);
                }
            }
        }

        let mut found: Vec<UsbDeviceInfo> = by_key.into_values().collect();
        found.sort_by(|a, b| {
            let a_sup = registry.match_usb(a).is_some();
            let b_sup = registry.match_usb(b).is_some();
            b_sup
                .cmp(&a_sup)
                .then_with(|| (a.vid, a.pid).cmp(&(b.vid, b.pid)))
        });
        Ok(found)
    })
    .await?
}

/// Active native Win32 USB HID Interrupt transport handle for BRB02 / BRB03 coolers.
pub struct Win32UsbHidTransport {
    info: TransportInfo,
    handle: Arc<OwnedHandle>,
    output_report_len: usize,
    write_lock: Arc<Mutex<()>>,
    stop_event: Arc<OwnedHandle>,
    reader_thread: Option<JoinHandle<()>>,
    raw_rx: Option<mpsc::UnboundedReceiver<RawPacket>>,
}

impl Win32UsbHidTransport {
    fn open_from_path(path: String) -> Result<Self, TransportError> {
        let wide = to_wide_null(&path);
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
            .map_err(|e| TransportError::Usb(format!("CreateFileW({path}) failed: {e}")))?
        };
        let handle = Arc::new(OwnedHandle(handle));

        let mut attrs = HIDD_ATTRIBUTES {
            Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        let got_attrs = unsafe { HidD_GetAttributes(handle.raw(), &mut attrs).as_bool() };
        if !got_attrs {
            return Err(TransportError::Usb(format!(
                "HidD_GetAttributes failed for {path}"
            )));
        }

        let caps = query_hid_caps(handle.raw());
        let (usage_page, input_report_len, output_report_len) = match caps {
            Some(c) => (
                c.UsagePage,
                if c.InputReportByteLength > 0 {
                    c.InputReportByteLength as usize
                } else {
                    DEFAULT_HID_REPORT_LEN
                },
                if c.OutputReportByteLength > 0 {
                    c.OutputReportByteLength as usize
                } else {
                    DEFAULT_HID_REPORT_LEN
                },
            ),
            None => (0, DEFAULT_HID_REPORT_LEN, DEFAULT_HID_REPORT_LEN),
        };

        let (manufacturer, product_name, serial_number) = query_hid_strings(handle.raw());
        let probe_info = UsbDeviceInfo {
            path: path.clone(),
            vid: attrs.VendorID,
            pid: attrs.ProductID,
            usage_page,
            usage: caps.map(|c| c.Usage).unwrap_or(0),
            input_report_len,
            output_report_len,
            manufacturer,
            product_name: product_name.clone(),
            serial_number,
            model: CoolerModel::from_usb_pid(attrs.ProductID),
        };
        let registry = DriverRegistry::default();
        let (driver_id, brand, model) = match registry.match_usb(&probe_info) {
            Some((desc, matched_model, _)) => {
                (Some(desc.id), Some(desc.brand), matched_model)
            }
            None => {
                let mut m = probe_info.model;
                if m == CoolerModel::Unknown {
                    if let Some(ref name) = product_name {
                        m = CoolerModel::from_name(name);
                    }
                }
                let inferred = registry.infer_brand_from_text(&format!(
                    "{} {}",
                    probe_info.manufacturer.as_deref().unwrap_or(""),
                    product_name.as_deref().unwrap_or("")
                ));
                (None, if inferred == "Unknown" { None } else { Some(inferred) }, m)
            }
        };
        let device_name = product_name
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| model.display_name().to_string());

        let stop_ev = unsafe {
            CreateEventW(None, true, false, PCWSTR::null())
                .map_err(|e| TransportError::Usb(format!("CreateEventW(stop) failed: {e}")))?
        };
        let stop_event = Arc::new(OwnedHandle(stop_ev));

        let (tx_chan, rx_chan) = mpsc::unbounded_channel::<RawPacket>();
        let reader_handle = Arc::clone(&handle);
        let reader_stop = Arc::clone(&stop_event);

        let reader_thread = thread::Builder::new()
            .name("bs-usb-hid-rx".into())
            .spawn(move || {
                let io_ev = match unsafe { CreateEventW(None, true, false, PCWSTR::null()) } {
                    Ok(ev) => OwnedHandle(ev),
                    Err(e) => {
                        warn!("failed to create USB HID reader event: {e}");
                        return;
                    }
                };

                let mut buf = vec![0u8; input_report_len];
                loop {
                    let mut overlapped = OVERLAPPED {
                        hEvent: io_ev.raw(),
                        ..Default::default()
                    };
                    unsafe {
                        let _ = ResetEvent(io_ev.raw());
                    }

                    let mut bytes_read = 0u32;
                    let read_res = unsafe {
                        ReadFile(
                            reader_handle.raw(),
                            Some(buf.as_mut_slice()),
                            Some(&mut bytes_read),
                            Some(&mut overlapped),
                        )
                    };

                    let final_len = match read_res {
                        Ok(()) => bytes_read as usize,
                        Err(e) => {
                            let err = unsafe { GetLastError() };
                            if err != ERROR_IO_PENDING {
                                if err != ERROR_OPERATION_ABORTED {
                                    warn!(err = %e, code = err.0, "USB HID ReadFile failed");
                                }
                                break;
                            }

                            let handles = [io_ev.raw(), reader_stop.raw()];
                            let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                            if wait == WAIT_OBJECT_0 {
                                let mut transferred = 0u32;
                                if unsafe {
                                    GetOverlappedResult(
                                        reader_handle.raw(),
                                        &overlapped,
                                        &mut transferred,
                                        false,
                                    )
                                }
                                .is_err()
                                {
                                    let ov_err = unsafe { GetLastError() };
                                    if ov_err != ERROR_OPERATION_ABORTED {
                                        warn!(code = ov_err.0, "USB HID GetOverlappedResult failed");
                                    }
                                    break;
                                }
                                transferred as usize
                            } else if wait == WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
                                unsafe {
                                    let _ = CancelIoEx(reader_handle.raw(), Some(&overlapped));
                                    let mut transferred = 0u32;
                                    let _ = GetOverlappedResult(
                                        reader_handle.raw(),
                                        &overlapped,
                                        &mut transferred,
                                        true,
                                    );
                                }
                                break;
                            } else {
                                unsafe {
                                    let _ = CancelIoEx(reader_handle.raw(), Some(&overlapped));
                                    let mut transferred = 0u32;
                                    let _ = GetOverlappedResult(
                                        reader_handle.raw(),
                                        &overlapped,
                                        &mut transferred,
                                        true,
                                    );
                                }
                                warn!(wait = wait.0, "USB HID reader WaitForMultipleObjects failed");
                                break;
                            }
                        }
                    };

                    if final_len > 0 {
                        let unpacked = unpack_hid_input_report(&buf[..final_len], input_report_len);
                        if !unpacked.is_empty() && tx_chan.send(RawPacket { bytes: unpacked }).is_err()
                        {
                            break;
                        }
                    }
                }
                debug!("USB HID reader thread exited");
            })
            .map_err(|e| TransportError::Usb(format!("failed to spawn USB reader thread: {e}")))?;

        let info = TransportInfo {
            device_name,
            device_id: path,
            kind: TransportKind::Usb,
            model,
            driver_id,
            brand,
            service_uuid: format!("HID UP:0x{usage_page:04X}"),
            tx_char_uuid: format!("OUT {output_report_len}B (Report ID 0x00)"),
            tx_write_option: "InterruptOut".to_string(),
            rx_char_uuid: format!("IN {input_report_len}B (Report ID 0x00)"),
            rx_cccd_mode: "InterruptIn".to_string(),
            characteristics: Vec::new(),
            usb_vid: Some(attrs.VendorID),
            usb_pid: Some(attrs.ProductID),
            usb_usage_page: Some(usage_page),
        };

        info!(
            device = %info.device_name,
            vid = %format!("0x{:04X}", attrs.VendorID),
            pid = %format!("0x{:04X}", attrs.ProductID),
            usage_page = %format!("0x{usage_page:04X}"),
            in_len = input_report_len,
            out_len = output_report_len,
            "opened USB HID cooler transport"
        );

        Ok(Self {
            info,
            handle,
            output_report_len,
            write_lock: Arc::new(Mutex::new(())),
            stop_event,
            reader_thread: Some(reader_thread),
            raw_rx: Some(rx_chan),
        })
    }

    pub async fn connect_by_path(path: String) -> Result<Self, TransportError> {
        tokio::task::spawn_blocking(move || Self::open_from_path(path)).await?
    }

    pub async fn connect_first(preferred_model: Option<CoolerModel>) -> Result<Self, TransportError> {
        let devices = discover_usb_coolers(false).await?;
        if devices.is_empty() {
            return Err(TransportError::DeviceNotFound(
                "Black Shark USB cooler (VID 0xE2B7, PID 0x7001/0x7002)".into(),
            ));
        }

        let target = if let Some(pref) = preferred_model {
            devices
                .iter()
                .find(|d| d.model == pref)
                .or_else(|| devices.first())
        } else {
            devices.first()
        }
        .ok_or_else(|| TransportError::DeviceNotFound("Black Shark USB cooler".into()))?;

        Self::connect_by_path(target.path.clone()).await
    }
}

impl CoolerTransport for Win32UsbHidTransport {
    fn info(&self) -> &TransportInfo {
        &self.info
    }

    async fn send_raw(&self, data: Vec<u8>) -> Result<(), TransportError> {
        let reports = pack_hid_output_reports(&data, self.output_report_len);
        if reports.is_empty() {
            return Ok(());
        }
        let handle = Arc::clone(&self.handle);
        let write_lock = Arc::clone(&self.write_lock);
        tokio::task::spawn_blocking(move || {
            let _guard = write_lock
                .lock()
                .map_err(|_| TransportError::Usb("write mutex poisoned".into()))?;

            let ev = unsafe {
                CreateEventW(None, true, false, PCWSTR::null())
                    .map_err(|e| TransportError::Usb(format!("CreateEventW(write) failed: {e}")))?
            };
            let ev = OwnedHandle(ev);

            for report in reports {
                let mut overlapped = OVERLAPPED {
                    hEvent: ev.raw(),
                    ..Default::default()
                };
                unsafe {
                    let _ = ResetEvent(ev.raw());
                }
                let mut written = 0u32;
                let res = unsafe {
                    WriteFile(
                        handle.raw(),
                        Some(report.as_slice()),
                        Some(&mut written),
                        Some(&mut overlapped),
                    )
                };
                if let Err(e) = res {
                    let err = unsafe { GetLastError() };
                    if err != ERROR_IO_PENDING {
                        return Err(TransportError::Usb(format!(
                            "USB HID WriteFile failed (code={}): {e}",
                            err.0
                        )));
                    }
                    let wait = unsafe { WaitForSingleObject(ev.raw(), WRITE_TIMEOUT_MS) };
                    if wait != WAIT_OBJECT_0 {
                        unsafe {
                            let _ = CancelIoEx(handle.raw(), Some(&overlapped));
                            let mut transferred = 0u32;
                            let _ = GetOverlappedResult(
                                handle.raw(),
                                &overlapped,
                                &mut transferred,
                                true,
                            );
                        }
                        return Err(TransportError::Usb(format!(
                            "USB HID WriteFile timed out or failed (wait={})",
                            wait.0
                        )));
                    }
                    let mut transferred = 0u32;
                    unsafe {
                        GetOverlappedResult(handle.raw(), &overlapped, &mut transferred, false)
                            .map_err(|ov_e| {
                                TransportError::Usb(format!(
                                    "USB HID WriteFile GetOverlappedResult failed: {ov_e}"
                                ))
                            })?;
                    }
                }
            }
            Ok(())
        })
        .await?
    }

    fn take_raw_rx(&mut self) -> Option<mpsc::UnboundedReceiver<RawPacket>> {
        self.raw_rx.take()
    }
}

impl Drop for Win32UsbHidTransport {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.stop_event.raw());
            let _ = CancelIoEx(self.handle.raw(), None);
        }
        if let Some(th) = self.reader_thread.take() {
            let _ = th.join();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsbHotplugEvent {
    Arrived(String),
    Removed(String),
}

struct HotplugCtx {
    tx: mpsc::UnboundedSender<UsbHotplugEvent>,
}

unsafe extern "system" fn cm_notify_callback(
    _hnotify: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    event_data: *const CM_NOTIFY_EVENT_DATA,
    _event_data_size: u32,
) -> u32 {
    if context.is_null() || event_data.is_null() {
        return 0;
    }
    let ctx = &*(context as *const HotplugCtx);
    let sym_ptr = ptr::addr_of!((*event_data).u.DeviceInterface.SymbolicLink) as *const u16;
    if sym_ptr.is_null() {
        return 0;
    }
    let Ok(sym) = PWSTR(sym_ptr as *mut u16).to_string() else {
        return 0;
    };
    if !sym.to_ascii_uppercase().contains("VID_E2B7") {
        return 0;
    }
    if action == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL {
        let _ = ctx.tx.send(UsbHotplugEvent::Arrived(sym));
    } else if action == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL {
        let _ = ctx.tx.send(UsbHotplugEvent::Removed(sym));
    }
    0
}

/// Native Win32 `CM_Register_Notification` watcher for Black Shark USB HID (`VID_E2B7`) hotplug.
pub struct UsbHotplugWatcher {
    hnotify: HCMNOTIFICATION,
    ctx_ptr: *mut HotplugCtx,
}

unsafe impl Send for UsbHotplugWatcher {}
unsafe impl Sync for UsbHotplugWatcher {}

impl UsbHotplugWatcher {
    pub fn start() -> Result<(Self, mpsc::UnboundedReceiver<UsbHotplugEvent>), TransportError> {
        let (tx, rx) = mpsc::unbounded_channel();
        let ctx_ptr = Box::into_raw(Box::new(HotplugCtx { tx }));
        let hid_guid = unsafe { HidD_GetHidGuid() };
        let filter = CM_NOTIFY_FILTER {
            cbSize: std::mem::size_of::<CM_NOTIFY_FILTER>() as u32,
            Flags: 0,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            Reserved: 0,
            u: CM_NOTIFY_FILTER_0 {
                DeviceInterface: CM_NOTIFY_FILTER_0_2 {
                    ClassGuid: hid_guid,
                },
            },
        };
        let mut hnotify = HCMNOTIFICATION::default();
        let cr = unsafe {
            CM_Register_Notification(
                &filter,
                Some(ctx_ptr as *const c_void),
                Some(cm_notify_callback),
                &mut hnotify,
            )
        };
        if cr != CR_SUCCESS {
            unsafe {
                drop(Box::from_raw(ctx_ptr));
            }
            return Err(TransportError::Usb(format!(
                "CM_Register_Notification failed (CONFIGRET={})",
                cr.0
            )));
        }
        info!("USB HID hotplug watcher registered (VID_E2B7)");
        Ok((Self { hnotify, ctx_ptr }, rx))
    }
}

impl Drop for UsbHotplugWatcher {
    fn drop(&mut self) {
        unsafe {
            // Unregister first so Windows guarantees no in-flight callbacks remain before freeing ctx.
            let _ = CM_Unregister_Notification(self.hnotify);
            if !self.ctx_ptr.is_null() {
                drop(Box::from_raw(self.ctx_ptr));
                self.ctx_ptr = ptr::null_mut();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bs_protocol::{Frame, FrameDecoder, Request, Response};

    #[test]
    fn pack_and_unpack_single_65b_report() {
        let req = Request::GetFirmwareVersion.encode().unwrap();
        assert_eq!(req, vec![0xA5, 0x04, 0x01, 0xAA]);

        let reports = pack_hid_output_reports(&req, 65);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].len(), 65);
        assert_eq!(reports[0][0], 0x00); // Report ID 0
        assert_eq!(&reports[0][1..5], &[0xA5, 0x04, 0x01, 0xAA]);
        assert!(reports[0][5..].iter().all(|&b| b == 0));

        let unpacked = unpack_hid_input_report(&reports[0], 65);
        assert_eq!(unpacked.len(), 64);
        assert_eq!(&unpacked[..4], &[0xA5, 0x04, 0x01, 0xAA]);
    }

    #[test]
    fn pack_multi_chunk_payload() {
        let data: Vec<u8> = (0..130u8).collect();
        let reports = pack_hid_output_reports(&data, 65);
        assert_eq!(reports.len(), 3);
        assert_eq!(reports[0][0], 0x00);
        assert_eq!(&reports[0][1..65], &data[0..64]);
        assert_eq!(reports[1][0], 0x00);
        assert_eq!(&reports[1][1..65], &data[64..128]);
        assert_eq!(reports[2][0], 0x00);
        assert_eq!(&reports[2][1..3], &data[128..130]);
        assert!(reports[2][3..].iter().all(|&b| b == 0));
    }

    #[test]
    fn empty_input_and_fallback_report_len() {
        assert!(pack_hid_output_reports(&[], 65).is_empty());
        assert!(unpack_hid_input_report(&[], 65).is_empty());
        let reports = pack_hid_output_reports(&[0xA5, 0x04, 0x01, 0xAA], 0);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].len(), DEFAULT_HID_REPORT_LEN);
    }

    #[test]
    fn end_to_end_frame_decoder_on_padded_hid_reports() {
        let mut dec = FrameDecoder::new();

        // 1. Firmware version response packed in 65B HID report
        let fw_raw = [0xA5, 0x09, 0x01, 0x33, 0x2E, 0x30, 0x2E, 0x33, 0x6F];
        let mut r1 = vec![0u8; 65];
        r1[1..1 + fw_raw.len()].copy_from_slice(&fw_raw);
        let frames = dec.push(&unpack_hid_input_report(&r1, 65));
        assert_eq!(frames.len(), 1);
        assert_eq!(
            Response::from_frame(frames[0].clone()).unwrap(),
            Response::FirmwareVersion("3.0.3".into())
        );

        // 2. Heartbeat frame padded to 65B
        let hb_raw = [0xA5, 0x07, 0x06, 0x46, 0x05, 0x01, 0xFE];
        let mut r2 = vec![0u8; 65];
        r2[1..1 + hb_raw.len()].copy_from_slice(&hb_raw);
        let frames2 = dec.push(&unpack_hid_input_report(&r2, 65));
        assert_eq!(frames2.len(), 1);
        assert_eq!(
            Response::from_frame(frames2[0].clone()).unwrap(),
            Response::Heartbeat {
                rpm: 1350,
                status: Some(1),
            }
        );

        // 3. Cooling config response padded to 65B
        let cc_raw = [0xA5, 0x09, 0x25, 0x00, 0x00, 0x01, 0xB0, 0x04, 0x2B];
        let mut r3 = vec![0u8; 65];
        r3[1..1 + cc_raw.len()].copy_from_slice(&cc_raw);
        let frames3 = dec.push(&unpack_hid_input_report(&r3, 65));
        assert_eq!(frames3.len(), 1);
        let decoded = Response::from_frame(Frame::decode(&cc_raw).unwrap()).unwrap();
        assert_eq!(Response::from_frame(frames3[0].clone()).unwrap(), decoded);
        assert!(dec.take_dropped_bytes().is_empty());
    }
}
