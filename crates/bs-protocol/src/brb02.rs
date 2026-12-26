use serde::{Deserialize, Serialize};

use crate::frame::{compute_checksum, compute_crc16_xmodem, Frame, ProtocolError};

/// Verified BRB02 / BRB03 `0xA5` command IDs from `Brb02CoolerComm.dll` and live hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum CommandId {
    GetFirmwareVersion = 0x01,
    SetDeviceOnOff = 0x05,
    FirmwareHeartBeatNotify = 0x06,
    IssueSystemInfo = 0x07,
    SetRgbLightingSwitch = 0x10,
    GetRgbLightingSwitch = 0x11,
    SetRgbLightingEffects = 0x12,
    GetCurRgbLightingEffects = 0x13,
    GetAnyRgbLightingEffects = 0x14,
    IssueAudioSpectrumLevel = 0x15,
    SetDecorativeLight = 0x17,
    GetDecorativeLight = 0x18,
    SetGearLight = 0x19,
    SetFanSwitch = 0x20,
    SetCoolingSource = 0x22,
    GetCoolingSource = 0x23,
    SetCoolingConfig = 0x24,
    GetCurCoolingConfig = 0x25,
    GetAnyCoolingConfig = 0x26,
    SetDeviceSwitch = 0x27,
    GetGearLight = 0x28,
    GetCurDecorativeLight = 0x29,
    SetLcdScreenSwitch = 0xC0,
    GetLcdScreenSwitch = 0xC1,
    SetLcdShowPos = 0xC2,
    SetScreensaverImageInfo = 0xC4,
    GetScreensaverImageInfo = 0xC5,
    SendScreensaverImageData = 0xC6,
    RestoreFactorySettings = 0xF0,
    FactoryTestSetMode = 0xF4,
    FactoryTestKeyPress = 0xF5,
}

impl CommandId {
    pub fn from_u8(val: u8) -> Option<Self> {
        match val {
            0x01 => Some(Self::GetFirmwareVersion),
            0x05 => Some(Self::SetDeviceOnOff),
            0x06 => Some(Self::FirmwareHeartBeatNotify),
            0x07 => Some(Self::IssueSystemInfo),
            0x10 => Some(Self::SetRgbLightingSwitch),
            0x11 => Some(Self::GetRgbLightingSwitch),
            0x12 => Some(Self::SetRgbLightingEffects),
            0x13 => Some(Self::GetCurRgbLightingEffects),
            0x14 => Some(Self::GetAnyRgbLightingEffects),
            0x15 => Some(Self::IssueAudioSpectrumLevel),
            0x17 => Some(Self::SetDecorativeLight),
            0x18 => Some(Self::GetDecorativeLight),
            0x19 => Some(Self::SetGearLight),
            0x20 => Some(Self::SetFanSwitch),
            0x22 => Some(Self::SetCoolingSource),
            0x23 => Some(Self::GetCoolingSource),
            0x24 => Some(Self::SetCoolingConfig),
            0x25 => Some(Self::GetCurCoolingConfig),
            0x26 => Some(Self::GetAnyCoolingConfig),
            0x27 => Some(Self::SetDeviceSwitch),
            0x28 => Some(Self::GetGearLight),
            0x29 => Some(Self::GetCurDecorativeLight),
            0xC0 => Some(Self::SetLcdScreenSwitch),
            0xC1 => Some(Self::GetLcdScreenSwitch),
            0xC2 => Some(Self::SetLcdShowPos),
            0xC4 => Some(Self::SetScreensaverImageInfo),
            0xC5 => Some(Self::GetScreensaverImageInfo),
            0xC6 => Some(Self::SendScreensaverImageData),
            0xF0 => Some(Self::RestoreFactorySettings),
            0xF4 => Some(Self::FactoryTestSetMode),
            0xF5 => Some(Self::FactoryTestKeyPress),
            _ => None,
        }
    }
}

/// Verified `IssueSystemInfo (0x07)` item type IDs from `Brb02Service.exe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum SystemInfoKind {
    CpuTemp = 0,
    CpuLoad = 1,
    GpuTemp = 2,
    GpuLoad = 3,
    MemoryUsage = 5,
    DiskUsage = 6,
    TimeMinutes = 7,
}

/// Standard BRB02 RGB lighting mode IDs (raw `u8` is also preserved in `RgbEffectConfig`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum RgbMode {
    Steady = 1,
    Breathing = 2,
    Flashing = 3,
    ColorCycle = 4,
    ColorFlow = 5,
    Reactive = 6,
    AudioSync = 7,
}

/// RGB lighting effect payload (8 bytes in `0x12` / `0x13` / `0x14`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbEffectConfig {
    /// Low nibble of byte[3].
    pub mode: u8,
    /// High nibble of byte[3].
    pub sub_mode: u8,
    /// Bytes[4..6] little-endian.
    pub param: u16,
    /// Byte[6] (0..=100; live device reported 0x50 = 80).
    pub brightness: u8,
    /// Byte[7].
    pub speed: u8,
    /// Byte[8].
    pub r: u8,
    /// Byte[9].
    pub g: u8,
    /// Byte[10].
    pub b: u8,
}

impl RgbEffectConfig {
    pub fn to_bytes(&self) -> [u8; 8] {
        let mode_byte = ((self.sub_mode & 0x0F) << 4) | (self.mode & 0x0F);
        let [p_lo, p_hi] = self.param.to_le_bytes();
        [
            mode_byte,
            p_lo,
            p_hi,
            self.brightness,
            self.speed,
            self.r,
            self.g,
            self.b,
        ]
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() != 8 {
            return Err(ProtocolError::InvalidPayloadLength {
                cmd: CommandId::GetCurRgbLightingEffects as u8,
                expected: "8",
                actual: bytes.len(),
            });
        }
        Ok(Self {
            mode: bytes[0] & 0x0F,
            sub_mode: (bytes[0] >> 4) & 0x0F,
            param: u16::from_le_bytes([bytes[1], bytes[2]]),
            brightness: bytes[3],
            speed: bytes[4],
            r: bytes[5],
            g: bytes[6],
            b: bytes[7],
        })
    }

    pub fn color_hex(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// BRB03 decorative light strip payload (9 bytes in `0x17` / `0x18` / `0x29`).
///
/// Verified from `CBrb03DataSendCenter::ExecuteMission_Brb03_SetDecorativeLight`:
/// `[zone, (mode & 0x03) | ((sub_mode & 0x07) << 2) | ((extra & 0x07) << 5),
///   brightness, param_lo, param_hi, speed, r, g, b]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecorativeLightConfig {
    pub zone: u8,
    /// Bits 0..=1 of packed mode byte.
    pub mode: u8,
    /// Bits 2..=4 of packed mode byte.
    pub sub_mode: u8,
    /// Bits 5..=7 of packed mode byte.
    #[serde(default)]
    pub extra: u8,
    pub brightness: u8,
    pub param: u16,
    pub speed: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl DecorativeLightConfig {
    pub fn to_bytes(&self) -> [u8; 9] {
        let packed = (self.mode & 0x03) | ((self.sub_mode & 0x07) << 2) | ((self.extra & 0x07) << 5);
        let [p_lo, p_hi] = self.param.to_le_bytes();
        [
            self.zone,
            packed,
            self.brightness,
            p_lo,
            p_hi,
            self.speed,
            self.r,
            self.g,
            self.b,
        ]
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() != 9 {
            return Err(ProtocolError::InvalidPayloadLength {
                cmd: CommandId::GetDecorativeLight as u8,
                expected: "9",
                actual: bytes.len(),
            });
        }
        let packed = bytes[1];
        Ok(Self {
            zone: bytes[0],
            mode: packed & 0x03,
            sub_mode: (packed >> 2) & 0x07,
            extra: (packed >> 5) & 0x07,
            brightness: bytes[2],
            param: u16::from_le_bytes([bytes[3], bytes[4]]),
            speed: bytes[5],
            r: bytes[6],
            g: bytes[7],
            b: bytes[8],
        })
    }

    pub fn color_hex(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// BRB03 gear indicator light payload (8 bytes in `0x19` / `0x28`).
///
/// Verified from `CBrb03DataSendCenter::ExecuteMission_Brb03_SetGearLight`:
/// `[gear, mode, brightness, param_lo, param_hi, r, g, b]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GearLightConfig {
    pub gear: u8,
    pub mode: u8,
    pub brightness: u8,
    pub param: u16,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl GearLightConfig {
    pub fn to_bytes(&self) -> [u8; 8] {
        let [p_lo, p_hi] = self.param.to_le_bytes();
        [
            self.gear,
            self.mode,
            self.brightness,
            p_lo,
            p_hi,
            self.r,
            self.g,
            self.b,
        ]
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() != 8 {
            return Err(ProtocolError::InvalidPayloadLength {
                cmd: CommandId::GetGearLight as u8,
                expected: "8",
                actual: bytes.len(),
            });
        }
        Ok(Self {
            gear: bytes[0],
            mode: bytes[1],
            brightness: bytes[2],
            param: u16::from_le_bytes([bytes[3], bytes[4]]),
            r: bytes[5],
            g: bytes[6],
            b: bytes[7],
        })
    }

    pub fn color_hex(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// One anchor point on the BRB02 smart inverter cooling curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurvePoint {
    pub temp_c: u8,
    pub rpm: u16,
}

/// Cooling config payload for `0x24` / `0x25` / `0x26`.
///
/// Verified against live BRB02 v3.0.3 responses:
/// - Fixed: `A5 09 25 00 00 01 B0 04 2B` -> `flag=0, is_smart=0, gear=1, rpm=1200`
/// - Smart: `A5 13 26 00 01 01 14 B0 04 ...` -> `flag=0, is_smart=1, gear=1, points=[...]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoolingConfig {
    /// Fixed mode (`is_smart == 0`, 5-byte payload, 9-byte frame).
    Fixed { flag: u8, gear: u8, rpm: u16 },
    /// Smart inverter mode (`is_smart != 0`, 15-byte payload, 19-byte frame).
    /// Contains 4 `(temp_c: u8, rpm: u16_le)` anchor points (12 bytes total).
    SmartCurve {
        flag: u8,
        is_smart: u8,
        gear: u8,
        points: [CurvePoint; 4],
    },
}

impl CoolingConfig {
    pub fn gear(&self) -> u8 {
        match self {
            Self::Fixed { gear, .. } | Self::SmartCurve { gear, .. } => *gear,
        }
    }

    pub fn to_payload(&self) -> Vec<u8> {
        match self {
            Self::Fixed { flag, gear, rpm } => {
                let [s_lo, s_hi] = rpm.to_le_bytes();
                vec![*flag, 0x00, *gear, s_lo, s_hi]
            }
            Self::SmartCurve {
                flag,
                is_smart,
                gear,
                points,
            } => {
                let mut v = Vec::with_capacity(15);
                v.push(*flag);
                v.push(*is_smart);
                v.push(*gear);
                for pt in points {
                    v.push(pt.temp_c);
                    v.extend_from_slice(&pt.rpm.to_le_bytes());
                }
                v
            }
        }
    }

    pub fn from_payload(cmd: u8, payload: &[u8]) -> Result<Self, ProtocolError> {
        if payload.len() == 5 && payload[1] == 0 {
            Ok(Self::Fixed {
                flag: payload[0],
                gear: payload[2],
                rpm: u16::from_le_bytes([payload[3], payload[4]]),
            })
        } else if payload.len() == 15 && payload[1] != 0 {
            let mut points = [CurvePoint { temp_c: 0, rpm: 0 }; 4];
            for (i, pt) in points.iter_mut().enumerate() {
                let base = 3 + i * 3;
                *pt = CurvePoint {
                    temp_c: payload[base],
                    rpm: u16::from_le_bytes([payload[base + 1], payload[base + 2]]),
                };
            }
            Ok(Self::SmartCurve {
                flag: payload[0],
                is_smart: payload[1],
                gear: payload[2],
                points,
            })
        } else {
            Err(ProtocolError::InvalidPayloadLength {
                cmd,
                expected: "5 (fixed) or 15 (smart)",
                actual: payload.len(),
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemInfoItem {
    pub item_type: u8,
    pub value: u16,
}

/// Hardware LCD dimensions and default 3-slot coordinates verified from
/// `BlackSharkEquipmentBox.exe` (`0xC2 SetLcdShowPos`).
pub const LCD_SCREEN_WIDTH: u16 = 428;
pub const LCD_SCREEN_HEIGHT: u8 = 142;
pub const LCD_DEFAULT_SLOT_X: [u16; 3] = [10, 143, 276];
pub const LCD_DEFAULT_SLOT_Y: u8 = 100;

/// Verified `0xA4` long-packet framing constants for screensaver image upload (`0xC6`).
pub const LONG_FRAME_HEADER: u8 = 0xA4;
pub const LONG_FRAME_MAX_CHUNK: usize = 58;
pub const LCD_IMAGE_BYTE_LEN: usize = (LCD_SCREEN_WIDTH as usize) * (LCD_SCREEN_HEIGHT as usize) * 2;

/// Metadata payload for `SetScreensaverImageInfo (0xC4)` / `GetScreensaverImageInfo (0xC5)` (11 bytes).
///
/// Verified from `CBrb02DataSendCenter::brb02_set_screensaver_image_info`:
/// `[image_id_le (4B), file_size_le (4B), crc16_le (2B), slot (1B)]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreensaverImageInfo {
    pub image_id: u32,
    pub file_size: u32,
    pub crc16: u16,
    pub slot: u8,
}

impl ScreensaverImageInfo {
    pub fn to_bytes(&self) -> [u8; 11] {
        let id = self.image_id.to_le_bytes();
        let sz = self.file_size.to_le_bytes();
        let crc = self.crc16.to_le_bytes();
        [
            id[0], id[1], id[2], id[3], sz[0], sz[1], sz[2], sz[3], crc[0], crc[1], self.slot,
        ]
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() != 11 {
            return Err(ProtocolError::InvalidPayloadLength {
                cmd: CommandId::GetScreensaverImageInfo as u8,
                expected: "11",
                actual: bytes.len(),
            });
        }
        Ok(Self {
            image_id: u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            file_size: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            crc16: u16::from_le_bytes([bytes[8], bytes[9]]),
            slot: bytes[10],
        })
    }
}

/// Converts packed RGBA8888 pixels into Big-Endian RGB565 (`2` bytes per pixel),
/// matching `BlackSharkEquipmentBox.exe`'s `.bin` screensaver format (`0x174800..0x17487A`).
pub fn encode_rgba_to_rgb565_be(rgba: &[u8]) -> Result<Vec<u8>, ProtocolError> {
    if rgba.len() % 4 != 0 {
        return Err(ProtocolError::InvalidPayloadLength {
            cmd: CommandId::SendScreensaverImageData as u8,
            expected: "multiple of 4 bytes (RGBA8888)",
            actual: rgba.len(),
        });
    }
    let mut out = Vec::with_capacity((rgba.len() / 4) * 2);
    for px in rgba.chunks_exact(4) {
        let r = px[0] as u16;
        let g = px[1] as u16;
        let b = px[2] as u16;
        let rgb565 = ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3);
        out.extend_from_slice(&rgb565.to_be_bytes());
    }
    Ok(out)
}

/// Splits an arbitrary binary blob into verified `0xA4` long-packet frames (<= 64B each).
///
/// Verified from `CBrb02DataSendCenter::sendLongPackage` (`0x14EEF0..0x14F040`):
/// `[0xA4, (chunk.len()+6), seq_lo, seq_hi, cmd, chunk..., checksum]`,
/// where `seq = (total - i)` and the first packet sets bit `0x8000`.
pub fn build_long_packet_frames(cmd: u8, data: &[u8]) -> Vec<Vec<u8>> {
    if data.is_empty() {
        return Vec::new();
    }
    let chunks: Vec<&[u8]> = data.chunks(LONG_FRAME_MAX_CHUNK).collect();
    let total = chunks.len();
    let mut frames = Vec::with_capacity(total);
    for (i, chunk) in chunks.iter().enumerate() {
        let mut seq = (total - i) as u16;
        if i == 0 {
            seq |= 0x8000;
        }
        let len = (chunk.len() + 6) as u8;
        let [seq_lo, seq_hi] = seq.to_le_bytes();
        let mut frame = Vec::with_capacity(len as usize);
        frame.push(LONG_FRAME_HEADER);
        frame.push(len);
        frame.push(seq_lo);
        frame.push(seq_hi);
        frame.push(cmd);
        frame.extend_from_slice(chunk);
        let csum = compute_checksum(&frame);
        frame.push(csum);
        frames.push(frame);
    }
    frames
}

/// Builds the `0xC4` metadata header and `0xA4:0xC6` long-packet frames for uploading
/// a Big-Endian RGB565 screensaver image to the cooler LCD.
pub fn build_screensaver_upload(
    image_id: u32,
    rgb565_be: &[u8],
    slot: u8,
) -> (ScreensaverImageInfo, Vec<Vec<u8>>) {
    let info = ScreensaverImageInfo {
        image_id,
        file_size: rgb565_be.len() as u32,
        crc16: compute_crc16_xmodem(rgb565_be),
        slot,
    };
    let frames = build_long_packet_frames(CommandId::SendScreensaverImageData as u8, rgb565_be);
    (info, frames)
}

/// Verified `SetLcdShowPos (0xC2)` metric IDs (`checkBox*` in `dialogBRB02Functions_Screen_Param_Option`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum LcdMetricKind {
    CpuTemp = 0,
    CpuLoad = 1,
    GpuTemp = 2,
    GpuLoad = 3,
    FanRpm = 4,
    MemoryUsage = 5,
    DiskUsage = 6,
    TimeMinutes = 7,
}

impl LcdMetricKind {
    pub fn from_u8(val: u8) -> Option<Self> {
        match val {
            0 => Some(Self::CpuTemp),
            1 => Some(Self::CpuLoad),
            2 => Some(Self::GpuTemp),
            3 => Some(Self::GpuLoad),
            4 => Some(Self::FanRpm),
            5 => Some(Self::MemoryUsage),
            6 => Some(Self::DiskUsage),
            7 => Some(Self::TimeMinutes),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LcdShowItem {
    pub pos: u8,
    pub value: u16,
    pub extra: u8,
}

impl LcdShowItem {
    /// Creates an LCD display item placing `metric` at hardware coordinates `(x, y)`.
    pub fn at(metric: LcdMetricKind, x: u16, y: u8) -> Self {
        Self {
            pos: metric as u8,
            value: x.min(LCD_SCREEN_WIDTH),
            extra: y.min(LCD_SCREEN_HEIGHT),
        }
    }

    /// Creates an LCD display item placed in standard slot `0..=2` (`x = 10 / 143 / 276, y = 100`).
    pub fn from_slot(metric: LcdMetricKind, slot_index: usize) -> Self {
        let x = LCD_DEFAULT_SLOT_X
            .get(slot_index)
            .copied()
            .unwrap_or(LCD_DEFAULT_SLOT_X[LCD_DEFAULT_SLOT_X.len() - 1]);
        Self::at(metric, x, LCD_DEFAULT_SLOT_Y)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    GetFirmwareVersion,
    GetRgbLightingSwitch,
    SetRgbLightingSwitch(bool),
    GetCurRgbLightingEffects,
    GetAnyRgbLightingEffects { mode: u8, sub_mode: u8 },
    SetRgbLightingEffects(RgbEffectConfig),
    IssueAudioSpectrumLevel(u8),
    SetDecorativeLight(DecorativeLightConfig),
    GetDecorativeLight { zone: u8, mode: u8, sub_mode: u8 },
    GetCurDecorativeLight,
    SetGearLight(GearLightConfig),
    GetGearLight { gear: u8, mode: u8 },
    SetFanSwitch(bool),
    GetCoolingSource,
    SetCoolingSource(u8),
    GetCurCoolingConfig,
    /// Query a stored cooling preset. Wire payload is `[is_smart (0|1), gear (1..=4)]`.
    GetAnyCoolingConfig { is_smart: u8, gear: u8 },
    SetCoolingConfig(CoolingConfig),
    SetDeviceSwitch(u8),
    GetLcdScreenSwitch,
    SetLcdScreenSwitch(bool),
    SetLcdShowPos { flag: u8, items: Vec<LcdShowItem> },
    SetScreensaverImageInfo(ScreensaverImageInfo),
    GetScreensaverImageInfo,
    IssueSystemInfo(Vec<SystemInfoItem>),
    RestoreFactorySettings,
    Raw { cmd: u8, payload: Vec<u8> },
}

impl Request {
    #[allow(clippy::too_many_arguments)]
    pub fn issue_system_snapshot(
        cpu_temp: u16,
        cpu_load: u16,
        gpu_temp: u16,
        gpu_load: u16,
        mem_pct: u16,
        disk_pct: u16,
        hour: u8,
        minute: u8,
    ) -> Self {
        let time_minutes = (hour as u16) * 60 + (minute as u16);
        Self::IssueSystemInfo(vec![
            SystemInfoItem {
                item_type: SystemInfoKind::CpuTemp as u8,
                value: cpu_temp,
            },
            SystemInfoItem {
                item_type: SystemInfoKind::CpuLoad as u8,
                value: cpu_load,
            },
            SystemInfoItem {
                item_type: SystemInfoKind::GpuTemp as u8,
                value: gpu_temp,
            },
            SystemInfoItem {
                item_type: SystemInfoKind::GpuLoad as u8,
                value: gpu_load,
            },
            SystemInfoItem {
                item_type: SystemInfoKind::MemoryUsage as u8,
                value: mem_pct,
            },
            SystemInfoItem {
                item_type: SystemInfoKind::DiskUsage as u8,
                value: disk_pct,
            },
            SystemInfoItem {
                item_type: SystemInfoKind::TimeMinutes as u8,
                value: time_minutes,
            },
        ])
    }

    pub fn set_lcd_slots(flag: u8, slots: &[LcdMetricKind]) -> Self {
        let items = slots
            .iter()
            .enumerate()
            .map(|(i, &metric)| LcdShowItem::from_slot(metric, i))
            .collect();
        Self::SetLcdShowPos { flag, items }
    }

    pub fn to_frame(&self) -> Frame {
        match self {
            Self::GetFirmwareVersion => Frame::new(CommandId::GetFirmwareVersion as u8, vec![]),
            Self::GetRgbLightingSwitch => {
                Frame::new(CommandId::GetRgbLightingSwitch as u8, vec![])
            }
            Self::SetRgbLightingSwitch(on) => {
                Frame::new(CommandId::SetRgbLightingSwitch as u8, vec![u8::from(*on)])
            }
            Self::GetCurRgbLightingEffects => {
                Frame::new(CommandId::GetCurRgbLightingEffects as u8, vec![])
            }
            Self::GetAnyRgbLightingEffects { mode, sub_mode } => {
                let b = ((sub_mode & 0x0F) << 4) | (mode & 0x0F);
                Frame::new(CommandId::GetAnyRgbLightingEffects as u8, vec![b])
            }
            Self::SetRgbLightingEffects(cfg) => Frame::new(
                CommandId::SetRgbLightingEffects as u8,
                cfg.to_bytes().to_vec(),
            ),
            Self::IssueAudioSpectrumLevel(level) => {
                Frame::new(CommandId::IssueAudioSpectrumLevel as u8, vec![*level])
            }
            Self::SetDecorativeLight(cfg) => Frame::new(
                CommandId::SetDecorativeLight as u8,
                cfg.to_bytes().to_vec(),
            ),
            Self::GetDecorativeLight {
                zone,
                mode,
                sub_mode,
            } => {
                let packed = (mode & 0x03) | ((sub_mode & 0x07) << 2);
                Frame::new(CommandId::GetDecorativeLight as u8, vec![*zone, packed])
            }
            Self::GetCurDecorativeLight => {
                Frame::new(CommandId::GetCurDecorativeLight as u8, vec![])
            }
            Self::SetGearLight(cfg) => Frame::new(
                CommandId::SetGearLight as u8,
                cfg.to_bytes().to_vec(),
            ),
            Self::GetGearLight { gear, mode } => {
                Frame::new(CommandId::GetGearLight as u8, vec![*gear, *mode])
            }
            Self::SetFanSwitch(on) => {
                Frame::new(CommandId::SetFanSwitch as u8, vec![u8::from(*on)])
            }
            Self::GetCoolingSource => Frame::new(CommandId::GetCoolingSource as u8, vec![]),
            Self::SetCoolingSource(src) => Frame::new(CommandId::SetCoolingSource as u8, vec![*src]),
            Self::GetCurCoolingConfig => Frame::new(CommandId::GetCurCoolingConfig as u8, vec![]),
            Self::GetAnyCoolingConfig { is_smart, gear } => {
                Frame::new(CommandId::GetAnyCoolingConfig as u8, vec![*is_smart, *gear])
            }
            Self::SetCoolingConfig(cfg) => {
                Frame::new(CommandId::SetCoolingConfig as u8, cfg.to_payload())
            }
            Self::SetDeviceSwitch(mode) => {
                Frame::new(CommandId::SetDeviceSwitch as u8, vec![*mode])
            }
            Self::GetLcdScreenSwitch => Frame::new(CommandId::GetLcdScreenSwitch as u8, vec![]),
            Self::SetLcdScreenSwitch(on) => {
                Frame::new(CommandId::SetLcdScreenSwitch as u8, vec![u8::from(*on)])
            }
            Self::SetLcdShowPos { flag, items } => {
                let mut payload = Vec::with_capacity(3 + items.len() * 4);
                payload.push(0x00);
                payload.push(*flag);
                payload.push(items.len() as u8);
                for it in items {
                    payload.push(it.pos);
                    payload.extend_from_slice(&it.value.to_le_bytes());
                    payload.push(it.extra);
                }
                Frame::new(CommandId::SetLcdShowPos as u8, payload)
            }
            Self::SetScreensaverImageInfo(info) => Frame::new(
                CommandId::SetScreensaverImageInfo as u8,
                info.to_bytes().to_vec(),
            ),
            Self::GetScreensaverImageInfo => {
                Frame::new(CommandId::GetScreensaverImageInfo as u8, vec![])
            }
            Self::IssueSystemInfo(items) => {
                let mut payload = Vec::with_capacity(1 + items.len() * 3);
                payload.push(items.len() as u8);
                for it in items {
                    payload.push(it.item_type);
                    payload.extend_from_slice(&it.value.to_le_bytes());
                }
                Frame::new(CommandId::IssueSystemInfo as u8, payload)
            }
            Self::RestoreFactorySettings => {
                Frame::new(CommandId::RestoreFactorySettings as u8, vec![])
            }
            Self::Raw { cmd, payload } => Frame::new(*cmd, payload.clone()),
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        self.to_frame().encode()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Response {
    FirmwareVersion(String),
    /// Live heartbeat pushed every ~1s on `0x06` (padded to 64 bytes with `0x00`).
    /// Observed BRB02 v3.0.3 payload: `[rpm_lo, rpm_hi, status_flag]`.
    Heartbeat {
        rpm: u16,
        status: Option<u8>,
    },
    RgbSwitch(bool),
    RgbEffect(RgbEffectConfig),
    DecorativeLight(DecorativeLightConfig),
    GearLight(GearLightConfig),
    FanSwitch(bool),
    CoolingSource(u8),
    CoolingConfig(CoolingConfig),
    LcdSwitch(bool),
    ScreensaverImageInfo(ScreensaverImageInfo),
    Ack {
        cmd: u8,
        status: u8,
    },
    Unknown {
        cmd: u8,
        payload: Vec<u8>,
    },
}

impl Response {
    pub fn from_frame(frame: Frame) -> Result<Self, ProtocolError> {
        let p = &frame.payload;
        match frame.cmd {
            0x01 => {
                let trimmed = p.split(|&b| b == 0).next().unwrap_or(p);
                let s = std::str::from_utf8(trimmed)
                    .map_err(|_| ProtocolError::InvalidString)?
                    .to_string();
                Ok(Self::FirmwareVersion(s))
            }
            0x06 => match p.len() {
                2 => Ok(Self::Heartbeat {
                    rpm: u16::from_le_bytes([p[0], p[1]]),
                    status: None,
                }),
                3 => Ok(Self::Heartbeat {
                    rpm: u16::from_le_bytes([p[0], p[1]]),
                    status: Some(p[2]),
                }),
                _ => Err(ProtocolError::InvalidPayloadLength {
                    cmd: 0x06,
                    expected: "2 or 3",
                    actual: p.len(),
                }),
            },
            0x10 | 0x12 | 0x17 | 0x19 | 0x20 | 0x22 | 0x24 | 0x27 | 0xC0 | 0xC2 | 0xC4 | 0xC6 | 0x05 | 0xF0 => {
                if p.len() == 1 {
                    // BRB02/BRB03 write commands return a 1-byte status ACK (0x00 = OK),
                    // NOT the boolean switch state; read states come from 0x11 / 0xC1.
                    Ok(Self::Ack {
                        cmd: frame.cmd,
                        status: p[0],
                    })
                } else if frame.cmd == 0x24 && (p.len() == 5 || p.len() == 15) {
                    Ok(Self::CoolingConfig(CoolingConfig::from_payload(0x24, p)?))
                } else if frame.cmd == 0x12 && p.len() == 8 {
                    Ok(Self::RgbEffect(RgbEffectConfig::from_bytes(p)?))
                } else if frame.cmd == 0x17 && p.len() == 9 {
                    Ok(Self::DecorativeLight(DecorativeLightConfig::from_bytes(p)?))
                } else if frame.cmd == 0x19 && p.len() == 8 {
                    Ok(Self::GearLight(GearLightConfig::from_bytes(p)?))
                } else if frame.cmd == 0xC4 && p.len() == 11 {
                    Ok(Self::ScreensaverImageInfo(ScreensaverImageInfo::from_bytes(p)?))
                } else if p.is_empty() {
                    Ok(Self::Ack {
                        cmd: frame.cmd,
                        status: 0,
                    })
                } else {
                    Err(ProtocolError::InvalidPayloadLength {
                        cmd: frame.cmd,
                        expected: "1",
                        actual: p.len(),
                    })
                }
            }
            0x11 => {
                if p.len() == 1 {
                    Ok(Self::RgbSwitch(p[0] != 0))
                } else {
                    Err(ProtocolError::InvalidPayloadLength {
                        cmd: 0x11,
                        expected: "1",
                        actual: p.len(),
                    })
                }
            }
            0x13 | 0x14 => Ok(Self::RgbEffect(RgbEffectConfig::from_bytes(p)?)),
            0x18 | 0x29 => Ok(Self::DecorativeLight(DecorativeLightConfig::from_bytes(p)?)),
            0x28 => Ok(Self::GearLight(GearLightConfig::from_bytes(p)?)),
            0x23 => {
                if p.len() == 1 {
                    Ok(Self::CoolingSource(p[0]))
                } else {
                    Err(ProtocolError::InvalidPayloadLength {
                        cmd: 0x23,
                        expected: "1",
                        actual: p.len(),
                    })
                }
            }
            0x25 | 0x26 => Ok(Self::CoolingConfig(CoolingConfig::from_payload(
                frame.cmd, p,
            )?)),
            0xC1 => {
                if p.len() == 1 {
                    Ok(Self::LcdSwitch(p[0] != 0))
                } else {
                    Err(ProtocolError::InvalidPayloadLength {
                        cmd: 0xC1,
                        expected: "1",
                        actual: p.len(),
                    })
                }
            }
            0xC5 => Ok(Self::ScreensaverImageInfo(ScreensaverImageInfo::from_bytes(p)?)),
            cmd => Ok(Self::Unknown {
                cmd,
                payload: frame.payload,
            }),
        }
    }
}
