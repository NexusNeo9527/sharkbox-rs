# Contributing to SharkBox RS

Thank you for your interest in contributing to **SharkBox RS**! Bug reports, hardware test logs (especially for **BS BRB03 Cooler** and USB HID), documentation improvements, and pull requests are all welcome.

## Development Environment

- **OS:** Windows 10/11 (x64) with Bluetooth enabled
- **Rust:** `stable-x86_64-pc-windows-msvc` (pinned in [`rust-toolchain.toml`](./rust-toolchain.toml))
- **C++ Toolchain:** Visual Studio 2022 Build Tools (MSVC + Windows SDK)
- **Frontend:** [Node.js](https://nodejs.org/) 20+ and npm
- **Runtime:** Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)

## Project Layout

- `crates/bs-protocol/` — Wire-frame codec and reverse-engineered protocol spec ([`PROTOCOL.md`](./crates/bs-protocol/PROTOCOL.md))
- `crates/bs-transport/` — WinRT BLE GATT, USB HID Interrupt + hotplug, and official-service conflict detection
- `crates/bs-telemetry/` — NVML, HWiNFO64, LHM HTTP, WASAPI FFT audio spectrum, power, and foreground/fullscreen sensors
- `crates/bs-engine/` — Fan curve evaluator, priority rule engine, updater, runtime daemon, and Axum REST API
- `crates/bs-cli/` — CLI diagnostics, live hardware verifier, and headless daemon
- `apps/desktop/` — Tauri v2 + React 19 + TypeScript + Tailwind CSS v4 desktop application
- `scripts/` — Build, installer bundling, and launch scripts

## Before Opening a Pull Request

Please verify your changes locally:

```powershell
# 1. Run workspace unit tests
cargo test --workspace

# 2. Type-check and build the desktop frontend
cd apps/desktop
npm run build
```

When changing hardware protocol behavior, please also run a read-only check on real hardware if available:

```powershell
cargo run -p bs-cli -- scan
cargo run -p bs-cli -- info --listen-secs 3
```

## Protocol & Safety Guidelines

- Document any new commands, packet fields, or checksum behavior in [`crates/bs-protocol/PROTOCOL.md`](./crates/bs-protocol/PROTOCOL.md).
- Do **not** expose destructive firmware commands (factory reset, bootloader entry, or unverified flashing) in normal UI flows.
- Keep commits focused and descriptive using Conventional Commits (e.g., `feat:`, `fix:`, `docs:`, `refactor:`, `chore:`).
- Update [`CHANGELOG.md`](./CHANGELOG.md) when adding user-facing features or fixes.

## Questions or Ideas?

- Check existing issues and the FAQ in [`README.md`](./README.md) / [`README.en.md`](./README.en.md).
- Open a [Bug Report](https://github.com/NexusNeo9527/sharkbox-rs/issues/new?template=bug_report.yml) or [Feature Request](https://github.com/NexusNeo9527/sharkbox-rs/issues/new?template=feature_request.yml).
