# Changelog

All notable changes to **SharkBox RS** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.8] - 2026-12-30

### Fixed & Improved
- **Reliable minimized logon startup (Task Scheduler XML)**: elevated logon tasks are now registered via UTF-16LE Task Scheduler XML with explicit `<Command>` and `<Arguments>--minimized</Arguments>`, disabling restrictive battery and 72-hour execution limits (`DisallowStartIfOnBatteries=false`, `StopIfGoingOnBatteries=false`, `ExecutionTimeLimit=PT0S`), with proper OEM/ACP (GBK) error decoding, guarded task deletion, and automatic startup entry self-healing.
- **Instant Preference saving & sticky toolbar**: toggles and dropdowns in System Settings -> Preferences now save immediately with optimistic rollback on error, a sticky top toolbar and alert banner keep save status/errors visible while scrolling, and startup switches clearly indicate when Administrator privileges are required.
- **Silent duplicate `--minimized` handoff**: launching a duplicate instance with `--minimized` no longer pops open an already-running main window.

## [0.2.7] - 2026-12-28

### Added
- **Zero-WebView2 ultra-low-memory tray lifecycle**: closing the main window to tray or starting silently with `--minimized` destroys WebView2 windows so `msedgewebview2.exe` subprocesses exit completely (~20 MB pure Rust idle host). Main window and Mini Widget are recreated on demand with saved window geometry restored.
- **Curve presets, keyboard fine-tuning & JSON sharing**: added reusable fan curve presets, keyboard node adjustment, rule search/filtering, and shared JSON import/export modals (`JsonShareModal`, `RgbEffectPicker`).
- **Dynamic localized tray menu**: system tray menu dynamically syncs language, effective gear RPMs, and active-mode `●` indicator.

### Fixed & Improved
- **Security & reliability hardening**: tightened local HTTP API CORS/origin protection, hardened USB HID/BLE transport reconnect and conflict handling, improved thermal history sleep-gap accounting, and fixed CPU temp/audio spectrum telemetry edge cases.
- **UI/UX polish & hidden-window power savings**: paused unnecessary polling when hidden, refined Mini Widget dynamic visibility startup, refreshed Dashboard/Cooling/Rules/Lighting/Settings layouts, and fixed small dialog/chime edge cases.

## [0.2.6] - 2026-12-26

### Changed
- **Precision Hardware Instrument UI redesign**: layered dark carbon & anodized-silver light theme tokens, subtle specular elevation, custom precision range sliders, blurred accessible modals (`role="dialog"`), keyboard-navigable dropdowns, and `prefers-reduced-motion` support.
- **Quick shell controls**: sidebar one-click Dark/Light theme and Chinese/English language toggles, grouped live telemetry capsule in the top bar, and RPM load indicator in the sidebar status card.
- **Dashboard & thermal visualizations**: temperature elevated as co-hero on CPU/GPU cards with distinct emerald/cyan series, tactile 56px gear buttons with top status strips, live curve operating point dot and larger drag hit targets in Fan Curves, color-coded thermal delta comparison in Session Reports, live breathing RGB preview strip, machined OLED/LCD bezel preview, Bento policy header in App Rules, grouped Settings, and upgraded Mini Widget HUD.

## [0.2.5] - 2026-12-26

### Added
- **Native file & folder pickers in Rule Editor**: browse and multi-select `.exe` files directly from disk via **`浏览文件`** to populate process matchers, and pick any folder via **`浏览文件夹`** to add `<folder>\**` directory glob rules without typing paths manually.

## [0.2.4] - 2026-12-26

### Added
- **Desktop Mini Widget**: frameless always-on-top HUD (`264×118`) showing live CPU/GPU temperatures, RPM, and active mode with quick gear buttons and **mouse-wheel gear cycling**; toggleable from the top utility bar, tray menu, and startup preferences.
- **Rule / gear switch notifications & optional chime**: floating toast on active rule or gear changes, plus optional subtle ascending/descending Web Audio chime with a Test button in System Settings.
- **30-minute Thermal History & Game Session Reports**: rolling 1Hz CPU/GPU/RPM chart with hover crosshair, auto-recording during active game rules (>10s), manual benchmark recording, JSON export, and **side-by-side 2-session comparison** (ΔCPU / ΔGPU / ΔRPM).
- **Night Quiet Schedule quick card** in **App Rules**: one-click toggle, midnight-crossing quiet hours picker, RPM cap presets & custom input, and optional automatic RGB-off.

### Fixed
- **BRB02 BLE detection fix**: allow coolers that expose an auxiliary `0x1812` GATT service alongside `0xAE30` to be discovered and connected normally.
- **Game library rule false positives**: automatically ignore common background utilities/launchers residing inside game folders (e.g. `wallpaper64.exe`, `steam.exe`, `wegame.exe`) during `path_globs` matching, and added `exclude_process_names` support.
- **Official gear defaults vs firmware readback**: keep verified brand default gear RPMs (`1200 / 2134 / 3067 / 3534`) clean on connect instead of letting dynamic curve writes pollute them; `0x26` firmware sync is now on-demand in the Gear Editor.
- **Centered startup window**: main window always opens centered across DPI scaling and silent-startup restores.
- **UI polish**: keep the top-bar Mini Widget toggle state synchronized when closed via `×` or tray; commit numeric RPM inputs on blur/Enter instead of mid-keystroke; anchor RPM history area polygons at first/last valid sample.

### Changed
- Removed unnecessary peripheral-blocking phrasing from UI and READMEs.

## [0.2.3] - 2026-12-26

### Added
- **Multi-brand cooler driver architecture & discovery**: built-in support for Black Shark (`BRB02` / `BRB03`) and generic JieLi `AE30` Bluetooth coolers across USB HID and BLE. Unrecognized smart coolers are listed as candidates with a one-click **Copy Device Fingerprint** button.
- **Official firmware gear sync (`0x26`) & per-brand customizable gear presets**: automatically reads factory fixed-gear RPMs from supported coolers on connect (with one-click **Sync Firmware**), provides tailored brand default tables (Black Shark, Flydigi, Razer, RedMagic, Llano, IETS, MEMO, Generic JieLi) with universal fallback, and lets users customize each gear's RPM independently per device/model in both Overview and Fan Curves.
- **Global Default Policy selector** at the top of **App Rules** so users can lock AC/Battery fallback directly to a fixed gear (e.g. Gear 2 `2134 RPM`), curve, custom RPM, or Fan Off.
- **Inline running-process & game-library pickers** inside the Rule Editor modal, with multi-select toggles, removable process chips, and clean `Escape` layering.
- **Capability-adaptive UI & tray sync**: tachometer scale, gear presets, RGB/LCD capability notices, sidebar device name, and tray menu gear labels dynamically follow the connected cooler.

### Changed
- Streamlined GitHub READMEs, issue templates, and Release bundles to be strictly user-facing (removed developer-only markdown files and excluded `bs-cli.exe` from end-user Release assets).

## [0.2.2] - 2026-12-26

### Added
- **Single-instance guard** using named Win32 mutex (`Local\SharkBoxRS_SingleInstance`) with automatic window restore via `POST /api/window/show` and seamless `--elevated-handoff` during UAC elevation restarts.
- **Silent minimized startup** (`--minimized` flag) configurable for Windows logon startup and elevated Task Scheduler entries.
- **System sleep / resume integration** (`WM_POWERBROADCAST` on a hidden top-level window): optional automatic fan-off before sleep and immediate BLE/USB reconnect on wake.
- **Global quick-switch hotkeys** (`Ctrl+Alt+0` Auto, `Ctrl+Alt+1~4` Gears 1–4) toggleable in System Settings.
- **Dynamic system tray tooltip** displaying live CPU/GPU temperatures and fan RPM every 2 seconds.
- **Dashboard & fan curve upgrades**: dual CPU + GPU temperature readout in the top utility bar, clickable active strategy summary linking straight to App Rules or Fan Curves, stepless custom RPM slider (`800–4000 RPM`), battery default curve button & badge, interactive CPU/GPU weighted blend slider, and `°C / °F` curve axis/node formatting.
- **Sanitized diagnostics export**: `GET /api/diagnostics` + `get_diagnostics` command with one-click Copy and Export JSON buttons in System Settings.

### Improved
- Added `BlackSharkService.exe` detection (with `sc.exe stop` attempt) to official-process conflict checks; hides non-fatal daemon warnings when a cooler is already connected.
- Refreshed `.github/assets/dashboard.png` with the animated tachometer and live `Lenovo WMI` CPU temperature display.

## [0.2.1] - 2026-12-26

### Added
- **5-tier native Windows CPU temperature detection**: `HWiNFO64` shared memory → optional `LibreHardwareMonitor` HTTP JSON → native COM WMI (`LHM WMI`, `OHM WMI`, and `Lenovo WMI` `LENOVO_GAMEZONE_DATA::GetCPUTemp` when elevated) → improved `sysinfo::Components` → zero-admin Win32 PDH `\Thermal Zone Information` fallback (`Windows ACPI`).
- **One-click "Restart as Administrator"** (`ShellExecuteW("runas")`) in the Dashboard temperature hint banner and System Settings, plus live `is_elevated` status badge and clean BLE GATT release before exit.
- **Optional silent elevated Windows startup** via Task Scheduler (`schtasks /RL HIGHEST`, hidden window) when running elevated.
- **Hardware-instrument animated Tachometer & dashboard polish**: `requestAnimationFrame` damped RPM readout, 41 calibrated ticks, emerald→amber→crimson gradient arc, rotating target caret & dashed target-delta arc, RPM-proportional spinning 5-blade rotor, smooth cubic Bézier sparklines with live pulsing endpoints, and `prefers-reduced-motion` support.

### Fixed
- **Instant event-driven gear/mode switching**: decoupled blocking `sysinfo`/process/NVML polling onto a dedicated OS thread, added `Notify` wakeup + live `DeviceSnapshot` reads in `EngineHandle::status()`, lowered UI polling to `400ms` (with timestamp-deduplicated 60s sparklines), removed button lockouts on rapid gear clicks, sent `set_fan_switch(true)` when resuming from `FanOff`, and updated `last_applied_*` only after successful writes.
- **Standalone desktop build embedding**: added `custom-protocol` feature to `apps/desktop/src-tauri/Cargo.toml` and enabled it in `scripts/build-desktop.ps1` so standalone builds embed `apps/desktop/dist` instead of attempting to load `http://localhost:5173`.
- **Installer staging cleanup**: `scripts/build-installer.ps1` clears stale `.msi`/`.exe` files from `target\release\bundle` before bundling.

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
- Updated protocol documentation for BRB03 lighting, audio sync, and screensaver upload commands.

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

[0.2.8]: https://github.com/NexusNeo9527/sharkbox-rs/releases/tag/v0.2.8
[0.2.7]: https://github.com/NexusNeo9527/sharkbox-rs/releases/tag/v0.2.7
[0.2.6]: https://github.com/NexusNeo9527/sharkbox-rs/releases/tag/v0.2.6
[0.2.5]: https://github.com/NexusNeo9527/sharkbox-rs/releases/tag/v0.2.5
[0.2.4]: https://github.com/NexusNeo9527/sharkbox-rs/releases/tag/v0.2.4
[0.2.3]: https://github.com/NexusNeo9527/sharkbox-rs/releases/tag/v0.2.3
[0.2.2]: https://github.com/NexusNeo9527/sharkbox-rs/releases/tag/v0.2.2
[0.2.1]: https://github.com/NexusNeo9527/sharkbox-rs/releases/tag/v0.2.1
[0.2.0]: https://github.com/NexusNeo9527/sharkbox-rs/releases/tag/v0.2.0
