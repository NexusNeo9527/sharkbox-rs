# Changelog

All notable changes to **SharkBox RS** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-26

### Added
- **USB HID Interrupt transport** (`VID 0xE2B7`, `PID 0x7001` / `0x7002`) with native 65-byte report framing and automatic fallback to BLE GATT.
- **Instant USB hotplug switching** via Win32 `CM_Register_Notification` for seamless wired ↔ Bluetooth transitions.
- **`BS BRB03 Cooler` support** with protocol codec, device detection, decorative strip lighting (`0x17`), and gear indicator lighting (`0x19`).
- **WASAPI Loopback AudioSync** — 512-point FFT system audio spectrum streaming (`0x15`) in both the desktop app and `bs-cli audio-sync`.
- **Custom LCD layout templates** (`0xC2 SetLcdShowPos`) with configurable metric slots and coordinate presets.
- **Custom `428×142` LCD wallpaper cropper & uploader** using chunked RGB565 BE transfers (`0xC4` / `0xA4:0xC6`).
- **Per-rule RGB effect triggers** with automatic baseline lighting restoration when rules exit.
- **JSON sharing / import** for individual automation rules and LCD layout templates.
- **Built-in update checker** powered by native WinHTTP against GitHub Releases (`bs-cli check-update` and `/api/update/check`).
- **Tauri MSI & NSIS installer bundling** (`scripts/build-installer.ps1`) and GitHub Actions CI / Release workflows.

### Changed
- Added official-process conflict detection UI polish and local HTTP endpoints for BRB03 lighting, LCD layouts, wallpapers, and update checks.
- Updated protocol documentation (now at [`crates/bs-protocol/PROTOCOL.md`](./crates/bs-protocol/PROTOCOL.md)).

## 0.1.0 - 2026-12-25

### Added
- Initial native 64-bit **Rust + Tauri v2** desktop control center for **BS BRB02 Cooler Pro**.
- Reverse-engineered `0xA5` wire protocol codec with asymmetric TX/RX checksum handling.
- Native WinRT BLE GATT transport (`AE30` / `AE10` / `AE04`) and official `BlackSharkEquipmentBox` / `Brb02Service` conflict detection.
- Hybrid temperature telemetry (`NVML` for NVIDIA GPU, `HWiNFO64` shared memory, optional `LibreHardwareMonitor` HTTP JSON, and `sysinfo` fallback).
- Draggable fan curve editor with hysteresis and asymmetric ramp-rate limiting.
- Process-aware priority rule engine (`Exclusive` & `Overlay Cap`), path globs, foreground/fullscreen detection, enter/exit delays, and dry-run simulator.
- RGB lighting controls, LCD power toggle, periodic telemetry push (`0x07 IssueSystemInfo`), system tray integration, and local Axum REST API (`127.0.0.1:28920`).
- Bilingual UI (`zh-CN` / `en-US`) with Dark & Light themes.

[0.2.0]: https://github.com/NexusNeo9527/sharkbox-rs/releases/tag/v0.2.0
