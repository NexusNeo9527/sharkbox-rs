<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128.png" width="88" alt="SharkBox RS Logo" />

<h1>SharkBox RS</h1>

<p><strong>Lightweight, zero-service open-source control center for smart laptop coolers</strong><br />Multi-brand cooler discovery, official gear sync & customization, draggable fan curves, per-app auto rules, RGB audio sync & custom LCD wallpapers</p>

<p>
  <a href="https://github.com/NexusNeo9527/sharkbox-rs/releases/latest"><img src="https://img.shields.io/github/v/release/NexusNeo9527/sharkbox-rs?style=flat-square&color=12b886&label=Release" alt="Latest Release" /></a>
  <a href="https://github.com/NexusNeo9527/sharkbox-rs/releases"><img src="https://img.shields.io/github/downloads/NexusNeo9527/sharkbox-rs/total?style=flat-square&color=228be6&label=Downloads" alt="Downloads" /></a>
  <a href="https://www.microsoft.com/windows"><img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6?style=flat-square&logo=windows" alt="Windows 10/11 x64" /></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-12b886?style=flat-square" alt="MIT License" /></a>
</p>

<p>
  <a href="./README.md">简体中文</a> · <strong>English</strong>
</p>

<p>
  <a href="#download--install">Download</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#features">Features</a> ·
  <a href="#supported-hardware">Hardware</a> ·
  <a href="#faq">FAQ</a>
</p>

</div>

---

## Screenshots

<p align="center">
  <img src=".github/assets/dashboard.png" alt="SharkBox RS Overview" width="100%" />
</p>

| Fan Curves | App Rules & Diagnostics | RGB & LCD |
| :---: | :---: | :---: |
| <img src=".github/assets/curves.png" alt="Fan Curves" /> | <img src=".github/assets/rules.png" alt="App Rules & Diagnostics" /> | <img src=".github/assets/lighting.png" alt="RGB & LCD" /> |

---

## Download & Install

Grab the latest build from [**GitHub Releases**](https://github.com/NexusNeo9527/sharkbox-rs/releases/latest):

| Package | File Pattern | Best For |
| :--- | :--- | :--- |
| **NSIS Installer (Recommended)** | `SharkBox.RS_*_x64-setup.exe` | Bilingual setup wizard with shortcuts & clean uninstaller |
| **MSI Installer** | `SharkBox.RS_*_x64_en-US.msi` | Standard Windows Installer for deployment or silent install |
| **Portable Single File** | `sharkbox-desktop.exe` | Run immediately with zero installation |
| **Checksums** | `SHA256SUMS.txt` | Verify download integrity |

### Quick Start

1. **Close the official app**: Before connecting over Bluetooth, exit Black Shark Equipment Box (or click **Release & Reconnect** in the top conflict banner).
2. **Connect your cooler**: Plug in USB or enable Bluetooth. SharkBox RS discovers and connects automatically; you can also switch devices under **Settings → Scan Coolers**.
3. **Customize**: Pin your everyday default gear (e.g. Gear 2) under **App Rules**, bind games to Gear 3, or customize fan curves and LCD wallpapers.

---

## Why SharkBox RS?

| Comparison | Official Black Shark App | SharkBox RS |
| :--- | :--- | :--- |
| Size | **~731 MB** (Qt5 WebEngine + logs + helpers) | **~16 MB** single executable |
| Architecture | 32-bit UI + 64-bit BLE proxy + .NET helpers | Native 64-bit app |
| Background Services | 3 Windows services | **0 extra services** (single-instance tray app) |
| Idle Tray Memory | Typically 150+ MB | **~20 MB** (destroys WebView2 when closed to tray or launched minimized, leaving pure Rust backend) |
| Temperature Telemetry | Periodic `powershell.exe` polling | Native `NVML` / `Lenovo WMI` / `HWiNFO64` / `ACPI` |
| Cooler Compatibility | Black Shark only | Multi-brand cooler discovery |
| Gear RPMs | Fixed | Live firmware sync + per-brand presets + user customization |
| Cooling Control | Fixed presets | Draggable curves with hysteresis & ramp limits |
| Per-App Automation | None | Global AC/Battery defaults + rule engine + inline pickers |
| Themes & Languages | Dark only | Precision Instrument Dark / Light themes, one-click sidebar theme & language switch |

---

## Features

### Multi-Brand Cooler Discovery
- **Focused cooler discovery**: Automatically discovers connected USB HID and Bluetooth smart coolers without cluttering the list.
- **Extensible driver support**: Built-in support for Black Shark (`BRB02` / `BRB03`) and generic JieLi `AE30` Bluetooth coolers. Unrecognized smart coolers are listed as candidates with a one-click **Copy Device Fingerprint** button for reporting.
- **Seamless USB / BLE hot-switching**: Automatically switches between wired USB and Bluetooth when you plug or unplug the cable, and remembers your preferred cooler.
- **Capability-adaptive UI**: Tachometer scale, gear buttons, and RGB/LCD sections automatically adapt to the connected cooler's capabilities.

### Official Gear Sync & Customization
- **Live firmware gear sync**: Automatically reads factory fixed-gear RPMs directly from supported coolers on connect, matching the official toolbox. Also includes a one-click **Sync Firmware** button.
- **Per-brand default presets**: Tailored defaults for Black Shark, Flydigi, Razer, RedMagic, Llano, IETS, MEMO, and generic JieLi coolers, with safe universal fallbacks.
- **Per-model customization**: Fine-tune each gear's RPM independently per brand/model via **Overview → Customize Gears** or **Fan Curves**, with one-click reset.

### Smart Cooling & App Rules
- **Global Default Policy (AC / Battery)**: Directly lock everyday fallback to fixed Gear 2 (or any gear, curve, custom RPM, or Fan Off) right at the top of **App Rules**.
- **Draggable Fan Curves**: Drag control nodes with a live operating-point dot on the curve (with presets, keyboard fine-tuning, and JSON import/export sharing), supporting `CPU`, `GPU`, max, or weighted blend sensors, hysteresis, and asymmetric ramp-rate limiting.
- **Process-Aware Auto Rules**: Browse `.exe` files, pick any folder, select running apps, or import game library folders right inside the rule editor (background utilities like Wallpaper Engine are automatically skipped), with rule search/filtering, JSON import/export sharing, `Running`, `Foreground`, and `Fullscreen` scopes, delays, cooldown hold, and per-rule RGB triggers.
- **Night Quiet Schedule Card**: One-click midnight-crossing RPM cap and optional auto RGB-off right inside **App Rules**.
- **Thermal History & Session Reports**: 30-minute rolling CPU/GPU/RPM chart with auto/manual game session recording and side-by-side comparison (ΔCPU / ΔGPU / ΔRPM).

### RGB Lighting, Audio Sync & LCD Display
- **RGB & Audio Sync**: 7 lighting modes, custom colors, brightness/speed controls, a live color-synced breathing RGB preview strip, BRB03 decorative/gear lighting, and live system audio spectrum sync.
- **LCD Layouts & Wallpapers**: Machined matte OLED/LCD bezel preview, customizable screen layout templates, and a built-in `428×142` wallpaper cropper & uploader.

### Everyday Polish
- **Precision Hardware Instrument UI**: Dark carbon & anodized-silver Light themes, one-click sidebar theme & language toggles, grouped top-bar telemetry capsule, keyboard-navigable menus, and `prefers-reduced-motion` support.
- **Desktop Mini Widget**: Always-on-top compact HUD with live temps, RPM, quick gear buttons, and mouse-wheel cycling.
- **Switch Toast & Optional Chime**: Subtle notification and optional ascending/descending sound when active rules or gears change.
- **On-demand windows & single-instance guard**: Centers on first open; closing to tray or dismissing the mini widget destroys WebView2 (so `msedgewebview2.exe` exits completely while the pure Rust tray host stays running), and clicking the tray or relaunching recreates and restores the last window geometry.
- **Global hotkeys**: `Ctrl+Alt+0` (Auto) and `Ctrl+Alt+1~4` (Gears 1–4), toggleable in Settings.
- **Sleep / resume support**: Optional fan-off on suspend and instant reconnect on wake.
- **Zero-window silent startup & live tray**: Silent logon startup creates zero WebView2 windows (~20 MB idle), and the tray menu dynamically syncs language, gear RPMs, and active-mode `●` indicator; includes one-click **Restart as Administrator** for native CPU temperature reading.

---

## Supported Hardware

| Device | Transport | Status |
| :--- | :--- | :--- |
| **BS BRB02 Cooler Pro** | BLE / USB HID | ✅ Verified live (RPM, firmware gear sync, curves, RGB, LCD) |
| **BS BRB03 Cooler** | BLE / USB HID | 🟡 Supported (detection, fan control, decorative & gear lights) |
| **Generic JieLi `AE30` Coolers** | BLE | 🟡 Compatible when advertised with cooler identifiers |
| **Other Smart Coolers** (Flydigi, Razer, RedMagic, etc.) | USB HID / BLE | 🔍 Detected as candidates with copyable device fingerprint |

> Note: Pure 5V USB power-only cooling pads without data chips or Bluetooth cannot be detected by Windows and cannot be controlled by software.

---

## FAQ

<details>
<summary><strong>How do I keep Gear 2 for normal use and only switch to Gear 3 when gaming?</strong></summary>

1. In **App Rules → Global Default Policy**, set **AC Default** to **`Gear 2 Balanced`**.
2. Set your game rule scope to **`Running`** (not Fullscreen), action to **`Gear 3 High`**, and select your game via **Pick Process** or **Import Games**.
3. Fullscreen videos won't accidentally ramp up the fan, and alt-tabbing out of a game won't drop back to Gear 2.

</details>

<details>
<summary><strong>Why can't Bluetooth connect? (Access Denied / Sharing Violation)</strong></summary>

Windows allows only one app at a time to hold a BLE GATT connection to the cooler. Close the official Black Shark app, or click **Release & Reconnect** in the top banner.

</details>

<details>
<summary><strong>CPU temperature is missing — how do I enable it?</strong></summary>

1. **Elevated native WMI** (e.g. `Lenovo WMI` on Legion laptops, zero extra apps): click **Restart as Administrator** in the banner or Settings.
2. **HWiNFO64**: enable *Shared Memory Support*.
3. **LibreHardwareMonitor**: enable the *Remote Web Server* (HTTP JSON).
4. Otherwise falls back to native Windows `ACPI` thermal zones.

</details>

<details>
<summary><strong>Windows SmartScreen shows "Windows protected your PC"?</strong></summary>

As an independent open-source project without a paid code-signing certificate, SmartScreen may warn on first run. Verify the checksum against `SHA256SUMS.txt` from [GitHub Releases](https://github.com/NexusNeo9527/sharkbox-rs/releases/latest), then click **More info → Run anyway**.

</details>

---

## Disclaimer & License

SharkBox RS is an **independent community open-source project** and is not affiliated with, endorsed by, or sponsored by Black Shark or any cooler manufacturer. Use at your own risk; destructive commands such as factory reset and bootloader entry are excluded from the UI.

- Changelog: [CHANGELOG.md](./CHANGELOG.md)
- License: [MIT License](./LICENSE)
