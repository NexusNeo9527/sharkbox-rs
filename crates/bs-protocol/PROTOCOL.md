# Black Shark BRB02 Cooler Pro — Verified Wire Protocol (`0xA5`)

This document captures the protocol reverse-engineered from `<BlackSharkEquipmentBox>\Brb02CoolerComm.dll` and **verified live (read-only)** against a connected `BS BRB02 Cooler Pro` running firmware **`3.0.3`** over native 64-bit Windows WinRT BLE GATT.

---

## 1. Transport Identifiers

### BLE GATT
- **Device Name**: `BS BRB02 Cooler Pro` (BRB03: `BS BRB03 Cooler`)
- **Primary Service UUID**: `0000ae30-0000-1000-8000-00805f9b34fb`
- **All discovered characteristics on `AE30`** (live capture):

| Characteristic UUID | Flags | Properties | Role |
| :--- | :--- | :--- | :--- |
| `0000ae01-0000-1000-8000-00805f9b34fb` | `0x0004` | `WriteWithoutResponse` | Unused by BRB02 service |
| `0000ae02-0000-1000-8000-00805f9b34fb` | `0x0010` | `Notify` | Unused by BRB02 service |
| `0000ae03-0000-1000-8000-00805f9b34fb` | `0x0004` | `WriteWithoutResponse` | Unused by BRB02 service |
| **`0000ae04-0000-1000-8000-00805f9b34fb`** | `0x0010` | **`Notify`** | **RX (device → host)** |
| `0000ae05-0000-1000-8000-00805f9b34fb` | `0x0020` | `Indicate` | Unused by BRB02 service |
| **`0000ae10-0000-1000-8000-00805f9b34fb`** | `0x000A` | **`Read`, `Write`** | **TX (host → device, `WriteWithResponse`)** |

> **Important (exclusivity):** When the official `BlackSharkEquipmentBox.exe` or `Brb02Service.exe` is running, Windows WinRT returns `GattOpenStatus::SharingViolation (4)` on `OpenAsync(SharedReadAndWrite)` and `GattCommunicationStatus::AccessDenied (3)` on characteristic discovery. Both official processes must be stopped before connecting.

### USB Interrupt (implemented in `bs-transport::usb_hid`)
- **VID**: `0xE2B7`
- **PID (BRB02)**: `0x7001`
- **PID (BRB03)**: `0x7002`
- **Windows Driver**: Native inbox `HIDClass` (`input.inf:HID_DEVICE_UPR:FF00-FFFF,HID_Raw_Inst.NT`) — vendor-defined HID Usage Page `0xFF00..=0xFFFF`. No Zadig or external `libusb-1.0.dll` required.
- **HID Report Framing**: Fixed 65-byte (`0x41`) interrupt reports: `[0x00 (Report ID 0), <up to 64 bytes of 0xA5 frame>, <0x00 padding>]`. Multi-chunk payloads split across 64-byte chunks; trailing `0x00` padding is stripped cleanly by `FrameDecoder`.

---

## 2. Frame Format & Asymmetric Checksums

```text
Byte 0:         0xA5      (Header)
Byte 1:         LEN       (Total frame length including header and checksum, >= 4)
Byte 2:         CMD       (Command ID)
Byte 3..LEN-2:  PAYLOAD   (LEN - 4 bytes)
Byte LEN-1:     CHECKSUM  (See rule below!)
```

### Verified Checksum Discovery (Critical!)
Live hardware testing revealed that BRB02 v3.0.3 uses **two different 1-byte checksums**:
1. **Host → Device (TX)** and **Heartbeat Notify (`0x06`, RX)**:
   - **8-bit wrapping additive sum** of `bytes[0..LEN-1]`:
     ```text
     checksum = sum(bytes[0..LEN-1]) & 0xFF
     ```
2. **Device → Host (RX) query responses** (`0x01`, `0x11`, `0x13`, `0x23`, `0x25`, `0x26`, `0xC1`):
   - **Low byte of `CRC-16/XMODEM`** (`poly = 0x1021`, `init = 0x0000`, `refin = false`, `refout = false`, `xorout = 0x0000`):
     ```text
     checksum = crc16_xmodem(bytes[0..LEN-1]) & 0xFF
     ```

Additionally, `0x06` heartbeat notifications arrive **zero-padded to 64 bytes** (`A5 07 06 46 05 01 FE 00 ... 00`). `FrameDecoder` strips inter-frame `0x00` padding cleanly.

---

## 3. Command Table

| Cmd | Name | Direction / Length | Payload & Notes |
| :--- | :--- | :--- | :--- |
| `0x01` | `GetFirmwareVersion` | TX `4B` / RX `9B` | RX: ASCII version string (e.g. `"3.0.3"`) |
| `0x06` | `FirmwareHeartBeatNotify` | RX `7B` (64B padded) | `[rpm_lo, rpm_hi, status_flag]` pushed every ~1.0s |
| `0x07` | `IssueSystemInfo` | TX variable | `[count, (item_type_u8, val_le_u16) * count]` |
| `0x10` | `SetRgbLightingSwitch` | TX `5B` | `[on: 0\|1]` |
| `0x11` | `GetRgbLightingSwitch` | TX `4B` / RX `5B` | `[on: 0\|1]` |
| `0x12` | `SetRgbLightingEffects` | TX `12B` | `[(sub<<4)\|mode, param_u16_le, brightness, speed, r, g, b]` |
| `0x13` | `GetCurRgbLightingEffects` | TX `4B` / RX `12B` | Same 8-byte layout as `0x12` |
| `0x14` | `GetAnyRgbLightingEffects` | TX `5B` / RX `12B` | TX: `[(sub<<4)\|mode]`; RX: same 8-byte layout |
| `0x17` | `SetDecorativeLight` *(BRB03)* | TX `13B` | `[zone, (mode&0x03)\|((sub&0x07)<<2)\|((extra&0x07)<<5), brightness, param_lo, param_hi, speed, r, g, b]` |
| `0x18` | `GetDecorativeLight` *(BRB03)* | TX `6B` / RX `13B` | TX: `[zone, (mode&0x03)\|((sub&0x07)<<2)]`; RX: 9-byte decorative light layout |
| `0x19` | `SetGearLight` *(BRB03)* | TX `12B` | `[gear, mode, brightness, param_lo, param_hi, r, g, b]` |
| `0x20` | `SetFanSwitch` | TX `5B` | `[on: 0\|1]` |
| `0x22` | `SetCoolingSource` | TX `5B` | `[source: u8]` |
| `0x23` | `GetCoolingSource` | TX `4B` / RX `5B` | `[source: u8]` |
| `0x24` | `SetCoolingConfig` | TX `9B` / `19B` | Fixed (`9B`): `[flag, 0x00, gear, rpm_lo, rpm_hi]`; Smart (`19B`): `[flag, 0x01, gear, (temp_c, rpm_lo, rpm_hi)*4]` |
| `0x25` | `GetCurCoolingConfig` | TX `4B` / RX `9B\|19B` | Same payload as `0x24` |
| `0x26` | `GetAnyCoolingConfig` | TX `6B` / RX `9B\|19B` | TX observed: `[is_smart (0\|1), gear (1..=4)]` (see note below) |
| `0x27` | `SetDeviceSwitch` | TX `5B` | Smart start/stop mode `[mode: u8]` |
| `0x28` | `GetGearLight` *(BRB03)* | TX `6B` / RX `12B` | TX: `[gear, mode]`; RX: 8-byte gear light layout |
| `0x29` | `GetCurDecorativeLight` *(BRB03)* | TX `4B` / RX `13B` | RX: 9-byte active decorative light layout |
| `0xC0` | `SetLcdScreenSwitch` | TX `5B` | `[on: 0\|1]` |
| `0xC1` | `GetLcdScreenSwitch` | TX `4B` / RX `5B` | `[on: 0\|1]` |
| `0xC2` | `SetLcdShowPos` | TX variable | `[0x00, flag, count, (metric_id, x_le_u16, y_u8) * count]` |
| `0xF0` | `RestoreFactorySettings` | TX `4B` | Empty payload (destructive — not run during tests) |

---

## 4. Live Captured Traces (`BS BRB02 Cooler Pro`, FW `3.0.3`)

Captured via `bs-cli info --listen-secs 3` (strictly read-only):

| Command | Raw TX / RX Hex | Checksum Check | Decoded Value |
| :--- | :--- | :--- | :--- |
| `0x01` GetFirmwareVersion | TX `A5 04 01 AA`<br>RX `A5 09 01 33 2E 30 2E 33 6F` | TX sum=`0xAA`<br>RX xmodem=`0x316F` (`lo=0x6F`) | `FirmwareVersion("3.0.3")` |
| `0x06` Heartbeat (~1s interval) | RX `A5 07 06 46 05 01 FE 00 ...` (64B) | RX sum=`0xFE` | `Heartbeat { rpm: 1350, status: Some(1) }` |
| `0x25` GetCurCoolingConfig | TX `A5 04 25 CE`<br>RX `A5 09 25 00 00 01 B0 04 2B` | RX xmodem=`0xFA2B` (`lo=0x2B`) | `Fixed { gear: 0, extra: 1, speed: 1200 }` |
| `0x23` GetCoolingSource | TX `A5 04 23 CC`<br>RX `A5 05 23 00 76` | RX xmodem=`0xEE76` (`lo=0x76`) | `CoolingSource(0)` |
| `0x11` GetRgbLightingSwitch | TX `A5 04 11 BA`<br>RX `A5 05 11 00 81` | RX xmodem=`0x8D81` (`lo=0x81`) | `RgbSwitch(false)` |
| `0x13` GetCurRgbLightingEffects | TX `A5 04 13 BC`<br>RX `A5 0C 13 11 BE 0A 50 0A FF 00 00 79` | RX xmodem=`0xBD79` (`lo=0x79`) | `mode=1, sub_mode=1, param=2750, brightness=80, speed=10, #FF0000` |
| `0xC1` GetLcdScreenSwitch | TX `A5 04 C1 6A`<br>RX `A5 05 C1 01 87` | RX xmodem=`0x8887` (`lo=0x87`) | `LcdSwitch(true)` |
| `0x26` Query `(0x00, 0x01)` | TX `A5 06 26 00 01 D2`<br>RX `A5 09 26 00 00 01 B0 04 CB` | RX xmodem=`0x34CB` (`lo=0xCB`) | `Fixed { gear: 0, extra: 1, speed: 1200 }` |
| `0x26` Query `(0x01, 0x01)` | TX `A5 06 26 01 01 D3`<br>RX `A5 13 26 00 01 01 14 B0 04 28 E8 05 3C 56 08 50 C4 0A C8` | RX xmodem=`0xA1C8` (`lo=0xC8`) | `SmartCurve { points: [(20℃, 1200), (40℃, 1512), (60℃, 2134), (80℃, 2756)] }` |

### Live Verification Complete (`verify-live`)
1. **`0x26` parameter order — CONFIRMED**: wire payload is `[is_smart (0|1), gear (1..=4)]`, and cooling config bytes `[b3, b4, b5]` are `[flag, is_smart, gear_1based]`.
   - Factory Fixed presets read from BRB02 v3.0.3:
     - Gear 1 (`低噪`): **`1200 RPM`**
     - Gear 2 (`平衡`): **`2134 RPM`**
     - Gear 3 (`强效`): **`3067 RPM`**
     - Gear 4 (`超频`): **`3534 RPM`**
   - Factory Smart Curve presets read from BRB02 v3.0.3:
     - Gear 1: `20℃→1200`, `40℃→1512`, `60℃→2134`, `80℃→2756`
     - Gear 2: `20℃→1512`, `40℃→2134`, `60℃→2756`, `80℃→3378`
     - Gear 3: `20℃→1823`, `40℃→2445`, `60℃→3378`, `80℃→4000`
     - Gear 4: `20℃→2134`, `40℃→3067`, `60℃→4000`, `80℃→4000`
2. **Write commands — CONFIRMED LIVE**:
   - `0x24 SetCoolingConfig` (`Fixed { flag: 0, gear: 2, rpm: 1600 }`): `0x25` readback matched immediately; live `0x06` heartbeat tachometer ramped **`1200 → 1320 → 1470 → 1620 RPM`**. Restored to Gear 1 (`1200 RPM`).
   - `0x10 SetRgbLightingSwitch`: toggled `false → true` (`0x11` readback = `true`), restored `true → false` (`0x11` readback = `false`).
   - `0x07 IssueSystemInfo`: verified item IDs from `Brb02Service.exe` (`0=CpuTemp, 1=CpuLoad, 2=GpuTemp, 3=GpuLoad, 5=MemoryUsage, 6=DiskUsage, 7=TimeMinutes`) and pushed live snapshot (`GPU=40℃, RAM=68%, 13:04`).
3. **USB HID Interrupt transport (`bs-transport::usb_hid`)**: Implemented using native Windows SetupAPI + HID (`Win32_Devices_HumanInterfaceDevice`, overlapped I/O) for `VID=0xE2B7`, `PID=0x7001` (BRB02) / `PID=0x7002` (BRB03), reusing `bs-protocol` directly.

---

## 5. LCD Layout Coordinates (`0xC2 SetLcdShowPos`)

Verified from `BlackSharkEquipmentBox.exe` (`dialogBRB02Functions_Screen_Param_Option` / `CBrb02DataSendCenter::ExecuteMission_Brb02_SetLcdShowPos`):

- **Hardware Resolution**: `428 × 142 px`
- **Standard 3-Slot Row**: `flag = 0x00`, `X = [10, 143, 276]`, `Y = 100`
- **Metric IDs (`LcdMetricKind`)**:

| ID | Variant | Label |
| :--- | :--- | :--- |
| `0` | `CpuTemp` | CPU Temperature |
| `1` | `CpuLoad` | CPU Usage (%) |
| `2` | `GpuTemp` | GPU Temperature |
| `3` | `GpuLoad` | GPU Usage (%) |
| `4` | `FanRpm` | Fan Speed (RPM) |
| `5` | `MemoryUsage` | RAM Usage (%) |
| `6` | `DiskUsage` | Disk Usage (%) |
| `7` | `TimeMinutes` | Local Time (`HH:MM`) |

Example frame for official default `[CpuTemp, CpuLoad, TimeMinutes]`:
`A5 13 C2 00 00 03  00 0A 00 64  01 8F 00 64  07 14 01 64  <sum>`

---

## 6. BRB03 Lighting Extensions

Verified from `BlackSharkEquipmentBox.exe` (`CBrb03DataSendCenter`) and `Brb03Service.exe` (same `AE30` / `AE10` / `AE04` GATT UUIDs and `0xA5` frame codec as BRB02):

- **Decorative Strip (`0x17 SetDecorativeLight` / `0x18 GetDecorativeLight` / `0x29 GetCurDecorativeLight`)**:
  9-byte payload: `[zone, (mode & 0x03) | ((sub_mode & 0x07) << 2) | ((extra & 0x07) << 5), brightness, param_lo, param_hi, speed, r, g, b]`.
- **Gear Indicator Light (`0x19 SetGearLight` / `0x28 GetGearLight`)**:
  8-byte payload: `[gear, mode, brightness, param_lo, param_hi, r, g, b]`.

---

## 7. AudioSync Spectrum (`0x15`) & Screensaver Image Upload (`0xC4` / `0xC5` / `0xA4:0xC6`)

Verified from `BlackSharkEquipmentBox.exe` (`CAudioSpectrumMonitor`, `brb02_set_screensaver_image_info`, `sendLongPackage`):

### Audio Spectrum Level (`0x15 IssueAudioSpectrumLevel`)
- **Frame**: `A5 05 15 <level: 0..=100> <sum>` (host → device, sent ~50ms cadence when RGB `mode = 7`).
- **Silence Gate**: Official `CAudioSpectrumMonitor` computes RMS on 16-bit equivalent scale (`rms * 32768.0 <= 100.0` → `0`).

### Screensaver Wallpaper Metadata (`0xC4` / `0xC5`)
- **TX `0xC4 SetScreensaverImageInfo` (15B frame, 11B payload)**:
  `[image_id_le (4B), file_size_le (4B), crc16_xmodem_le (2B), slot (1B)]`
- **TX `0xC5 GetScreensaverImageInfo` (4B frame) / RX (15B frame, 11B payload)**:
  Returns active slot metadata (`ScreensaverImageInfo`).

### Long-Packet Data Stream (`0xA4` header, `cmd = 0xC6`)
- **Pixel Format**: `428 × 142` raw **RGB565 Big-Endian** (`121,552` bytes; no header).
- **Packet Layout** (`<= 64` bytes per frame, `58`-byte max data chunk):
  ```text
  Byte 0:        0xA4               (Long-packet header)
  Byte 1:        LEN                (chunk.len() + 6)
  Byte 2..3:     SEQ (u16 LE)       (countdown total..=1; first frame sets bit 0x8000)
  Byte 4:        0xC6               (SendScreensaverImageData)
  Byte 5..LEN-2: CHUNK              (up to 58 bytes of RGB565 BE data)
  Byte LEN-1:    CHECKSUM           (8-bit wrapping additive sum)
  ```
