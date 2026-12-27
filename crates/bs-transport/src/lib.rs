pub mod ble_winrt;
pub mod client;
pub mod conflicts;
pub mod driver;
pub mod usb_hid;

use bs_protocol::{Frame, ProtocolError};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::mpsc;

pub use client::{CoolerClient, DeviceEvent, DeviceSnapshot};
/// Backward-compatible alias for [`CoolerClient`].
pub type Brb02Client = CoolerClient;
pub use conflicts::{
    detect_conflicts_from_processes, detect_official_conflicts, stop_official_conflicts,
    ConflictingProcess, StopResult,
};
pub use driver::{
    brand_default_gears, build_ble_fingerprint, build_usb_fingerprint, gear_profile_key,
    has_ae30_service, has_cooler_keyword, has_non_cooler_keyword, is_blocked_ble_service,
    is_blocked_hid_usage_page, is_cooler_candidate_ble, is_cooler_candidate_usb, make_four_gears,
    CoolerDriver, DeviceCapabilities, DiscoveredCooler, DriverDescriptor, DriverRegistry,
    GearPreset,
};
pub use usb_hid::{
    discover_cooler_usb_devices, discover_usb_coolers, UsbHotplugEvent, UsbHotplugWatcher,
    Win32UsbHidTransport, DEFAULT_HID_REPORT_LEN,
};

pub const BRB02_BLE_NAME: &str = "BS BRB02 Cooler Pro";
pub const BRB03_BLE_NAME: &str = "BS BRB03 Cooler";

pub const USB_VENDOR_ID: u16 = 0xE2B7;
pub const BRB02_USB_PID: u16 = 0x7001;
pub const BRB03_USB_PID: u16 = 0x7002;

pub const SERVICE_UUID_AE30: &str = "0000ae30-0000-1000-8000-00805f9b34fb";
pub const CHAR_UUID_AE04: &str = "0000ae04-0000-1000-8000-00805f9b34fb";
pub const CHAR_UUID_AE10: &str = "0000ae10-0000-1000-8000-00805f9b34fb";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CoolerModel {
    #[default]
    Brb02,
    Brb03,
    GenericJieLi,
    Unknown,
}

impl CoolerModel {
    pub fn from_name(name: &str) -> Self {
        let up = name.to_ascii_uppercase();
        if up.contains("BRB03") {
            Self::Brb03
        } else if up.contains("BRB02") {
            Self::Brb02
        } else {
            Self::Unknown
        }
    }

    pub fn from_usb_pid(pid: u16) -> Self {
        match pid {
            BRB02_USB_PID => Self::Brb02,
            BRB03_USB_PID => Self::Brb03,
            _ => Self::Unknown,
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Brb02 => BRB02_BLE_NAME,
            Self::Brb03 => BRB03_BLE_NAME,
            Self::GenericJieLi => "Generic JieLi Cooler",
            Self::Unknown => "Smart Cooler",
        }
    }

    pub fn short_name(&self) -> &'static str {
        match self {
            Self::Brb02 => "BRB02",
            Self::Brb03 => "BRB03",
            Self::GenericJieLi => "JieLi Cooler",
            Self::Unknown => "Cooler",
        }
    }

    pub fn supports_brb03_lights(&self) -> bool {
        matches!(self, Self::Brb03)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TransportKind {
    #[default]
    Ble,
    Usb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TransportPreference {
    /// Try USB wired first, then fall back to BLE GATT.
    #[default]
    Auto,
    UsbOnly,
    BleOnly,
    /// Try BLE GATT first, then fall back to USB wired.
    BleFirst,
}

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("device not found: {0}")]
    DeviceNotFound(String),
    #[error("GATT service {0} not found on device")]
    ServiceNotFound(String),
    #[error("required GATT characteristic not found: {0}")]
    CharacteristicNotFound(String),
    #[error("GATT communication failed with status: {0}")]
    GattStatus(String),
    #[error("USB HID error: {0}")]
    Usb(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("request timed out waiting for response cmd 0x{0:02X}")]
    Timeout(u8),
    #[error("channel closed")]
    ChannelClosed,
    #[error("Windows API error: {0}")]
    WinRt(#[from] windows::core::Error),
    #[error("blocking task join error: {0}")]
    Join(#[from] tokio::task::JoinError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacteristicInfo {
    pub uuid: String,
    pub properties: Vec<String>,
    pub raw_flags: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BleDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_paired: bool,
    pub is_connected: Option<bool>,
    pub bluetooth_address: Option<u64>,
    pub address_type: Option<u8>,
    pub rssi: Option<i16>,
    #[serde(default)]
    pub service_uuids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsbDeviceInfo {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub input_report_len: usize,
    pub output_report_len: usize,
    #[serde(default)]
    pub manufacturer: Option<String>,
    pub product_name: Option<String>,
    pub serial_number: Option<String>,
    pub model: CoolerModel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransportInfo {
    pub device_name: String,
    pub device_id: String,
    #[serde(default)]
    pub kind: TransportKind,
    #[serde(default)]
    pub model: CoolerModel,
    #[serde(default)]
    pub driver_id: Option<String>,
    #[serde(default)]
    pub brand: Option<String>,
    pub service_uuid: String,
    pub tx_char_uuid: String,
    pub tx_write_option: String,
    pub rx_char_uuid: String,
    pub rx_cccd_mode: String,
    pub characteristics: Vec<CharacteristicInfo>,
    #[serde(default)]
    pub usb_vid: Option<u16>,
    #[serde(default)]
    pub usb_pid: Option<u16>,
    #[serde(default)]
    pub usb_usage_page: Option<u16>,
}

#[derive(Debug, Clone)]
pub struct RawPacket {
    pub bytes: Vec<u8>,
}

pub trait CoolerTransport: Send + Sync {
    fn info(&self) -> &TransportInfo;
    fn send_raw(
        &self,
        data: Vec<u8>,
    ) -> impl std::future::Future<Output = Result<(), TransportError>> + Send;
    fn send_frame(
        &self,
        frame: &Frame,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, TransportError>> + Send {
        async move {
            let bytes = frame.encode()?;
            self.send_raw(bytes.clone()).await?;
            Ok(bytes)
        }
    }
    fn take_raw_rx(&mut self) -> Option<mpsc::UnboundedReceiver<RawPacket>>;
}

pub enum ActiveTransport {
    Ble(ble_winrt::WinRtBleTransport),
    Usb(usb_hid::Win32UsbHidTransport),
}

impl CoolerTransport for ActiveTransport {
    fn info(&self) -> &TransportInfo {
        match self {
            Self::Ble(t) => t.info(),
            Self::Usb(t) => t.info(),
        }
    }

    async fn send_raw(&self, data: Vec<u8>) -> Result<(), TransportError> {
        match self {
            Self::Ble(t) => t.send_raw(data).await,
            Self::Usb(t) => t.send_raw(data).await,
        }
    }

    fn take_raw_rx(&mut self) -> Option<mpsc::UnboundedReceiver<RawPacket>> {
        match self {
            Self::Ble(t) => t.take_raw_rx(),
            Self::Usb(t) => t.take_raw_rx(),
        }
    }
}
