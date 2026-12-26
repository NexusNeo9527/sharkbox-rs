use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bs_protocol::{
    build_screensaver_upload, CoolingConfig, DecorativeLightConfig, FrameDecoder, GearLightConfig,
    LcdShowItem, Request, Response, RgbEffectConfig, ScreensaverImageInfo, SystemInfoItem,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, Mutex, RwLock};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use crate::ble_winrt::{discover_paired_devices, scan_advertisements, WinRtBleTransport};
use crate::usb_hid::{discover_cooler_usb_devices, Win32UsbHidTransport};
use crate::{
    build_ble_fingerprint, build_usb_fingerprint, ActiveTransport, CoolerModel, CoolerTransport,
    DeviceCapabilities, DiscoveredCooler, DriverRegistry, GearPreset, TransportError,
    TransportInfo, TransportKind, TransportPreference,
};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSnapshot {
    pub connected: bool,
    #[serde(default)]
    pub model: CoolerModel,
    #[serde(default)]
    pub driver_id: Option<String>,
    #[serde(default)]
    pub brand: Option<String>,
    #[serde(default)]
    pub capabilities: DeviceCapabilities,
    #[serde(default)]
    pub firmware_gears: Option<Vec<GearPreset>>,
    #[serde(default)]
    pub transport_kind: Option<TransportKind>,
    pub firmware_version: Option<String>,
    pub current_rpm: Option<u16>,
    pub heartbeat_status: Option<u8>,
    pub last_heartbeat_ms: Option<i64>,
    pub cooling_config: Option<CoolingConfig>,
    pub cooling_source: Option<u8>,
    pub rgb_switch: Option<bool>,
    pub rgb_effect: Option<RgbEffectConfig>,
    #[serde(default)]
    pub decorative_light: Option<DecorativeLightConfig>,
    #[serde(default)]
    pub gear_light: Option<GearLightConfig>,
    pub lcd_switch: Option<bool>,
    pub transport: Option<TransportInfo>,
    pub last_error: Option<String>,
}

impl Default for DeviceSnapshot {
    fn default() -> Self {
        Self {
            connected: false,
            model: CoolerModel::Unknown,
            driver_id: None,
            brand: None,
            capabilities: DeviceCapabilities::default(),
            firmware_gears: None,
            transport_kind: None,
            firmware_version: None,
            current_rpm: None,
            heartbeat_status: None,
            last_heartbeat_ms: None,
            cooling_config: None,
            cooling_source: None,
            rgb_switch: None,
            rgb_effect: None,
            decorative_light: None,
            gear_light: None,
            lcd_switch: None,
            transport: None,
            last_error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum DeviceEvent {
    Response {
        cmd: u8,
        response: Response,
        raw_hex: String,
    },
    Disconnected {
        reason: String,
    },
}

/// High-level async BRB02 client wrapping `WinRtBleTransport`.
/// Serializes TX writes, runs a background RX frame decoder, caches device state,
/// and broadcasts incoming responses and heartbeats.
pub struct CoolerClient {
    transport: Arc<Mutex<ActiveTransport>>,
    state: Arc<RwLock<DeviceSnapshot>>,
    events_tx: broadcast::Sender<DeviceEvent>,
    rx_task: JoinHandle<()>,
}

/// Backward-compatible alias for [`CoolerClient`].
pub type Brb02Client = CoolerClient;

impl CoolerClient {
    pub async fn connect_first() -> Result<Self, TransportError> {
        let transport = WinRtBleTransport::connect_first_cooler(None).await?;
        Ok(Self::from_transport(transport))
    }

    pub async fn connect_usb_first() -> Result<Self, TransportError> {
        let transport = Win32UsbHidTransport::connect_first(None).await?;
        Ok(Self::from_active_transport(ActiveTransport::Usb(transport)))
    }

    pub async fn connect_usb_by_path(path: String) -> Result<Self, TransportError> {
        let transport = Win32UsbHidTransport::connect_by_path(path).await?;
        Ok(Self::from_active_transport(ActiveTransport::Usb(transport)))
    }

    pub async fn connect_auto(pref: TransportPreference) -> Result<Self, TransportError> {
        match pref {
            TransportPreference::UsbOnly => Self::connect_usb_first().await,
            TransportPreference::BleOnly => Self::connect_first().await,
            TransportPreference::Auto => match Self::connect_usb_first().await {
                Ok(c) => Ok(c),
                Err(usb_err) => {
                    debug!(err = %usb_err, "USB cooler not connected, falling back to BLE");
                    Self::connect_first().await
                }
            },
            TransportPreference::BleFirst => match Self::connect_first().await {
                Ok(c) => Ok(c),
                Err(ble_err) => {
                    debug!(err = %ble_err, "BLE cooler not connected, falling back to USB");
                    Self::connect_usb_first().await
                }
            },
        }
    }

    pub async fn connect_by_id(device_id: String) -> Result<Self, TransportError> {
        let transport = WinRtBleTransport::connect_by_id(device_id).await?;
        Ok(Self::from_transport(transport))
    }

    pub async fn connect_by_address(
        addr: u64,
        addr_type: Option<u8>,
    ) -> Result<Self, TransportError> {
        let transport = WinRtBleTransport::connect_by_address(addr, addr_type).await?;
        Ok(Self::from_transport(transport))
    }

    /// Connects to a device using its `DiscoveredCooler.id` key:
    /// `"usb:<path>"`, `"ble:id:<device_id>"`, or `"ble:addr:<hex12>:<type_or_none>"`.
    pub async fn connect_discovered(target_id: &str) -> Result<Self, TransportError> {
        if let Some(path) = target_id.strip_prefix("usb:") {
            Self::connect_usb_by_path(path.to_string()).await
        } else if let Some(dev_id) = target_id.strip_prefix("ble:id:") {
            Self::connect_by_id(dev_id.to_string()).await
        } else if let Some(rest) = target_id.strip_prefix("ble:addr:") {
            let mut parts = rest.splitn(2, ':');
            let addr_hex = parts
                .next()
                .ok_or_else(|| TransportError::DeviceNotFound(format!("invalid BLE target: {target_id}")))?;
            let addr = u64::from_str_radix(addr_hex, 16)
                .map_err(|_| TransportError::DeviceNotFound(format!("invalid BLE addr: {addr_hex}")))?;
            let addr_type = parts
                .next()
                .filter(|s| !s.is_empty() && *s != "none")
                .and_then(|s| s.parse::<u8>().ok());
            Self::connect_by_address(addr, addr_type).await
        } else {
            Err(TransportError::DeviceNotFound(format!(
                "unsupported device target id: {target_id}"
            )))
        }
    }

    /// Discovers coolers across USB HID and BLE (strictly filtering out mice,
    /// keyboards, headsets, gamepads, and audio/HID peripherals).
    pub async fn discover_coolers(scan_ble_secs: u64) -> Vec<DiscoveredCooler> {
        let (usb_res, paired_res, adv_res) = tokio::join!(
            discover_cooler_usb_devices(),
            discover_paired_devices(false),
            scan_advertisements(scan_ble_secs, false),
        );

        let registry = DriverRegistry::default();
        let mut results = Vec::new();

        if let Ok(usbs) = usb_res {
            for u in usbs {
                let name = u
                    .product_name
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| u.model.display_name().to_string());
                let (driver_id, brand, supported, model, caps) = match registry.match_usb(&u) {
                    Some((desc, m, c)) => (Some(desc.id), desc.brand, true, m, Some(c)),
                    None => {
                        let b = registry.infer_brand_from_text(&format!(
                            "{} {}",
                            u.manufacturer.as_deref().unwrap_or(""),
                            name
                        ));
                        (None, b, false, u.model, None)
                    }
                };
                let fingerprint_summary = build_usb_fingerprint(&u, &brand);
                results.push(DiscoveredCooler {
                    id: format!("usb:{}", u.path),
                    name,
                    brand,
                    driver_id,
                    supported,
                    model,
                    transport_kind: TransportKind::Usb,
                    connected: false,
                    rssi: None,
                    usb_vid: Some(u.vid),
                    usb_pid: Some(u.pid),
                    usb_usage_page: Some(u.usage_page),
                    manufacturer: u.manufacturer,
                    service_uuids: Vec::new(),
                    capabilities: caps,
                    fingerprint_summary,
                });
            }
        }

        // Merge paired + advertised BLE coolers by normalized Bluetooth address.
        let mut ble_map: std::collections::HashMap<String, crate::BleDeviceInfo> =
            std::collections::HashMap::new();
        let mut ble_order: Vec<String> = Vec::new();

        if let Ok(paired) = paired_res {
            for d in paired {
                let key = d
                    .bluetooth_address
                    .map(|a| format!("addr:{a:012X}"))
                    .unwrap_or_else(|| d.id.clone());
                if !ble_map.contains_key(&key) {
                    ble_order.push(key.clone());
                }
                ble_map.insert(key, d);
            }
        }

        if let Ok(advs) = adv_res {
            for d in advs {
                let key = d
                    .bluetooth_address
                    .map(|a| format!("addr:{a:012X}"))
                    .unwrap_or_else(|| d.id.clone());
                if let Some(existing) = ble_map.get_mut(&key) {
                    if existing.rssi.is_none() {
                        existing.rssi = d.rssi;
                    }
                    if existing.address_type.is_none() {
                        existing.address_type = d.address_type;
                    }
                    for u in d.service_uuids {
                        if !existing.service_uuids.contains(&u) {
                            existing.service_uuids.push(u);
                        }
                    }
                } else {
                    ble_order.push(key.clone());
                    ble_map.insert(key, d);
                }
            }
        }

        for key in ble_order {
            let Some(d) = ble_map.remove(&key) else {
                continue;
            };
            let target_id = if d.is_paired {
                format!("ble:id:{}", d.id)
            } else if let Some(addr) = d.bluetooth_address {
                let t = d
                    .address_type
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "none".into());
                format!("ble:addr:{addr:012X}:{t}")
            } else {
                format!("ble:id:{}", d.id)
            };

            let (driver_id, brand, supported, model, caps) = match registry.match_ble(&d) {
                Some((desc, m, c)) => (Some(desc.id), desc.brand, true, m, Some(c)),
                None => {
                    let b = registry.infer_brand_from_text(&d.name);
                    (None, b, false, CoolerModel::from_name(&d.name), None)
                }
            };
            let fingerprint_summary = build_ble_fingerprint(&d, &brand);
            results.push(DiscoveredCooler {
                id: target_id,
                name: d.name,
                brand,
                driver_id,
                supported,
                model,
                transport_kind: TransportKind::Ble,
                connected: d.is_connected.unwrap_or(false),
                rssi: d.rssi,
                usb_vid: None,
                usb_pid: None,
                usb_usage_page: None,
                manufacturer: None,
                service_uuids: d.service_uuids,
                capabilities: caps,
                fingerprint_summary,
            });
        }

        results.sort_by(|a, b| {
            b.supported
                .cmp(&a.supported)
                .then_with(|| {
                    let a_usb = a.transport_kind == TransportKind::Usb;
                    let b_usb = b.transport_kind == TransportKind::Usb;
                    b_usb.cmp(&a_usb)
                })
                .then_with(|| b.rssi.cmp(&a.rssi))
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        results
    }

    pub fn from_transport(transport: WinRtBleTransport) -> Self {
        Self::from_active_transport(ActiveTransport::Ble(transport))
    }

    pub fn from_active_transport(mut transport: ActiveTransport) -> Self {
        let info = transport.info().clone();
        let kind = info.kind;
        let model = info.model;
        let driver_id = info.driver_id.clone();
        let brand = info.brand.clone();
        let capabilities = DeviceCapabilities::for_brand_and_model(brand.as_deref(), model);
        let mut raw_rx = transport.take_raw_rx();
        let state = Arc::new(RwLock::new(DeviceSnapshot {
            connected: true,
            model,
            driver_id,
            brand,
            capabilities,
            firmware_gears: None,
            transport_kind: Some(kind),
            transport: Some(info),
            ..Default::default()
        }));
        let (events_tx, _) = broadcast::channel(128);

        let disconnect_msg = match kind {
            TransportKind::Usb => "USB HID stream closed",
            TransportKind::Ble => "BLE notification stream closed",
        };
        let state_bg = Arc::clone(&state);
        let events_bg = events_tx.clone();
        let rx_task = tokio::spawn(async move {
            let Some(mut rx) = raw_rx.take() else {
                return;
            };
            let mut decoder = FrameDecoder::new();
            while let Some(pkt) = rx.recv().await {
                let raw_hex = pkt
                    .bytes
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                let frames = decoder.push(&pkt.bytes);
                let dropped = decoder.take_dropped_bytes();
                if !dropped.is_empty() {
                    debug!(dropped = ?dropped, "decoder skipped non-frame bytes");
                }
                for frame in frames {
                    let cmd = frame.cmd;
                    match Response::from_frame(frame) {
                        Ok(resp) => {
                            {
                                let mut st = state_bg.write().await;
                                st.connected = true;
                                match &resp {
                                    Response::FirmwareVersion(v) => {
                                        st.firmware_version = Some(v.clone());
                                    }
                                    Response::Heartbeat { rpm, status } => {
                                        st.current_rpm = Some(*rpm);
                                        st.heartbeat_status = *status;
                                        st.last_heartbeat_ms = Some(now_ms());
                                    }
                                    Response::CoolingConfig(cfg) => {
                                        st.cooling_config = Some(cfg.clone());
                                    }
                                    Response::CoolingSource(src) => {
                                        st.cooling_source = Some(*src);
                                    }
                                    Response::RgbSwitch(on) => {
                                        st.rgb_switch = Some(*on);
                                    }
                                    Response::RgbEffect(eff) => {
                                        st.rgb_effect = Some(eff.clone());
                                    }
                                    Response::DecorativeLight(cfg) => {
                                        st.decorative_light = Some(cfg.clone());
                                    }
                                    Response::GearLight(cfg) => {
                                        st.gear_light = Some(cfg.clone());
                                    }
                                    Response::LcdSwitch(on) => {
                                        st.lcd_switch = Some(*on);
                                    }
                                    _ => {}
                                }
                            }
                            let _ = events_bg.send(DeviceEvent::Response {
                                cmd,
                                response: resp,
                                raw_hex: raw_hex.clone(),
                            });
                        }
                        Err(e) => {
                            warn!(cmd = %format!("0x{cmd:02X}"), ?model, err = %e, "failed to decode cooler response");
                        }
                    }
                }
            }
            {
                let mut st = state_bg.write().await;
                st.connected = false;
                st.last_error = Some(disconnect_msg.into());
            }
            let _ = events_bg.send(DeviceEvent::Disconnected {
                reason: disconnect_msg.into(),
            });
        });

        Self {
            transport: Arc::new(Mutex::new(transport)),
            state,
            events_tx,
            rx_task,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DeviceEvent> {
        self.events_tx.subscribe()
    }

    pub async fn snapshot_state(&self) -> DeviceSnapshot {
        self.state.read().await.clone()
    }

    pub async fn send_request(&self, req: &Request) -> Result<Vec<u8>, TransportError> {
        let bytes = req.encode()?;
        let guard = self.transport.lock().await;
        if let Err(e) = guard.send_raw(bytes.clone()).await {
            let mut st = self.state.write().await;
            st.last_error = Some(e.to_string());
            return Err(e);
        }
        Ok(bytes)
    }

    pub async fn send_and_expect(
        &self,
        req: &Request,
        expect_cmd: u8,
        timeout: Duration,
    ) -> Result<Response, TransportError> {
        let mut rx = self.subscribe();
        self.send_request(req).await?;
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Ok(DeviceEvent::Response { cmd, response, .. })) if cmd == expect_cmd => {
                    return Ok(response);
                }
                Ok(Ok(DeviceEvent::Disconnected { reason })) => {
                    return Err(TransportError::GattStatus(reason));
                }
                Ok(Ok(_)) => continue,
                Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
                Ok(Err(broadcast::error::RecvError::Closed)) => {
                    return Err(TransportError::ChannelClosed);
                }
                Err(_) => return Err(TransportError::Timeout(expect_cmd)),
            }
        }
    }

    pub async fn query_firmware_version(&self) -> Result<String, TransportError> {
        match self
            .send_and_expect(&Request::GetFirmwareVersion, 0x01, Duration::from_millis(1200))
            .await?
        {
            Response::FirmwareVersion(v) => Ok(v),
            other => Err(TransportError::GattStatus(format!("unexpected response: {other:?}"))),
        }
    }

    pub async fn query_cooling_config(&self) -> Result<CoolingConfig, TransportError> {
        match self
            .send_and_expect(&Request::GetCurCoolingConfig, 0x25, Duration::from_millis(1200))
            .await?
        {
            Response::CoolingConfig(cfg) => Ok(cfg),
            other => Err(TransportError::GattStatus(format!("unexpected response: {other:?}"))),
        }
    }

    pub async fn query_any_cooling_config(
        &self,
        is_smart: u8,
        gear: u8,
    ) -> Result<CoolingConfig, TransportError> {
        match self
            .send_and_expect(
                &Request::GetAnyCoolingConfig { is_smart, gear },
                0x26,
                Duration::from_millis(1000),
            )
            .await?
        {
            Response::CoolingConfig(cfg) => Ok(cfg),
            other => Err(TransportError::GattStatus(format!("unexpected response: {other:?}"))),
        }
    }

    pub async fn query_cooling_source(&self) -> Result<u8, TransportError> {
        match self
            .send_and_expect(&Request::GetCoolingSource, 0x23, Duration::from_millis(1000))
            .await?
        {
            Response::CoolingSource(src) => Ok(src),
            other => Err(TransportError::GattStatus(format!("unexpected response: {other:?}"))),
        }
    }

    pub async fn query_rgb_switch(&self) -> Result<bool, TransportError> {
        match self
            .send_and_expect(&Request::GetRgbLightingSwitch, 0x11, Duration::from_millis(1000))
            .await?
        {
            Response::RgbSwitch(on) => Ok(on),
            other => Err(TransportError::GattStatus(format!("unexpected response: {other:?}"))),
        }
    }

    pub async fn query_rgb_effect(&self) -> Result<RgbEffectConfig, TransportError> {
        match self
            .send_and_expect(
                &Request::GetCurRgbLightingEffects,
                0x13,
                Duration::from_millis(1000),
            )
            .await?
        {
            Response::RgbEffect(eff) => Ok(eff),
            other => Err(TransportError::GattStatus(format!("unexpected response: {other:?}"))),
        }
    }

    pub async fn query_lcd_switch(&self) -> Result<bool, TransportError> {
        match self
            .send_and_expect(&Request::GetLcdScreenSwitch, 0xC1, Duration::from_millis(1000))
            .await?
        {
            Response::LcdSwitch(on) => Ok(on),
            other => Err(TransportError::GattStatus(format!("unexpected response: {other:?}"))),
        }
    }

    pub async fn set_cooling_config(&self, cfg: CoolingConfig) -> Result<(), TransportError> {
        self.send_request(&Request::SetCoolingConfig(cfg.clone()))
            .await?;
        self.state.write().await.cooling_config = Some(cfg);
        Ok(())
    }

    pub async fn set_fan_switch(&self, on: bool) -> Result<(), TransportError> {
        self.send_request(&Request::SetFanSwitch(on)).await?;
        Ok(())
    }

    pub async fn set_cooling_source(&self, src: u8) -> Result<(), TransportError> {
        self.send_request(&Request::SetCoolingSource(src)).await?;
        self.state.write().await.cooling_source = Some(src);
        Ok(())
    }

    pub async fn set_rgb_switch(&self, on: bool) -> Result<(), TransportError> {
        self.send_request(&Request::SetRgbLightingSwitch(on)).await?;
        self.state.write().await.rgb_switch = Some(on);
        Ok(())
    }

    pub async fn set_rgb_effect(&self, cfg: RgbEffectConfig) -> Result<(), TransportError> {
        self.send_request(&Request::SetRgbLightingEffects(cfg.clone()))
            .await?;
        self.state.write().await.rgb_effect = Some(cfg);
        Ok(())
    }

    pub async fn set_lcd_switch(&self, on: bool) -> Result<(), TransportError> {
        self.send_request(&Request::SetLcdScreenSwitch(on)).await?;
        self.state.write().await.lcd_switch = Some(on);
        Ok(())
    }

    pub async fn set_lcd_show_pos(
        &self,
        flag: u8,
        items: Vec<LcdShowItem>,
    ) -> Result<(), TransportError> {
        self.send_request(&Request::SetLcdShowPos { flag, items })
            .await?;
        Ok(())
    }

    pub async fn query_cur_decorative_light(
        &self,
    ) -> Result<DecorativeLightConfig, TransportError> {
        match self
            .send_and_expect(
                &Request::GetCurDecorativeLight,
                0x29,
                Duration::from_millis(1000),
            )
            .await?
        {
            Response::DecorativeLight(cfg) => Ok(cfg),
            other => Err(TransportError::GattStatus(format!(
                "unexpected response: {other:?}"
            ))),
        }
    }

    pub async fn query_decorative_light(
        &self,
        zone: u8,
        mode: u8,
        sub_mode: u8,
    ) -> Result<DecorativeLightConfig, TransportError> {
        match self
            .send_and_expect(
                &Request::GetDecorativeLight {
                    zone,
                    mode,
                    sub_mode,
                },
                0x18,
                Duration::from_millis(1000),
            )
            .await?
        {
            Response::DecorativeLight(cfg) => Ok(cfg),
            other => Err(TransportError::GattStatus(format!(
                "unexpected response: {other:?}"
            ))),
        }
    }

    pub async fn set_decorative_light(
        &self,
        cfg: DecorativeLightConfig,
    ) -> Result<(), TransportError> {
        self.send_request(&Request::SetDecorativeLight(cfg.clone()))
            .await?;
        self.state.write().await.decorative_light = Some(cfg);
        Ok(())
    }

    pub async fn query_gear_light(
        &self,
        gear: u8,
        mode: u8,
    ) -> Result<GearLightConfig, TransportError> {
        match self
            .send_and_expect(
                &Request::GetGearLight { gear, mode },
                0x28,
                Duration::from_millis(1000),
            )
            .await?
        {
            Response::GearLight(cfg) => Ok(cfg),
            other => Err(TransportError::GattStatus(format!(
                "unexpected response: {other:?}"
            ))),
        }
    }

    pub async fn set_gear_light(&self, cfg: GearLightConfig) -> Result<(), TransportError> {
        self.send_request(&Request::SetGearLight(cfg.clone()))
            .await?;
        self.state.write().await.gear_light = Some(cfg);
        Ok(())
    }

    pub async fn set_device_switch(&self, mode: u8) -> Result<(), TransportError> {
        self.send_request(&Request::SetDeviceSwitch(mode)).await?;
        Ok(())
    }

    pub async fn issue_system_info(&self, items: Vec<SystemInfoItem>) -> Result<(), TransportError> {
        self.send_request(&Request::IssueSystemInfo(items)).await?;
        Ok(())
    }

    pub async fn issue_audio_spectrum_level(&self, level: u8) -> Result<(), TransportError> {
        let clamped = level.min(100);
        self.send_request(&Request::IssueAudioSpectrumLevel(clamped))
            .await?;
        Ok(())
    }

    pub async fn query_screensaver_image_info(
        &self,
    ) -> Result<ScreensaverImageInfo, TransportError> {
        match self
            .send_and_expect(
                &Request::GetScreensaverImageInfo,
                0xC5,
                Duration::from_millis(1200),
            )
            .await?
        {
            Response::ScreensaverImageInfo(info) => Ok(info),
            other => Err(TransportError::GattStatus(format!(
                "unexpected response: {other:?}"
            ))),
        }
    }

    /// Uploads a Big-Endian RGB565 screensaver image (`428x142x2 = 121_552` bytes) using
    /// `0xC4 SetScreensaverImageInfo` followed by `0xA4:0xC6` 58-byte long-packet frames.
    pub async fn upload_screensaver_image<F>(
        &self,
        image_id: u32,
        rgb565_be: &[u8],
        slot: u8,
        mut on_progress: F,
    ) -> Result<ScreensaverImageInfo, TransportError>
    where
        F: FnMut(usize, usize),
    {
        let (info, frames) = build_screensaver_upload(image_id, rgb565_be, slot);
        let total = frames.len();
        if total == 0 {
            return Err(TransportError::Usb("empty screensaver image payload".into()));
        }

        // Send 0xC4 metadata header first; tolerate firmware that doesn't emit an explicit ACK.
        match self
            .send_and_expect(
                &Request::SetScreensaverImageInfo(info.clone()),
                0xC4,
                Duration::from_millis(1200),
            )
            .await
        {
            Ok(_) => debug!(image_id, slot, total, "0xC4 SetScreensaverImageInfo acknowledged"),
            Err(TransportError::Timeout(_)) => {
                debug!(image_id, "0xC4 ACK timed out, proceeding with long-packet stream");
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
            Err(e) => return Err(e),
        }

        for (i, frame) in frames.into_iter().enumerate() {
            let mut attempt = 0u8;
            loop {
                attempt += 1;
                let mut rx = self.subscribe();
                {
                    let guard = self.transport.lock().await;
                    if let Err(e) = guard.send_raw(frame.clone()).await {
                        let mut st = self.state.write().await;
                        st.last_error = Some(e.to_string());
                        return Err(e);
                    }
                }
                let deadline = tokio::time::Instant::now() + Duration::from_millis(1000);
                let mut acked = false;
                loop {
                    match tokio::time::timeout_at(deadline, rx.recv()).await {
                        Ok(Ok(DeviceEvent::Response { cmd: 0xC6, .. })) => {
                            acked = true;
                            break;
                        }
                        Ok(Ok(DeviceEvent::Disconnected { reason })) => {
                            return Err(TransportError::GattStatus(reason));
                        }
                        Ok(Ok(_)) => continue,
                        Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
                        Ok(Err(broadcast::error::RecvError::Closed)) => {
                            return Err(TransportError::ChannelClosed);
                        }
                        Err(_) => break,
                    }
                }
                if acked {
                    break;
                }
                if attempt >= 2 {
                    return Err(TransportError::Usb(format!(
                        "screensaver upload ACK timeout at frame {}/{total}",
                        i + 1
                    )));
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
            on_progress(i + 1, total);
        }
        Ok(info)
    }

    /// Reads fixed-gear factory RPMs (`0x26 GetAnyCoolingConfig`, `is_smart = 0`, `gear = 1..=4`)
    /// directly from the connected cooler firmware so SharkBox RS matches the official toolbox.
    /// Stops early on the first timeout so non-0x26 devices only incur ~400ms total.
    pub async fn sync_firmware_gears(&self) -> Option<Vec<GearPreset>> {
        let mut gears = self.state.read().await.capabilities.gears.clone();
        if gears.is_empty() {
            return None;
        }
        let mut updated_any = false;
        for g in gears.iter_mut() {
            match self
                .send_and_expect(
                    &Request::GetAnyCoolingConfig {
                        is_smart: 0,
                        gear: g.gear,
                    },
                    0x26,
                    Duration::from_millis(400),
                )
                .await
            {
                Ok(Response::CoolingConfig(CoolingConfig::Fixed { rpm, .. }))
                    if (300..=8000).contains(&rpm) =>
                {
                    g.rpm = rpm;
                    updated_any = true;
                }
                Ok(_) => {}
                Err(TransportError::Timeout(_)) => {
                    if !updated_any {
                        debug!(gear = g.gear, "0x26 firmware gear readback timed out; skipping remaining gears");
                        break;
                    }
                }
                Err(e) => {
                    debug!(gear = g.gear, err = %e, "0x26 firmware gear readback failed");
                    if !updated_any {
                        break;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        if updated_any {
            let mut st = self.state.write().await;
            let min_fw = gears.iter().map(|g| g.rpm).min().unwrap_or(st.capabilities.min_rpm);
            let max_fw = gears.iter().map(|g| g.rpm).max().unwrap_or(st.capabilities.max_rpm);
            if min_fw < st.capabilities.min_rpm {
                st.capabilities.min_rpm = min_fw;
            }
            if max_fw > st.capabilities.max_rpm {
                st.capabilities.max_rpm = max_fw;
            }
            st.capabilities.gears = gears.clone();
            st.firmware_gears = Some(gears.clone());
            Some(gears)
        } else {
            None
        }
    }

    pub async fn refresh_all_state(&self) -> DeviceSnapshot {
        let _ = self.query_firmware_version().await;
        tokio::time::sleep(Duration::from_millis(80)).await;
        let _ = self.query_cooling_config().await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        let _ = self.sync_firmware_gears().await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        let _ = self.query_cooling_source().await;
        tokio::time::sleep(Duration::from_millis(80)).await;
        let _ = self.query_rgb_switch().await;
        tokio::time::sleep(Duration::from_millis(80)).await;
        let _ = self.query_rgb_effect().await;
        tokio::time::sleep(Duration::from_millis(80)).await;
        let _ = self.query_lcd_switch().await;
        let model = self.state.read().await.model;
        if model == CoolerModel::Brb03 {
            tokio::time::sleep(Duration::from_millis(80)).await;
            let _ = self.query_cur_decorative_light().await;
            tokio::time::sleep(Duration::from_millis(80)).await;
            let _ = self.query_gear_light(1, 0).await;
        }
        self.snapshot_state().await
    }
}

impl Drop for CoolerClient {
    fn drop(&mut self) {
        self.rx_task.abort();
    }
}
