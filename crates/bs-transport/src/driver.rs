use serde::{Deserialize, Serialize};

use crate::{
    BleDeviceInfo, CoolerModel, TransportKind, UsbDeviceInfo, BRB02_USB_PID, BRB03_USB_PID,
    SERVICE_UUID_AE30, USB_VENDOR_ID,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GearPreset {
    pub gear: u8,
    pub label_zh: String,
    pub label_en: String,
    pub rpm: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCapabilities {
    pub min_rpm: u16,
    pub max_rpm: u16,
    pub gears: Vec<GearPreset>,
    pub supports_stepless_rpm: bool,
    pub supports_rpm_readback: bool,
    pub supports_rgb: bool,
    pub supports_brb03_lights: bool,
    pub supports_lcd: bool,
    pub supports_lcd_wallpaper: bool,
    pub supports_fan_off: bool,
}

pub fn make_four_gears(rpms: [u16; 4]) -> Vec<GearPreset> {
    vec![
        GearPreset {
            gear: 1,
            label_zh: "低噪".into(),
            label_en: "Quiet".into(),
            rpm: rpms[0],
        },
        GearPreset {
            gear: 2,
            label_zh: "平衡".into(),
            label_en: "Balanced".into(),
            rpm: rpms[1],
        },
        GearPreset {
            gear: 3,
            label_zh: "强效".into(),
            label_en: "High".into(),
            rpm: rpms[2],
        },
        GearPreset {
            gear: 4,
            label_zh: "超频".into(),
            label_en: "Max".into(),
            rpm: rpms[3],
        },
    ]
}

fn default_four_gears() -> Vec<GearPreset> {
    make_four_gears([1200, 2134, 3067, 3534])
}

/// Returns `(gears, min_rpm, max_rpm, is_brand_specific)` for a given brand/model.
pub fn brand_default_gears(
    brand: Option<&str>,
    model: CoolerModel,
) -> (Vec<GearPreset>, u16, u16, bool) {
    let b = brand.unwrap_or("").trim().to_ascii_lowercase();
    if b.contains("black shark")
        || b.contains("blackshark")
        || matches!(model, CoolerModel::Brb02 | CoolerModel::Brb03)
    {
        return (make_four_gears([1200, 2134, 3067, 3534]), 800, 4000, true);
    }
    if b.contains("flydigi") || b.contains("飞智") {
        return (make_four_gears([1400, 2000, 2600, 3000]), 800, 3000, true);
    }
    if b.contains("razer") || b.contains("雷蛇") {
        return (make_four_gears([1500, 2100, 2700, 3000]), 800, 3000, true);
    }
    if b.contains("redmagic") || b.contains("nubia") || b.contains("红魔") {
        return (make_four_gears([1500, 2200, 3000, 3800]), 800, 3800, true);
    }
    if b.contains("llano") {
        return (make_four_gears([800, 1500, 2200, 2800]), 600, 2800, true);
    }
    if b.contains("iets") {
        return (make_four_gears([1000, 1800, 2400, 2800]), 600, 2800, true);
    }
    if b.contains("memo") || b.contains("jieli") || model == CoolerModel::GenericJieLi {
        let max_rpm = if model == CoolerModel::GenericJieLi || b.contains("jieli") {
            4000
        } else {
            3500
        };
        return (make_four_gears([1200, 2000, 2800, 3500]), 800, max_rpm, true);
    }
    (default_four_gears(), 800, 4000, false)
}

/// Computes a stable per-driver/brand/model profile key for storing user-customized gear RPMs.
pub fn gear_profile_key(
    driver_id: Option<&str>,
    brand: Option<&str>,
    model: CoolerModel,
) -> String {
    if let Some(d) = driver_id.filter(|s| !s.trim().is_empty()) {
        return format!("{d}:{model:?}");
    }
    if let Some(b) = brand.filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("Unknown")) {
        return format!("{}:{model:?}", b.trim().to_ascii_lowercase().replace(' ', "-"));
    }
    if model != CoolerModel::Unknown {
        return format!("model:{model:?}");
    }
    "default".into()
}

impl Default for DeviceCapabilities {
    fn default() -> Self {
        Self::brb02()
    }
}

impl DeviceCapabilities {
    pub fn brb02() -> Self {
        Self {
            min_rpm: 800,
            max_rpm: 4000,
            gears: default_four_gears(),
            supports_stepless_rpm: true,
            supports_rpm_readback: true,
            supports_rgb: true,
            supports_brb03_lights: false,
            supports_lcd: true,
            supports_lcd_wallpaper: true,
            supports_fan_off: true,
        }
    }

    pub fn brb03() -> Self {
        Self {
            min_rpm: 800,
            max_rpm: 4000,
            gears: default_four_gears(),
            supports_stepless_rpm: true,
            supports_rpm_readback: true,
            supports_rgb: true,
            supports_brb03_lights: true,
            supports_lcd: false,
            supports_lcd_wallpaper: false,
            supports_fan_off: true,
        }
    }

    pub fn generic_jieli() -> Self {
        Self {
            min_rpm: 800,
            max_rpm: 4000,
            gears: default_four_gears(),
            supports_stepless_rpm: true,
            supports_rpm_readback: true,
            supports_rgb: true,
            supports_brb03_lights: false,
            supports_lcd: false,
            supports_lcd_wallpaper: false,
            supports_fan_off: true,
        }
    }

    pub fn for_model(model: CoolerModel) -> Self {
        match model {
            CoolerModel::Brb02 => Self::brb02(),
            CoolerModel::Brb03 => Self::brb03(),
            CoolerModel::GenericJieLi => Self::generic_jieli(),
            CoolerModel::Unknown => Self::brb02(),
        }
    }

    pub fn for_brand_and_model(brand: Option<&str>, model: CoolerModel) -> Self {
        let mut caps = Self::for_model(model);
        let (gears, min_rpm, max_rpm, _) = brand_default_gears(brand, model);
        caps.gears = gears;
        caps.min_rpm = min_rpm;
        caps.max_rpm = max_rpm;
        caps
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverDescriptor {
    pub id: String,
    pub brand: String,
    pub name: String,
    pub transports: Vec<TransportKind>,
    pub supported_models: Vec<String>,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredCooler {
    pub id: String,
    pub name: String,
    pub brand: String,
    pub driver_id: Option<String>,
    pub supported: bool,
    pub model: CoolerModel,
    pub transport_kind: TransportKind,
    pub connected: bool,
    pub rssi: Option<i16>,
    pub usb_vid: Option<u16>,
    pub usb_pid: Option<u16>,
    pub usb_usage_page: Option<u16>,
    pub manufacturer: Option<String>,
    pub service_uuids: Vec<String>,
    pub capabilities: Option<DeviceCapabilities>,
    pub fingerprint_summary: String,
}

/// Strictly blocks standard HID input/media pages so mice, keyboards, gamepads,
/// consumer controls, and digitizers can never be treated as coolers.
pub fn is_blocked_hid_usage_page(usage_page: u16) -> bool {
    usage_page < 0xFF00
}

/// Strictly blocks standard BLE HID, audio, headset, media, and wearable GATT services.
pub fn is_blocked_ble_service(uuid: &str) -> bool {
    let low = uuid.to_ascii_lowercase();
    const BLOCKED_PREFIXES: &[&str] = &[
        "00001812-", // Human Interface Device (mouse/keyboard/gamepad)
        "0000184e-", // Audio Stream Control
        "0000184f-", // Broadcast Audio Scan
        "00001850-", // Published Audio Capabilities
        "00001853-", // Common Audio
        "00001854-", // Hearing Access
        "00001855-", // Telephony and Media Audio
        "0000110b-", // A2DP Audio Sink
        "0000111e-", // Handsfree
        "0000110a-", // A2DP Audio Source
        "0000180d-", // Heart Rate (watches/bands)
    ];
    BLOCKED_PREFIXES.iter().any(|p| low.starts_with(p))
}

/// Checks if a device name/manufacturer clearly identifies a non-cooler peripheral.
pub fn has_non_cooler_keyword(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    const BLOCKED_KEYWORDS: &[&str] = &[
        "mouse",
        "keyboard",
        "keychron",
        "kbd",
        "headset",
        "headphone",
        "earbud",
        "earphone",
        "airpods",
        "buds",
        "speaker",
        "soundbar",
        "audio",
        "gamepad",
        "controller",
        "joystick",
        "xbox",
        "dualsense",
        "dualshock",
        "joy-con",
        "touchpad",
        "trackpad",
        "stylus",
        "printer",
        "scanner",
        "watch",
        "band",
        "iphone",
        "ipad",
        "macbook",
        "phone",
        "webcam",
        "camera",
        "microphone",
        "mic ",
        "viper",
        "deathadder",
        "basilisk",
        "naga",
        "g pro",
        "mx master",
        "mx anywhere",
        "magic trackpad",
        "鼠标",
        "键盘",
        "耳机",
        "音箱",
        "音响",
        "手柄",
        "手环",
        "手表",
        "手机",
        "平板",
        "打印机",
        "摄像头",
        "麦克风",
        "数位板",
        "触控板",
    ];
    BLOCKED_KEYWORDS.iter().any(|kw| low.contains(kw))
}

/// Checks if a device name/manufacturer contains genuine laptop/device cooler indicators.
pub fn has_cooler_keyword(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    const COOLER_KEYWORDS: &[&str] = &[
        "cooler",
        "cooling",
        "funcooler",
        "magcooler",
        "radiator",
        "icepad",
        "cooling pad",
        "brb02",
        "brb03",
        "blackshark",
        "black shark",
        "flydigi bs",
        "bs1",
        "bs2",
        "b7x",
        "b8x",
        "llano",
        "iets",
        "gt500",
        "gt600",
        "memo",
        "dl05",
        "cx07",
        "fs02",
        "fs03",
        "sl10",
        "redmagic",
        "nubia",
        "散热",
        "冰封",
        "冰魔",
        "压风",
        "风冷",
        "冷风",
        "半导体",
        "制冷",
        "水冷",
    ];
    COOLER_KEYWORDS.iter().any(|kw| low.contains(kw))
}

pub fn has_ae30_service(service_uuids: &[String]) -> bool {
    service_uuids.iter().any(|u| {
        let low = u.to_ascii_lowercase();
        low == SERVICE_UUID_AE30 || low.starts_with("0000ae30-")
    })
}

pub fn is_cooler_candidate_usb(
    vid: u16,
    usage_page: u16,
    manufacturer: Option<&str>,
    product: Option<&str>,
) -> bool {
    if is_blocked_hid_usage_page(usage_page) {
        return false;
    }
    let combined = format!(
        "{} {}",
        manufacturer.unwrap_or(""),
        product.unwrap_or("")
    );
    if has_non_cooler_keyword(&combined) {
        return false;
    }
    vid == USB_VENDOR_ID || has_cooler_keyword(&combined)
}

pub fn is_cooler_candidate_ble(name: &str, service_uuids: &[String]) -> bool {
    if has_non_cooler_keyword(name) {
        return false;
    }
    if has_ae30_service(service_uuids) && has_cooler_keyword(name) {
        return true;
    }
    if service_uuids.iter().any(|u| is_blocked_ble_service(u)) {
        return false;
    }
    has_cooler_keyword(name)
}

fn is_blackshark_ble_name(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    up.contains("BRB02")
        || up.contains("BRB03")
        || up.contains("BLACKSHARK")
        || up.contains("BLACK SHARK")
        || (up.contains("BS ") && up.contains("COOLER"))
}

pub trait CoolerDriver: Send + Sync {
    fn descriptor(&self) -> DriverDescriptor;
    fn match_usb(&self, dev: &UsbDeviceInfo) -> Option<(CoolerModel, DeviceCapabilities)>;
    fn match_ble(&self, dev: &BleDeviceInfo) -> Option<(CoolerModel, DeviceCapabilities)>;
}

pub struct BlackSharkDriver;

impl CoolerDriver for BlackSharkDriver {
    fn descriptor(&self) -> DriverDescriptor {
        DriverDescriptor {
            id: "blackshark-a5".into(),
            brand: "Black Shark".into(),
            name: "Black Shark 0xA5 Protocol".into(),
            transports: vec![TransportKind::Usb, TransportKind::Ble],
            supported_models: vec!["BRB02 Cooler Pro".into(), "BRB03 Cooler".into()],
            description: "黑鲨笔记本/设备散热器原生 USB HID 与 BLE 0xAE30 协议驱动".into(),
        }
    }

    fn match_usb(&self, dev: &UsbDeviceInfo) -> Option<(CoolerModel, DeviceCapabilities)> {
        if dev.vid != USB_VENDOR_ID || is_blocked_hid_usage_page(dev.usage_page) {
            return None;
        }
        let combined = format!(
            "{} {}",
            dev.manufacturer.as_deref().unwrap_or(""),
            dev.product_name.as_deref().unwrap_or("")
        );
        if has_non_cooler_keyword(&combined) {
            return None;
        }
        let model = match dev.pid {
            BRB02_USB_PID => CoolerModel::Brb02,
            BRB03_USB_PID => CoolerModel::Brb03,
            _ if has_cooler_keyword(&combined) => {
                let m = CoolerModel::from_name(&combined);
                if m == CoolerModel::Unknown {
                    CoolerModel::Brb02
                } else {
                    m
                }
            }
            _ => return None,
        };
        Some((model, DeviceCapabilities::for_model(model)))
    }

    fn match_ble(&self, dev: &BleDeviceInfo) -> Option<(CoolerModel, DeviceCapabilities)> {
        if has_non_cooler_keyword(&dev.name) || !is_blackshark_ble_name(&dev.name) {
            return None;
        }
        let model = match CoolerModel::from_name(&dev.name) {
            CoolerModel::Brb03 => CoolerModel::Brb03,
            _ => CoolerModel::Brb02,
        };
        Some((model, DeviceCapabilities::for_model(model)))
    }
}

pub struct JieLiGenericCoolerDriver;

impl CoolerDriver for JieLiGenericCoolerDriver {
    fn descriptor(&self) -> DriverDescriptor {
        DriverDescriptor {
            id: "jieli-ae30-generic".into(),
            brand: "Generic JieLi".into(),
            name: "Generic JieLi AE30 BLE Cooler".into(),
            transports: vec![TransportKind::Ble],
            supported_models: vec!["AE30 兼容蓝牙散热器".into()],
            description: "兼容采用杰理 0xAE30 透传服务且名称含散热器标识的第三方蓝牙散热器".into(),
        }
    }

    fn match_usb(&self, _dev: &UsbDeviceInfo) -> Option<(CoolerModel, DeviceCapabilities)> {
        None
    }

    fn match_ble(&self, dev: &BleDeviceInfo) -> Option<(CoolerModel, DeviceCapabilities)> {
        if has_non_cooler_keyword(&dev.name) || !has_cooler_keyword(&dev.name) {
            return None;
        }
        if is_blackshark_ble_name(&dev.name) {
            return None;
        }
        if !has_ae30_service(&dev.service_uuids) {
            return None;
        }
        Some((
            CoolerModel::GenericJieLi,
            DeviceCapabilities::generic_jieli(),
        ))
    }
}

pub struct DriverRegistry {
    drivers: Vec<Box<dyn CoolerDriver>>,
}

impl Default for DriverRegistry {
    fn default() -> Self {
        Self {
            drivers: vec![
                Box::new(BlackSharkDriver),
                Box::new(JieLiGenericCoolerDriver),
            ],
        }
    }
}

impl DriverRegistry {
    pub fn list_descriptors(&self) -> Vec<DriverDescriptor> {
        self.drivers.iter().map(|d| d.descriptor()).collect()
    }

    pub fn match_usb(
        &self,
        dev: &UsbDeviceInfo,
    ) -> Option<(DriverDescriptor, CoolerModel, DeviceCapabilities)> {
        for d in &self.drivers {
            if let Some((model, caps)) = d.match_usb(dev) {
                return Some((d.descriptor(), model, caps));
            }
        }
        None
    }

    pub fn match_ble(
        &self,
        dev: &BleDeviceInfo,
    ) -> Option<(DriverDescriptor, CoolerModel, DeviceCapabilities)> {
        for d in &self.drivers {
            if let Some((model, caps)) = d.match_ble(dev) {
                return Some((d.descriptor(), model, caps));
            }
        }
        None
    }

    pub fn infer_brand_from_text(&self, text: &str) -> String {
        let low = text.to_ascii_lowercase();
        if low.contains("blackshark") || low.contains("black shark") || low.contains("brb02") || low.contains("brb03") {
            "Black Shark".into()
        } else if low.contains("flydigi") || low.contains("飞智") || low.contains("bs1") || low.contains("bs2") {
            "Flydigi".into()
        } else if low.contains("razer") || low.contains("雷蛇") {
            "Razer".into()
        } else if low.contains("redmagic") || low.contains("nubia") || low.contains("红魔") {
            "RedMagic".into()
        } else if low.contains("llano") || low.contains("绿联") || low.contains("蓝猩") {
            "Llano".into()
        } else if low.contains("iets") || low.contains("gt500") || low.contains("gt600") {
            "IETS".into()
        } else if low.contains("memo") {
            "MEMO".into()
        } else {
            "Unknown".into()
        }
    }
}

pub(crate) fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn build_usb_fingerprint(dev: &UsbDeviceInfo, brand: &str) -> String {
    let mfg = dev
        .manufacturer
        .as_deref()
        .map(|s| format!("\"{}\"", json_escape(s)))
        .unwrap_or_else(|| "null".into());
    let prod = dev
        .product_name
        .as_deref()
        .map(|s| format!("\"{}\"", json_escape(s)))
        .unwrap_or_else(|| "null".into());
    format!(
        "{{\"transport\":\"usb\",\"brand\":\"{}\",\"vid\":\"0x{:04X}\",\"pid\":\"0x{:04X}\",\"usage_page\":\"0x{:04X}\",\"usage\":\"0x{:04X}\",\"in_len\":{},\"out_len\":{},\"manufacturer\":{},\"product\":{}}}",
        json_escape(brand),
        dev.vid,
        dev.pid,
        dev.usage_page,
        dev.usage,
        dev.input_report_len,
        dev.output_report_len,
        mfg,
        prod,
    )
}

pub fn build_ble_fingerprint(dev: &BleDeviceInfo, brand: &str) -> String {
    let addr = dev
        .bluetooth_address
        .map(|a| format!("\"{a:012X}\""))
        .unwrap_or_else(|| "null".into());
    let uuids = dev
        .service_uuids
        .iter()
        .map(|u| format!("\"{}\"", json_escape(u)))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"transport\":\"ble\",\"brand\":\"{}\",\"name\":\"{}\",\"address\":{},\"addr_type\":{},\"service_uuids\":[{}]}}",
        json_escape(brand),
        json_escape(&dev.name),
        addr,
        dev.address_type
            .map(|t| t.to_string())
            .unwrap_or_else(|| "null".into()),
        uuids,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_usb(
        vid: u16,
        pid: u16,
        usage_page: u16,
        manufacturer: Option<&str>,
        product: Option<&str>,
    ) -> UsbDeviceInfo {
        UsbDeviceInfo {
            path: format!("\\\\?\\hid#vid_{vid:04x}&pid_{pid:04x}"),
            vid,
            pid,
            usage_page,
            usage: 0x01,
            input_report_len: 65,
            output_report_len: 65,
            product_name: product.map(Into::into),
            manufacturer: manufacturer.map(Into::into),
            serial_number: None,
            model: CoolerModel::Unknown,
        }
    }

    fn mk_ble(name: &str, uuids: &[&str]) -> BleDeviceInfo {
        BleDeviceInfo {
            id: format!("ble:{name}"),
            name: name.into(),
            is_paired: false,
            is_connected: None,
            bluetooth_address: Some(0xAABBCCDDEEFF),
            address_type: Some(0),
            rssi: Some(-55),
            service_uuids: uuids.iter().map(|s| (*s).into()).collect(),
        }
    }

    #[test]
    fn blocks_mice_keyboards_headsets_and_generic_audio() {
        // Standard HID mice & keyboards blocked by usage page
        assert!(!is_cooler_candidate_usb(0x046D, 0x0001, Some("Logitech"), Some("USB Receiver")));
        assert!(!is_cooler_candidate_usb(0x1532, 0x000C, Some("Razer"), Some("Razer Viper")));
        // Even vendor-specific 0xFF00 page is blocked if peripheral keyword matches!
        assert!(!is_cooler_candidate_usb(0x1532, 0xFF00, Some("Razer"), Some("Razer Viper V3 Pro Mouse")));
        assert!(!is_cooler_candidate_usb(0x046D, 0xFF00, Some("Logitech"), Some("MX Master 3S")));
        assert!(!is_cooler_candidate_usb(0x3434, 0xFF00, Some("Keychron"), Some("Q1 Pro Keyboard")));
        assert!(!is_cooler_candidate_usb(0x1234, 0xFF00, Some("Acme"), Some("无线游戏鼠标")));

        // BLE mice, earbuds, speakers, HID service & unnamed AE30 audio rejected
        assert!(!is_cooler_candidate_ble("Logitech MX Anywhere 3", &["00001812-0000-1000-8000-00805f9b34fb".into()]));
        assert!(!is_cooler_candidate_ble("AirPods Pro", &[]));
        assert!(!is_cooler_candidate_ble("JL-Speaker", &[SERVICE_UUID_AE30.into()]));
        assert!(!is_cooler_candidate_ble("<AE30 device>", &[SERVICE_UUID_AE30.into()]));
        assert!(!is_cooler_candidate_ble("Ice Audio Buds", &[SERVICE_UUID_AE30.into()]));
        assert!(!is_cooler_candidate_ble("蓝牙耳机 Cooler", &[]));
    }

    #[test]
    fn matches_blackshark_usb_and_ble() {
        let reg = DriverRegistry::default();

        let usb_brb02 = mk_usb(USB_VENDOR_ID, BRB02_USB_PID, 0xFF00, Some("Black Shark"), Some("BRB02"));
        let (desc, model, caps) = reg.match_usb(&usb_brb02).expect("BRB02 USB should match");
        assert_eq!(desc.id, "blackshark-a5");
        assert_eq!(model, CoolerModel::Brb02);
        assert!(caps.supports_lcd);
        assert!(!caps.supports_brb03_lights);

        let usb_brb03 = mk_usb(USB_VENDOR_ID, BRB03_USB_PID, 0xFF00, Some("Black Shark"), Some("BRB03"));
        let (_, model3, caps3) = reg.match_usb(&usb_brb03).expect("BRB03 USB should match");
        assert_eq!(model3, CoolerModel::Brb03);
        assert!(!caps3.supports_lcd);
        assert!(caps3.supports_brb03_lights);

        let ble_brb02 = mk_ble("BS BRB02 Cooler Pro", &[SERVICE_UUID_AE30]);
        let (desc_b, model_b, _) = reg.match_ble(&ble_brb02).expect("BRB02 BLE should match");
        assert_eq!(desc_b.id, "blackshark-a5");
        assert_eq!(model_b, CoolerModel::Brb02);

        let ble_brb03 = mk_ble("BS BRB03 Cooler", &[]);
        let (_, model_b3, _) = reg.match_ble(&ble_brb03).expect("BRB03 BLE should match");
        assert_eq!(model_b3, CoolerModel::Brb03);
    }

    #[test]
    fn matches_generic_jieli_cooler_only_with_ae30_and_cooler_name() {
        let reg = DriverRegistry::default();

        let generic_ok = mk_ble("IcePro Cooler", &[SERVICE_UUID_AE30]);
        let (desc, model, caps) = reg.match_ble(&generic_ok).expect("generic AE30 cooler should match");
        assert_eq!(desc.id, "jieli-ae30-generic");
        assert_eq!(model, CoolerModel::GenericJieLi);
        assert!(!caps.supports_lcd);
        assert!(caps.supports_rgb);

        let generic_zh = mk_ble("冰封散热器 Pro", &[SERVICE_UUID_AE30]);
        assert!(reg.match_ble(&generic_zh).is_some());

        // Speaker with AE30 must NOT match
        let speaker = mk_ble("JL-Speaker", &[SERVICE_UUID_AE30]);
        assert!(reg.match_ble(&speaker).is_none());

        // Cooler without AE30 does not match JieLi driver (remains candidate)
        let redmagic = mk_ble("红魔散热器 5 Pro", &[]);
        assert!(reg.match_ble(&redmagic).is_none());
        assert!(is_cooler_candidate_ble(&redmagic.name, &redmagic.service_uuids));
    }

    #[test]
    fn classifies_unrecognized_other_brand_coolers_as_candidates() {
        let reg = DriverRegistry::default();

        assert!(is_cooler_candidate_usb(0x37D7, 0xFF00, Some("Flydigi"), Some("Flydigi BS2 Pro Cooler")));
        let flydigi = mk_usb(0x37D7, 0x1001, 0xFF00, Some("Flydigi"), Some("Flydigi BS2 Pro Cooler"));
        assert!(reg.match_usb(&flydigi).is_none());
        assert_eq!(reg.infer_brand_from_text("Flydigi BS2 Pro Cooler"), "Flydigi");

        assert!(is_cooler_candidate_usb(0x1532, 0xFF00, Some("Razer"), Some("Razer Laptop Cooling Pad")));
        assert_eq!(reg.infer_brand_from_text("Razer Laptop Cooling Pad"), "Razer");

        // Mouse from the exact same vendor (Razer) is strictly rejected!
        assert!(!is_cooler_candidate_usb(0x1532, 0xFF00, Some("Razer"), Some("Razer Viper V3 Pro Mouse")));
    }

    #[test]
    fn brand_default_gears_and_profile_keys() {
        let (bs, bs_min, bs_max, bs_spec) = brand_default_gears(Some("Black Shark"), CoolerModel::Brb02);
        assert!(bs_spec);
        assert_eq!((bs_min, bs_max), (800, 4000));
        assert_eq!(bs.iter().map(|g| g.rpm).collect::<Vec<_>>(), vec![1200, 2134, 3067, 3534]);

        let (fd, _, fd_max, fd_spec) = brand_default_gears(Some("Flydigi"), CoolerModel::Unknown);
        assert!(fd_spec);
        assert_eq!(fd_max, 3000);
        assert_eq!(fd.iter().map(|g| g.rpm).collect::<Vec<_>>(), vec![1400, 2000, 2600, 3000]);

        let (rz, _, _, rz_spec) = brand_default_gears(Some("Razer"), CoolerModel::Unknown);
        assert!(rz_spec);
        assert_eq!(rz.iter().map(|g| g.rpm).collect::<Vec<_>>(), vec![1500, 2100, 2700, 3000]);

        let (ll, ll_min, ll_max, ll_spec) = brand_default_gears(Some("Llano"), CoolerModel::Unknown);
        assert!(ll_spec);
        assert_eq!((ll_min, ll_max), (600, 2800));
        assert_eq!(ll.iter().map(|g| g.rpm).collect::<Vec<_>>(), vec![800, 1500, 2200, 2800]);

        let (jl, _, _, jl_spec) = brand_default_gears(Some("Generic JieLi"), CoolerModel::GenericJieLi);
        assert!(jl_spec);
        assert_eq!(jl.iter().map(|g| g.rpm).collect::<Vec<_>>(), vec![1200, 2000, 2800, 3500]);

        let (unk, _, _, unk_spec) = brand_default_gears(None, CoolerModel::Unknown);
        assert!(!unk_spec);
        assert_eq!(unk.iter().map(|g| g.rpm).collect::<Vec<_>>(), vec![1200, 2134, 3067, 3534]);

        assert_eq!(
            gear_profile_key(Some("blackshark-a5"), Some("Black Shark"), CoolerModel::Brb02),
            "blackshark-a5:Brb02"
        );
        assert_eq!(
            gear_profile_key(None, Some("Flydigi"), CoolerModel::Unknown),
            "flydigi:Unknown"
        );
        assert_eq!(gear_profile_key(None, None, CoolerModel::Unknown), "default");
    }

    #[test]
    fn blackshark_with_auxiliary_hid_service_still_matches() {
        let reg = DriverRegistry::default();
        let hid_uuid = "00001812-0000-1000-8000-00805f9b34fb";

        let brb02 = mk_ble("BS BRB02 Cooler Pro", &[hid_uuid, SERVICE_UUID_AE30]);
        let (desc, model, _) = reg.match_ble(&brb02).expect("BRB02 with auxiliary 0x1812 should match");
        assert_eq!(desc.id, "blackshark-a5");
        assert_eq!(model, CoolerModel::Brb02);
        assert!(is_cooler_candidate_ble(&brb02.name, &brb02.service_uuids));

        let generic = mk_ble("IcePro Cooler", &[hid_uuid, SERVICE_UUID_AE30]);
        let (desc_g, model_g, _) = reg.match_ble(&generic).expect("generic AE30 cooler with 0x1812 should match");
        assert_eq!(desc_g.id, "jieli-ae30-generic");
        assert_eq!(model_g, CoolerModel::GenericJieLi);
        assert!(is_cooler_candidate_ble(&generic.name, &generic.service_uuids));

        let mouse = mk_ble("Logitech Mouse", &[hid_uuid]);
        assert!(reg.match_ble(&mouse).is_none());
        assert!(!is_cooler_candidate_ble(&mouse.name, &mouse.service_uuids));
    }
}
