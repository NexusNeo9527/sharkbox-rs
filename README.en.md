<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128.png" width="88" alt="SharkBox RS Logo" />

<h1>SharkBox RS</h1>

<p><strong>Lightweight, zero-service open-source control center for Black Shark coolers</strong><br />Instant USB / Bluetooth switching, draggable fan curves, per-app automation rules, AudioSync, and custom LCD wallpapers</p>

<p>
  <a href="https://github.com/NexusNeo9527/sharkbox-rs/releases/latest"><img src="https://img.shields.io/github/v/release/NexusNeo9527/sharkbox-rs?style=flat-square&color=12b886&label=Release" alt="Latest Release" /></a>
  <a href="https://github.com/NexusNeo9527/sharkbox-rs/releases"><img src="https://img.shields.io/github/downloads/NexusNeo9527/sharkbox-rs/total?style=flat-square&color=228be6&label=Downloads" alt="Downloads" /></a>
  <a href="https://github.com/NexusNeo9527/sharkbox-rs/actions/workflows/ci.yml"><img src="https://github.com/NexusNeo9527/sharkbox-rs/actions/workflows/ci.yml/badge.svg?style=flat-square" alt="CI Status" /></a>
  <a href="https://www.microsoft.com/windows"><img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6?style=flat-square&logo=windows" alt="Windows 10/11 x64" /></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-12b886?style=flat-square" alt="MIT License" /></a>
</p>

<p>
  <a href="./README.md">简体中文</a> · <strong>English</strong>
</p>

<p>
  <a href="#download">Download</a> ·
  <a href="#preview">Preview</a> ·
  <a href="#features">Features</a> ·
  <a href="#faq">FAQ</a> ·
  <a href="#developers--advanced">Developers &amp; Advanced</a>
</p>

</div>

---

## Preview

<p align="center">
  <img src=".github/assets/dashboard.png" alt="SharkBox RS Overview" width="100%" />
</p>

| Fan Curves | App Rules & Diagnostics | RGB & LCD Display |
| :---: | :---: | :---: |
| <img src=".github/assets/curves.png" alt="Fan Curves" /> | <img src=".github/assets/rules.png" alt="App Rules & Diagnostics" /> | <img src=".github/assets/lighting.png" alt="RGB & LCD Display" /> |

---

## Download

Grab the latest prebuilt release from [**GitHub Releases**](https://github.com/NexusNeo9527/sharkbox-rs/releases/latest):

| Package | Filename Pattern | Best For |
| :--- | :--- | :--- |
| **NSIS Installer (Recommended)** | `SharkBox.RS_*_x64-setup.exe` | Bilingual setup wizard with shortcuts & clean uninstall |
| **MSI Installer** | `SharkBox.RS_*_x64_en-US.msi` | Standard Windows installer for deployment or silent install |
| **Portable Executable** | `sharkbox-desktop.exe` | Single file, run immediately with no installation |
| **CLI Tool** | `bs-cli.exe` | Device diagnostics, headless daemon, AudioSync & update check |
| **Checksums** | `SHA256SUMS.txt` | Verify file integrity |

### Quick Start

1. **Close the official app** — Before using Bluetooth, exit `BlackSharkEquipmentBox` (or click the **one-click release** button in the top banner).
2. **Connect your cooler** — Plug in USB or keep Bluetooth enabled; SharkBox RS automatically detects and connects.
3. **Customize** — Drag your fan curve, add per-app rules, or upload a custom LCD wallpaper and lighting profile.

---

## Why SharkBox RS?

| Metric / Capability | Official Equipment Box (`BlackSharkEquipmentBox`) | SharkBox RS |
| :--- | :--- | :--- |
| Footprint | **~731 MB** (Qt5 WebEngine + logs + helpers) | **~14 MB** release binary (single executable) |
| Architecture | 32-bit main app + 64-bit BLE agent + .NET helper | Pure 64-bit native Rust + WebView2 |
| Background Services | 3 Windows services (`BlackShark` / `Brb02` / `Brb03`) | **0** extra services (single tray app / optional CLI daemon) |
| System Telemetry | Periodic `powershell.exe` subprocesses | Native Win32 / NVML / `sysinfo` (zero shell spawning) |
| Fan Curves | Fixed presets | Draggable curve editor with hysteresis & RPM ramp-rate limits |
| Per-App Automation | None | Priority rules (`Exclusive` & `Overlay Cap`), path globs, fullscreen, delays |
| Automation API | Closed | Local HTTP REST API for scripts & macro pads |
| Theme & Language | Single dark skin | Dark & Light themes, `zh-CN` / `en-US` |

---

## Features

### Smart Cooling & Automation
- **Interactive Fan Curves** — Drag control points directly (`20–95°C` × `800–4000 RPM`), choose sensor sources (`CPU`, `GPU`, max of both, or weighted blend), and tune hysteresis & asymmetric ramp rates.
- **Process-Aware Rule Engine** — Match by exact process name, directory glob (with auto-detected game library import), foreground/fullscreen state, power source (AC / Battery), and time windows (including overnight wrap-around).
- **Exclusive & Overlay Modes** — High-priority rules can take full control, while overlay caps enforce quiet limits (e.g. `≤ 1600 RPM` between `23:00–07:00`).
- **Debouncing, Trace & Simulator** — Enter delays and exit cooldown holds prevent spin-up spikes on alt-tab, backed by live arbitration traces, transition history, and a stateless dry-run simulator.
- **Per-Rule RGB Triggers** — Automatically apply a lighting effect when a rule activates and restore your baseline effect when it exits.

### Connectivity & Everyday Usability
- **Instant USB / Bluetooth Switching** — Hotplugging a USB cable seamlessly transitions between wired and Bluetooth modes without restarting.
- **One-Click Conflict Release** — Detects when the official Black Shark app or service locks the Bluetooth channel and lets you release and reconnect in one click.
- **System Tray & Update Checker** — Minimize to tray with quick gear switching, plus built-in GitHub Releases update checks.
- **JSON Sharing** — Export and import individual automation rules and LCD layout templates as portable JSON files.

### RGB Lighting, AudioSync & Onboard LCD
- **Custom Lighting Effects** — 7 RGB modes with color presets, custom picker, brightness, and speed controls, plus BRB03 decorative strip and gear indicator support.
- **System AudioSync** — Real-time Windows audio loopback spectrum analysis syncs cooler lighting with music and games.
- **Custom LCD Layouts** — Arrange onboard screen metric slots and coordinate presets to display live system stats.
- **Custom LCD Wallpaper Upload** — Built-in `428×142` image cropper converts and uploads wallpapers reliably in chunks.

---

## Supported Hardware

| Device | Transport | Status |
| :--- | :--- | :--- |
| **BS BRB02 Cooler Pro** (FW `3.0.3`) | Bluetooth LE | ✅ Verified live (read, write, readback, heartbeat, RGB, LCD, telemetry push) |
| **BS BRB02 Cooler Pro** | USB Wired (HID) | ✅ Native transport & hotplug auto-switching implemented |
| **BS BRB03 Cooler** | Bluetooth LE & USB Wired | 🟡 Protocol codec, detection & lighting UI implemented (awaiting hardware verification) |

> Own a **BS BRB03 Cooler**? Issue reports and diagnostic logs are greatly appreciated! For wire-level protocol details, see [crates/bs-protocol/PROTOCOL.md](./crates/bs-protocol/PROTOCOL.md).

---

## FAQ

<details>
<summary><strong>Why can't SharkBox RS connect over Bluetooth?</strong></summary>

Windows BLE GATT allows only one process to hold an exclusive connection to the cooler at a time. Exit the official `BlackSharkEquipmentBox.exe` and stop `Brb02Service.exe`, or click the conflict release button in SharkBox RS's top banner to release the lock and reconnect automatically.

</details>

<details>
<summary><strong>How do I get accurate CPU temperatures?</strong></summary>

GPU temperature is read directly via native NVIDIA `NVML`. For CPU package temperature, SharkBox RS checks these sources in order:
1. **HWiNFO64** (recommended): enable *Shared Memory Support* in HWiNFO64 settings.
2. **LibreHardwareMonitor**: enable its built-in Remote Web Server (HTTP JSON endpoint).
3. **Fallback**: automatically falls back to `sysinfo` sensors when neither tool is running.

</details>

<details>
<summary><strong>Why does Windows SmartScreen show a warning?</strong></summary>

As an independent open-source project without a commercial code-signing certificate, Windows SmartScreen may warn on first launch. After verifying you downloaded from [GitHub Releases](https://github.com/NexusNeo9527/sharkbox-rs/releases/latest) (and optionally checking `SHA256SUMS.txt`), click *More info* → *Run anyway*, or build directly from source.

</details>

<details>
<summary><strong>What happens when both USB and Bluetooth are available?</strong></summary>

SharkBox RS prefers the lower-latency, more reliable USB wired connection. Unplugging the USB cable automatically falls back to Bluetooth; plugging it back in switches right back to USB.

</details>

---

## Developers & Advanced

<details>
<summary><strong>Build from Source & CLI Commands</strong></summary>

#### Prerequisites
- Windows 10/11 (x64) with Bluetooth enabled
- [Rust](https://rustup.rs/) with `stable-x86_64-pc-windows-msvc` (pinned via [rust-toolchain.toml](./rust-toolchain.toml))
- Visual Studio 2022 Build Tools (MSVC + Windows SDK)
- [Node.js](https://nodejs.org/) 20+ and npm
- Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)

#### Build & Launch

```powershell
# Build frontend and release binaries (target\release\sharkbox-desktop.exe & bs-cli.exe)
.\scripts\build-desktop.ps1

# Build Tauri MSI + NSIS installers and checksums into dist-release\
.\scripts\build-installer.ps1

# Launch SharkBox RS
.\scripts\run-desktop.ps1
```

#### Tests & CLI Inspector

```powershell
# Run all workspace unit tests
cargo test --workspace

# Scan for compatible BLE coolers and check service conflicts
cargo run -p bs-cli -- scan

# Read-only device inspection (firmware, gears, curves, RGB, LCD, heartbeat)
cargo run -p bs-cli -- info --listen-secs 3

# Safe live write/readback/restore verification on connected BRB02
cargo run -p bs-cli -- verify-live

# Run headless background engine + HTTP API (127.0.0.1:28920)
cargo run -p bs-cli -- serve

# Stream live WASAPI loopback audio spectrum levels
cargo run -p bs-cli -- audio-sync --secs 30

# Check GitHub Releases for updates
cargo run -p bs-cli -- check-update
```

See [crates/bs-protocol/PROTOCOL.md](./crates/bs-protocol/PROTOCOL.md) for the complete `0xA5` wire frame specification, asymmetric checksum discovery (additive TX/heartbeat vs `CRC-16/XMODEM` low byte on RX query responses), and captured hardware traces.

</details>

<details>
<summary><strong>Local HTTP REST API</strong></summary>

When running `sharkbox-desktop` or `bs-cli serve`, an Axum server listens on `http://127.0.0.1:28920` (configurable in `%APPDATA%\SharkBoxRS\config.json`):

| Method | Endpoint | Description |
| :--- | :--- | :--- |
| `GET` | `/api/status` | Live device status, telemetry, active rule evaluation, and switch history |
| `GET` | `/api/specs` | Static hardware profile (OS, CPU, GPU, memory, disks) |
| `GET` / `PUT` | `/api/config` | Read or atomically save configuration (`%APPDATA%\SharkBoxRS\config.json`) |
| `GET` | `/api/processes` | Snapshot of currently running processes and foreground window |
| `GET` | `/api/game-dirs` | Auto-detected Steam / WeGame / Xbox / Games library globs |
| `POST` | `/api/simulate` | Stateless dry-run evaluation against current rules |
| `POST` | `/api/override` | Apply or clear manual gear/RPM override (`until_rule_change` / `minutes` / `permanent`) |
| `POST` | `/api/device/reconnect` | Trigger immediate scan and reconnection |
| `POST` | `/api/device/rgb` | Direct RGB switch and effect update |
| `POST` | `/api/device/decorative-light` | BRB03 decorative strip lighting (`0x17`) |
| `POST` | `/api/device/gear-light` | BRB03 gear indicator lighting (`0x19`) |
| `POST` | `/api/device/lcd` | Direct LCD screen power toggle |
| `POST` | `/api/device/lcd-layout` | Apply custom LCD layout template (`0xC2 SetLcdShowPos`) |
| `POST` | `/api/device/lcd-wallpaper` | Async chunked upload of `428×142` custom wallpaper (`0xC4` / `0xA4:0xC6`) |
| `GET` | `/api/update/check` | Query GitHub Releases for newer version & installer assets |
| `POST` | `/api/conflicts/stop` | Terminate conflicting official Black Shark processes |

</details>

<details>
<summary><strong>Project Structure</strong></summary>

```text
sharkbox-rs/
├── .github/
│   ├── assets/                 # README preview screenshots
│   ├── ISSUE_TEMPLATE/         # Issue forms and contact links
│   ├── workflows/              # CI test and Release workflows
│   └── PULL_REQUEST_TEMPLATE.md
├── apps/
│   └── desktop/                # Tauri v2 + React 19 + TypeScript + Tailwind CSS v4 frontend
├── crates/
│   ├── bs-protocol/            # 0xA5 frame codec and PROTOCOL.md wire specification
│   ├── bs-transport/           # WinRT BLE GATT, USB HID + hotplug, conflict detection
│   ├── bs-telemetry/           # NVML, HWiNFO64, LHM HTTP, WASAPI FFT, power & fullscreen sensors
│   ├── bs-engine/              # Fan curve evaluator, rule engine, updater, daemon & Axum API
│   └── bs-cli/                 # CLI inspector, live verifier & headless daemon
├── scripts/
│   ├── build-desktop.ps1       # Build release desktop & CLI binaries
│   ├── build-installer.ps1     # Bundle Tauri MSI / NSIS installers & checksums
│   └── run-desktop.ps1         # Launch desktop app
├── CHANGELOG.md                # Release changelog
├── CONTRIBUTING.md             # Contribution guide
└── rust-toolchain.toml         # Pinned Rust toolchain
```

</details>

---

## Disclaimer & License

SharkBox RS is an **independent, community-developed open-source project** and is **not** affiliated with, endorsed by, or sponsored by Black Shark (黑鲨). Use at your own discretion. Destructive firmware commands (such as factory reset or bootloader entry) are intentionally excluded from normal UI operations.

- Changelog: [CHANGELOG.md](./CHANGELOG.md)
- Contributing: [CONTRIBUTING.md](./CONTRIBUTING.md)
- License: [MIT License](./LICENSE)
