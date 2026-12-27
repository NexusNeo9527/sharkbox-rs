use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::mpsc;
use tracing::{debug, info, warn};
use windows::core::{GUID, HSTRING};
use windows::Devices::Bluetooth::Advertisement::{
    BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher,
    BluetoothLEScanningMode,
};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristic, GattCharacteristicProperties,
    GattClientCharacteristicConfigurationDescriptorValue, GattCommunicationStatus,
    GattDeviceService, GattOpenStatus, GattSharingMode, GattValueChangedEventArgs, GattWriteOption,
};
use windows::Devices::Bluetooth::{
    BluetoothAddressType, BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice,
};
use windows::Devices::Enumeration::{DeviceAccessStatus, DeviceInformation};
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Storage::Streams::{DataReader, DataWriter};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use crate::{
    has_ae30_service, has_cooler_keyword, has_non_cooler_keyword, is_blocked_ble_service,
    is_cooler_candidate_ble, BleDeviceInfo, CharacteristicInfo, CoolerModel, CoolerTransport,
    DriverRegistry, RawPacket, TransportError, TransportInfo, TransportKind, CHAR_UUID_AE04,
    CHAR_UUID_AE10, SERVICE_UUID_AE30,
};

fn uuid_from_16bit(short: u16) -> GUID {
    GUID::from_values(
        short as u32,
        0x0000,
        0x1000,
        [0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB],
    )
}

fn service_uuid_ae30() -> GUID {
    uuid_from_16bit(0xAE30)
}

fn ensure_com_mta() {
    unsafe {
        // Ignore errors such as RPC_E_CHANGED_MODE if the thread is already initialized.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

pub fn format_guid(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7],
    )
}

fn describe_properties(props: GattCharacteristicProperties) -> Vec<String> {
    let flags = [
        (GattCharacteristicProperties::Broadcast, "Broadcast"),
        (GattCharacteristicProperties::Read, "Read"),
        (
            GattCharacteristicProperties::WriteWithoutResponse,
            "WriteWithoutResponse",
        ),
        (GattCharacteristicProperties::Write, "Write"),
        (GattCharacteristicProperties::Notify, "Notify"),
        (GattCharacteristicProperties::Indicate, "Indicate"),
        (
            GattCharacteristicProperties::AuthenticatedSignedWrites,
            "AuthenticatedSignedWrites",
        ),
        (
            GattCharacteristicProperties::ExtendedProperties,
            "ExtendedProperties",
        ),
        (
            GattCharacteristicProperties::ReliableWrites,
            "ReliableWrites",
        ),
        (
            GattCharacteristicProperties::WritableAuxiliaries,
            "WritableAuxiliaries",
        ),
    ];
    flags
        .into_iter()
        .filter_map(|(bit, name)| {
            if (props & bit).0 != 0 {
                Some(name.to_string())
            } else {
                None
            }
        })
        .collect()
}

fn is_blackshark_cooler(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    up.contains("BRB02") || up.contains("BRB03") || up.contains("BLACKSHARK")
}

fn parse_ble_address_from_id(id: &str) -> Option<u64> {
    let mac = id.rsplit('-').next()?;
    let hex: String = mac.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() == 12 {
        u64::from_str_radix(&hex, 16).ok()
    } else {
        None
    }
}

fn open_ble_device_by_addr(
    addr: u64,
    addr_type: Option<u8>,
) -> Result<BluetoothLEDevice, TransportError> {
    if let Some(t) = addr_type {
        let bt_type = match t {
            0 => BluetoothAddressType::Public,
            1 => BluetoothAddressType::Random,
            _ => BluetoothAddressType::Unspecified,
        };
        if let Ok(op) =
            BluetoothLEDevice::FromBluetoothAddressWithBluetoothAddressTypeAsync(addr, bt_type)
        {
            if let Ok(dev) = op.get() {
                return Ok(dev);
            }
        }
    }
    let dev = BluetoothLEDevice::FromBluetoothAddressAsync(addr)?.get()?;
    Ok(dev)
}

fn open_ble_device(device_id: &str) -> Result<BluetoothLEDevice, TransportError> {
    match BluetoothLEDevice::FromIdAsync(&HSTRING::from(device_id)).and_then(|op| op.get()) {
        Ok(dev) => Ok(dev),
        Err(e) => {
            if let Some(addr) = parse_ble_address_from_id(device_id) {
                info!(address = %format!("{addr:012X}"), err = %e, "FromIdAsync failed, retrying FromBluetoothAddressAsync");
                open_ble_device_by_addr(addr, None)
            } else {
                Err(TransportError::WinRt(e))
            }
        }
    }
}

fn query_cached_service_uuids(ble: &BluetoothLEDevice) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(op) = ble.GetGattServicesWithCacheModeAsync(BluetoothCacheMode::Cached) {
        if let Ok(res) = op.get() {
            if res.Status().ok() == Some(GattCommunicationStatus::Success) {
                if let Ok(list) = res.Services() {
                    for i in 0..list.Size().unwrap_or(0) {
                        if let Ok(svc) = list.GetAt(i) {
                            if let Ok(g) = svc.Uuid() {
                                let u = format_guid(&g).to_ascii_lowercase();
                                if !out.contains(&u) {
                                    out.push(u);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// Discovers paired BLE devices via Windows AQS selector (works even for
/// already-connected devices that are no longer advertising).
pub async fn discover_paired_devices(
    include_all: bool,
) -> Result<Vec<BleDeviceInfo>, TransportError> {
    tokio::task::spawn_blocking(move || {
        ensure_com_mta();
        let selector = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?;
        let devices = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.get()?;
        let count = devices.Size()?;
        let mut out = Vec::new();

        for i in 0..count {
            let dev_info = devices.GetAt(i)?;
            let name = dev_info.Name()?.to_string();
            let id = dev_info.Id()?.to_string();
            let is_paired = dev_info
                .Pairing()
                .and_then(|p| p.IsPaired())
                .unwrap_or(true);

            if !include_all {
                if has_non_cooler_keyword(&name) {
                    continue;
                }
                if !is_blackshark_cooler(&name) && !has_cooler_keyword(&name) {
                    continue;
                }
            }

            let (is_connected, bluetooth_address, service_uuids) = match open_ble_device(&id) {
                Ok(ble) => {
                    let conn = ble
                        .ConnectionStatus()
                        .ok()
                        .map(|s| s == BluetoothConnectionStatus::Connected);
                    let addr = ble
                        .BluetoothAddress()
                        .ok()
                        .or_else(|| parse_ble_address_from_id(&id));
                    let svcs = query_cached_service_uuids(&ble);
                    (conn, addr, svcs)
                }
                Err(_) => (None, parse_ble_address_from_id(&id), Vec::new()),
            };

            if !include_all
                && !is_blackshark_cooler(&name)
                && !(has_ae30_service(&service_uuids) && has_cooler_keyword(&name))
                && service_uuids.iter().any(|u| is_blocked_ble_service(u))
            {
                continue;
            }

            out.push(BleDeviceInfo {
                id,
                name,
                is_paired,
                is_connected,
                bluetooth_address,
                address_type: None,
                rssi: None,
                service_uuids,
            });
        }
        Ok(out)
    })
    .await?
}

/// Best-effort lookup of cached GATT service UUIDs for a BLE address.
pub async fn probe_ble_services_by_addr(addr: u64, addr_type: Option<u8>) -> Vec<String> {
    tokio::task::spawn_blocking(move || {
        ensure_com_mta();
        open_ble_device_by_addr(addr, addr_type)
            .map(|ble| query_cached_service_uuids(&ble))
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}

#[derive(Default)]
struct AdvEntry {
    name: String,
    addr_type: Option<u8>,
    rssi: Option<i16>,
    service_uuids: Vec<String>,
}

/// Actively scans BLE advertisements for `scan_secs` seconds and merges scan
/// response packets by Bluetooth address.
pub async fn scan_advertisements(
    scan_secs: u64,
    include_all: bool,
) -> Result<Vec<BleDeviceInfo>, TransportError> {
    tokio::task::spawn_blocking(move || {
        ensure_com_mta();
        let watcher = BluetoothLEAdvertisementWatcher::new()?;
        watcher.SetScanningMode(BluetoothLEScanningMode::Active)?;

        let seen: Arc<Mutex<HashMap<u64, AdvEntry>>> = Arc::new(Mutex::new(HashMap::new()));
        let seen_cb = Arc::clone(&seen);

        let handler = TypedEventHandler::<
            BluetoothLEAdvertisementWatcher,
            BluetoothLEAdvertisementReceivedEventArgs,
        >::new(move |_sender, args| {
            if let Some(args) = args {
                let addr = args.BluetoothAddress()?;
                let addr_type = args.BluetoothAddressType().ok().map(|t| t.0 as u8);
                let rssi = args.RawSignalStrengthInDBm().ok();
                let adv = args.Advertisement()?;
                let local_name = adv.LocalName().ok().map(|s| s.to_string()).unwrap_or_default();
                let mut found_uuids = Vec::new();
                if let Ok(uuids) = adv.ServiceUuids() {
                    let n = uuids.Size().unwrap_or(0);
                    for i in 0..n {
                        if let Ok(u) = uuids.GetAt(i) {
                            found_uuids.push(format_guid(&u).to_ascii_lowercase());
                        }
                    }
                }

                if let Ok(mut map) = seen_cb.lock() {
                    let entry = map.entry(addr).or_default();
                    if !local_name.is_empty() {
                        entry.name = local_name;
                    }
                    if addr_type.is_some() {
                        entry.addr_type = addr_type;
                    }
                    if rssi.is_some() {
                        entry.rssi = rssi;
                    }
                    for u in found_uuids {
                        if !entry.service_uuids.contains(&u) {
                            entry.service_uuids.push(u);
                        }
                    }
                }
            }
            Ok(())
        });

        let token = watcher.Received(&handler)?;
        watcher.Start()?;
        std::thread::sleep(Duration::from_secs(scan_secs));
        let _ = watcher.Stop();
        let _ = watcher.RemoveReceived(token);

        let registry = DriverRegistry::default();
        let map = seen.lock().unwrap();
        let mut out: Vec<BleDeviceInfo> = map
            .iter()
            .filter_map(|(&addr, e)| {
                let info = BleDeviceInfo {
                    id: format!("addr:{addr:012X}"),
                    name: if e.name.is_empty() {
                        "<unnamed>".to_string()
                    } else {
                        e.name.clone()
                    },
                    is_paired: false,
                    is_connected: None,
                    bluetooth_address: Some(addr),
                    address_type: e.addr_type,
                    rssi: e.rssi,
                    service_uuids: e.service_uuids.clone(),
                };
                if include_all
                    || registry.match_ble(&info).is_some()
                    || is_cooler_candidate_ble(&info.name, &info.service_uuids)
                {
                    Some(info)
                } else {
                    None
                }
            })
            .collect();
        out.sort_by(|a, b| b.rssi.cmp(&a.rssi));
        Ok(out)
    })
    .await?
}

fn probe_characteristics_inner(
    service: &GattDeviceService,
) -> Result<Vec<GattCharacteristic>, TransportError> {
    if let Ok(op) = service.RequestAccessAsync() {
        if let Ok(access) = op.get() {
            info!(access = ?access, "GATT RequestAccessAsync result");
            if access == DeviceAccessStatus::DeniedByUser
                || access == DeviceAccessStatus::DeniedBySystem
            {
                return Err(TransportError::GattStatus(format!(
                    "RequestAccessAsync -> {access:?}"
                )));
            }
        }
    }

    if let Ok(op) = service.OpenAsync(GattSharingMode::SharedReadAndWrite) {
        match op.get() {
            Ok(open_status) => {
                info!(open_status = ?open_status, "GATT OpenAsync(SharedReadAndWrite) result");
                if open_status != GattOpenStatus::Success
                    && open_status != GattOpenStatus::AlreadyOpened
                {
                    warn!(?open_status, "OpenAsync did not return Success");
                }
            }
            Err(e) => warn!("OpenAsync error: {e}"),
        }
    }

    let res = service.GetCharacteristicsAsync()?.get()?;
    let cached_status = res.Status()?;
    if cached_status == GattCommunicationStatus::Success {
        let list = res.Characteristics()?;
        if list.Size()? > 0 {
            let mut v = Vec::new();
            for i in 0..list.Size()? {
                v.push(list.GetAt(i)?);
            }
            return Ok(v);
        }
    }
    debug!("cached GetCharacteristics status={cached_status:?}, retrying uncached");
    let res2 = service
        .GetCharacteristicsWithCacheModeAsync(BluetoothCacheMode::Uncached)?
        .get()?;
    let uncached_status = res2.Status()?;
    if uncached_status == GattCommunicationStatus::Success {
        let list = res2.Characteristics()?;
        let mut v = Vec::new();
        for i in 0..list.Size()? {
            v.push(list.GetAt(i)?);
        }
        return Ok(v);
    }

    // Fallback: query known characteristic UUIDs directly
    let mut found = Vec::new();
    for short in [0xAE04u16, 0xAE10u16] {
        let u = uuid_from_16bit(short);
        match service
            .GetCharacteristicsForUuidWithCacheModeAsync(u, BluetoothCacheMode::Cached)
            .and_then(|op| op.get())
        {
            Ok(r) => {
                let st = r.Status().ok();
                info!(char_uuid = %format!("{short:04X}"), status = ?st, "GetCharacteristicsForUuid(Cached)");
                if st == Some(GattCommunicationStatus::Success) {
                    if let Ok(list) = r.Characteristics() {
                        for i in 0..list.Size().unwrap_or(0) {
                            if let Ok(c) = list.GetAt(i) {
                                found.push(c);
                            }
                        }
                    }
                }
            }
            Err(e) => warn!(char_uuid = %format!("{short:04X}"), "GetCharacteristicsForUuid error: {e}"),
        }
    }
    if !found.is_empty() {
        return Ok(found);
    }

    Err(TransportError::GattStatus(format!(
        "GetCharacteristics cached={cached_status:?}, uncached={uncached_status:?}"
    )))
}

fn collect_char_infos(device: &BluetoothLEDevice) -> Result<Vec<CharacteristicInfo>, TransportError> {
    let service = get_ae30_service(device)?;
    let chars = probe_characteristics_inner(&service)?;
    let mut out = Vec::new();
    for ch in chars {
        let uuid = format_guid(&ch.Uuid()?);
        let props = ch.CharacteristicProperties()?;
        out.push(CharacteristicInfo {
            uuid,
            properties: describe_properties(props),
            raw_flags: props.0,
        });
    }
    Ok(out)
}

/// Probes GATT service `0000AE30-...` by device ID without subscribing.
pub async fn probe_service_characteristics(
    device_id: String,
) -> Result<Vec<CharacteristicInfo>, TransportError> {
    tokio::task::spawn_blocking(move || {
        ensure_com_mta();
        let device = open_ble_device(&device_id)?;
        collect_char_infos(&device)
    })
    .await?
}

/// Probes GATT service `0000AE30-...` by Bluetooth address without subscribing.
pub async fn probe_service_characteristics_by_addr(
    addr: u64,
    addr_type: Option<u8>,
) -> Result<Vec<CharacteristicInfo>, TransportError> {
    tokio::task::spawn_blocking(move || {
        ensure_com_mta();
        let device = open_ble_device_by_addr(addr, addr_type)?;
        collect_char_infos(&device)
    })
    .await?
}

fn get_ae30_service(device: &BluetoothLEDevice) -> Result<GattDeviceService, TransportError> {
    let target = service_uuid_ae30();
    let res = device.GetGattServicesForUuidAsync(target)?.get()?;
    let services =
        if res.Status()? == GattCommunicationStatus::Success && res.Services()?.Size()? > 0 {
            res.Services()?
        } else {
            debug!(
                "cached GATT lookup empty or failed ({:?}), retrying uncached",
                res.Status()?
            );
            let res2 = device
                .GetGattServicesForUuidWithCacheModeAsync(target, BluetoothCacheMode::Uncached)?
                .get()?;
            if res2.Status()? != GattCommunicationStatus::Success {
                return Err(TransportError::GattStatus(format!(
                    "GetGattServicesForUuid(AE30) -> {:?}",
                    res2.Status()?
                )));
            }
            res2.Services()?
        };

    if services.Size()? == 0 {
        return Err(TransportError::ServiceNotFound(
            SERVICE_UUID_AE30.to_string(),
        ));
    }
    Ok(services.GetAt(0)?)
}

/// Active WinRT BLE GATT transport handle.
/// Keeps the device, service, characteristics, and event token alive so Windows
/// continues delivering `ValueChanged` notifications.
pub struct WinRtBleTransport {
    info: TransportInfo,
    _device: BluetoothLEDevice,
    _service: GattDeviceService,
    tx_char: GattCharacteristic,
    tx_write_option: GattWriteOption,
    rx_char: GattCharacteristic,
    rx_token: EventRegistrationToken,
    raw_rx: Option<mpsc::UnboundedReceiver<RawPacket>>,
}

impl WinRtBleTransport {
    fn connect_from_device(device: BluetoothLEDevice) -> Result<Self, TransportError> {
        let device_name = device.Name()?.to_string();
        let device_id = device.DeviceId()?.to_string();
        let conn_status = device.ConnectionStatus().ok();
        info!(device_name = %device_name, device_id = %device_id, status = ?conn_status, "opening BLE device");

        let service = get_ae30_service(&device)?;
        let chars = probe_characteristics_inner(&service)?;

        let mut char_infos = Vec::new();
        let mut tx_candidate: Option<(GattCharacteristic, GattWriteOption, &'static str, String)> =
            None;
        let mut rx_candidate: Option<(
            GattCharacteristic,
            GattClientCharacteristicConfigurationDescriptorValue,
            &'static str,
            String,
        )> = None;

        for ch in chars {
            let uuid = format_guid(&ch.Uuid()?);
            let props = ch.CharacteristicProperties()?;
            let prop_names = describe_properties(props);
            info!(uuid = %uuid, properties = ?prop_names, "discovered GATT characteristic");
            char_infos.push(CharacteristicInfo {
                uuid: uuid.clone(),
                properties: prop_names,
                raw_flags: props.0,
            });

            let can_write_wo =
                (props & GattCharacteristicProperties::WriteWithoutResponse).0 != 0;
            let can_write = (props & GattCharacteristicProperties::Write).0 != 0;
            let is_preferred_tx = uuid.eq_ignore_ascii_case(CHAR_UUID_AE10);
            if (is_preferred_tx || tx_candidate.is_none()) && (can_write_wo || can_write) {
                let (opt, opt_name) = if can_write && is_preferred_tx {
                    (GattWriteOption::WriteWithResponse, "WriteWithResponse")
                } else if can_write_wo {
                    (GattWriteOption::WriteWithoutResponse, "WriteWithoutResponse")
                } else {
                    (GattWriteOption::WriteWithResponse, "WriteWithResponse")
                };
                tx_candidate = Some((ch.clone(), opt, opt_name, uuid.clone()));
            }

            let can_notify = (props & GattCharacteristicProperties::Notify).0 != 0;
            let can_indicate = (props & GattCharacteristicProperties::Indicate).0 != 0;
            let is_preferred_rx = uuid.eq_ignore_ascii_case(CHAR_UUID_AE04);
            if (is_preferred_rx || rx_candidate.is_none()) && (can_notify || can_indicate) {
                let (cccd, mode_name) = if can_notify {
                    (
                        GattClientCharacteristicConfigurationDescriptorValue::Notify,
                        "Notify",
                    )
                } else {
                    (
                        GattClientCharacteristicConfigurationDescriptorValue::Indicate,
                        "Indicate",
                    )
                };
                rx_candidate = Some((ch.clone(), cccd, mode_name, uuid));
            }
        }

        let (tx_char, tx_write_option, tx_write_opt_name, tx_char_uuid) = tx_candidate
            .ok_or_else(|| {
                TransportError::CharacteristicNotFound("writable TX characteristic".into())
            })?;
        let (rx_char, rx_cccd, rx_cccd_name, rx_char_uuid) = rx_candidate.ok_or_else(|| {
            TransportError::CharacteristicNotFound("notifiable RX characteristic".into())
        })?;

        let (tx_chan, rx_chan) = mpsc::unbounded_channel::<RawPacket>();
        let handler = TypedEventHandler::<GattCharacteristic, GattValueChangedEventArgs>::new(
            move |_sender, args| {
                if let Some(args) = args {
                    let buffer = args.CharacteristicValue()?;
                    let reader = DataReader::FromBuffer(&buffer)?;
                    let len = reader.UnconsumedBufferLength()? as usize;
                    let mut bytes = vec![0u8; len];
                    if len > 0 {
                        reader.ReadBytes(&mut bytes)?;
                    }
                    let _ = tx_chan.send(RawPacket { bytes });
                }
                Ok(())
            },
        );

        let rx_token = rx_char.ValueChanged(&handler)?;
        let status = rx_char
            .WriteClientCharacteristicConfigurationDescriptorAsync(rx_cccd)?
            .get()?;
        if status != GattCommunicationStatus::Success {
            let _ = rx_char.RemoveValueChanged(rx_token);
            return Err(TransportError::GattStatus(format!(
                "WriteCCCD({rx_cccd_name}) on {rx_char_uuid} -> {status:?}"
            )));
        }

        let registry = DriverRegistry::default();
        let probe_ble = BleDeviceInfo {
            id: device_id.clone(),
            name: device_name.clone(),
            is_paired: true,
            is_connected: Some(true),
            bluetooth_address: device.BluetoothAddress().ok().or_else(|| parse_ble_address_from_id(&device_id)),
            address_type: None,
            rssi: None,
            service_uuids: vec![SERVICE_UUID_AE30.to_string()],
        };
        let (driver_id, brand, model) = match registry.match_ble(&probe_ble) {
            Some((desc, matched_model, _)) => (Some(desc.id), Some(desc.brand), matched_model),
            None => {
                let m = CoolerModel::from_name(&device_name);
                let inferred = registry.infer_brand_from_text(&device_name);
                (None, if inferred == "Unknown" { None } else { Some(inferred) }, m)
            }
        };
        let info = TransportInfo {
            device_name,
            device_id,
            kind: TransportKind::Ble,
            model,
            driver_id,
            brand,
            service_uuid: SERVICE_UUID_AE30.to_string(),
            tx_char_uuid,
            tx_write_option: tx_write_opt_name.to_string(),
            rx_char_uuid,
            rx_cccd_mode: rx_cccd_name.to_string(),
            characteristics: char_infos,
            usb_vid: None,
            usb_pid: None,
            usb_usage_page: None,
        };

        Ok(Self {
            info,
            _device: device,
            _service: service,
            tx_char,
            tx_write_option,
            rx_char,
            rx_token,
            raw_rx: Some(rx_chan),
        })
    }

    pub async fn connect_by_id(device_id: String) -> Result<Self, TransportError> {
        tokio::task::spawn_blocking(move || {
            ensure_com_mta();
            let device = open_ble_device(&device_id)?;
            Self::connect_from_device(device)
        })
        .await?
    }

    pub async fn connect_by_address(
        addr: u64,
        addr_type: Option<u8>,
    ) -> Result<Self, TransportError> {
        tokio::task::spawn_blocking(move || {
            ensure_com_mta();
            let device = open_ble_device_by_addr(addr, addr_type)?;
            Self::connect_from_device(device)
        })
        .await?
    }

    pub async fn connect_first_cooler(
        preferred_model: Option<CoolerModel>,
    ) -> Result<Self, TransportError> {
        let registry = DriverRegistry::default();
        let rank_ble = |d: &BleDeviceInfo| -> Option<u8> {
            let (desc, m, _) = registry.match_ble(d)?;
            let pref_rank = match preferred_model {
                Some(pref) if m == pref => 0u8,
                Some(_) => 2u8,
                None => 0u8,
            };
            let drv_rank = if desc.id == "blackshark-a5" { 0u8 } else { 1u8 };
            Some(pref_rank + drv_rank)
        };

        // 1. Try any currently connected paired cooler matched by DriverRegistry first
        let paired = discover_paired_devices(false).await?;
        let mut connected_candidates: Vec<(u8, &BleDeviceInfo)> = paired
            .iter()
            .filter(|d| d.is_connected == Some(true))
            .filter_map(|d| rank_ble(d).map(|r| (r, d)))
            .collect();
        connected_candidates.sort_by_key(|(r, _)| *r);
        for (_, d) in connected_candidates {
            info!(name = %d.name, id = %d.id, "attempting connected paired cooler");
            if let Ok(t) = Self::connect_by_id(d.id.clone()).await {
                return Ok(t);
            }
        }

        // 2. Active BLE advertisement scan fallback
        info!("no live connected paired cooler, scanning BLE advertisements...");
        let advs = scan_advertisements(5, false).await?;
        let mut adv_candidates: Vec<(u8, &BleDeviceInfo)> = advs
            .iter()
            .filter_map(|d| rank_ble(d).map(|r| (r, d)))
            .collect();
        adv_candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.rssi.cmp(&a.1.rssi)));
        let target = adv_candidates
            .first()
            .map(|(_, d)| *d)
            .ok_or_else(|| {
                TransportError::DeviceNotFound("No supported BLE cooler found".into())
            })?;
        let addr = target
            .bluetooth_address
            .ok_or_else(|| TransportError::DeviceNotFound("cooler BLE address missing".into()))?;
        info!(name = %target.name, address = %format!("{addr:012X}"), addr_type = ?target.address_type, rssi = ?target.rssi, "connecting via advertisement match");
        Self::connect_by_address(addr, target.address_type).await
    }

    pub async fn connect_first_brb02() -> Result<Self, TransportError> {
        Self::connect_first_cooler(None).await
    }
}

impl CoolerTransport for WinRtBleTransport {
    fn info(&self) -> &TransportInfo {
        &self.info
    }

    async fn send_raw(&self, data: Vec<u8>) -> Result<(), TransportError> {
        let tx_char = self.tx_char.clone();
        let write_opt = self.tx_write_option;
        let fut = tokio::task::spawn_blocking(move || {
            ensure_com_mta();
            let writer = DataWriter::new()?;
            writer.WriteBytes(&data)?;
            let buffer = writer.DetachBuffer()?;
            let status = tx_char
                .WriteValueWithOptionAsync(&buffer, write_opt)?
                .get()?;
            if status != GattCommunicationStatus::Success {
                return Err(TransportError::GattStatus(format!(
                    "WriteValueWithOption({write_opt:?}) -> {status:?}"
                )));
            }
            Ok(())
        });
        tokio::time::timeout(Duration::from_secs(4), fut)
            .await
            .map_err(|_| TransportError::Timeout(0))??
    }

    fn take_raw_rx(&mut self) -> Option<mpsc::UnboundedReceiver<RawPacket>> {
        self.raw_rx.take()
    }
}

impl Drop for WinRtBleTransport {
    fn drop(&mut self) {
        if let Err(e) = self.rx_char.RemoveValueChanged(self.rx_token) {
            warn!("failed to remove GATT ValueChanged handler: {e}");
        }
        let _ = self._service.Close();
        let _ = self._device.Close();
    }
}
