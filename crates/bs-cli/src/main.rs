use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use bs_engine::{check_github_latest_release, serve_local_api, AppConfig, EngineHandle, LcdLayoutTemplate};
use bs_protocol::{
    CoolingConfig, DecorativeLightConfig, FrameDecoder, GearLightConfig, LcdMetricKind, Request,
    Response, RgbEffectConfig,
};
use bs_telemetry::{get_foreground_info, scan_game_directories, AudioSpectrumMonitor, TelemetryCollector};
use bs_transport::ble_winrt::{
    discover_paired_devices, probe_service_characteristics, probe_service_characteristics_by_addr,
    scan_advertisements, WinRtBleTransport,
};
use bs_transport::usb_hid::{discover_usb_coolers, Win32UsbHidTransport};
use bs_transport::{
    detect_official_conflicts, ActiveTransport, CoolerClient, CoolerTransport, DeviceEvent,
    TransportPreference,
};
use chrono::{Local, Timelike};
use clap::{Parser, Subcommand, ValueEnum};
use tokio::sync::mpsc;

#[derive(Clone, Copy, ValueEnum, Default)]
enum TransportArg {
    #[default]
    Auto,
    Usb,
    Ble,
}

impl From<TransportArg> for TransportPreference {
    fn from(arg: TransportArg) -> Self {
        match arg {
            TransportArg::Auto => Self::Auto,
            TransportArg::Usb => Self::UsbOnly,
            TransportArg::Ble => Self::BleOnly,
        }
    }
}

#[derive(Parser)]
#[command(name = "bs-cli", about = "SharkBox RS — Black Shark BRB02 / BRB03 Cooler CLI & Daemon")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Discover USB HID coolers (VID 0xE2B7) and paired/advertising BLE devices
    Scan {
        #[arg(long)]
        all: bool,
        #[arg(long, default_value_t = 4)]
        scan_secs: u64,
    },
    /// Connect to BRB02/BRB03 and run read-only state queries + brief heartbeat capture
    Info {
        #[arg(long, value_enum, default_value_t = TransportArg::Auto)]
        transport: TransportArg,
        #[arg(long)]
        usb_path: Option<String>,
        #[arg(long)]
        device_id: Option<String>,
        #[arg(long)]
        addr: Option<String>,
        #[arg(long, default_value_t = 3)]
        listen_secs: u64,
    },
    /// Passively listen for incoming cooler notifications (USB HID or BLE)
    Monitor {
        #[arg(long, value_enum, default_value_t = TransportArg::Auto)]
        transport: TransportArg,
        #[arg(long)]
        usb_path: Option<String>,
        #[arg(long)]
        device_id: Option<String>,
        #[arg(long, default_value_t = 10)]
        secs: u64,
    },
    /// Print native telemetry (CPU, NVIDIA GPU, RAM, disk, net, power, foreground window)
    Telemetry,
    /// Run safe non-destructive live read -> write -> read-back -> restore verification on cooler
    VerifyLive {
        #[arg(long, value_enum, default_value_t = TransportArg::Auto)]
        transport: TransportArg,
    },
    /// Run background engine + local HTTP API server (127.0.0.1:28920)
    Serve {
        #[arg(long)]
        port: Option<u16>,
    },
    /// Control fan switch or fixed gear speed
    Fan {
        #[arg(long, value_enum, default_value_t = TransportArg::Auto)]
        transport: TransportArg,
        #[arg(long)]
        usb_path: Option<String>,
        #[arg(long)]
        device_id: Option<String>,
        #[arg(long, value_enum)]
        switch: Option<Toggle>,
        #[arg(long)]
        gear: Option<u8>,
        #[arg(long)]
        flag: Option<u8>,
        #[arg(long)]
        rpm: Option<u16>,
    },
    /// Control RGB lighting switch or effect
    Rgb {
        #[arg(long, value_enum, default_value_t = TransportArg::Auto)]
        transport: TransportArg,
        #[arg(long)]
        usb_path: Option<String>,
        #[arg(long)]
        device_id: Option<String>,
        #[arg(long, value_enum)]
        switch: Option<Toggle>,
        #[arg(long)]
        mode: Option<u8>,
        #[arg(long, default_value_t = 0)]
        sub: u8,
        #[arg(long, default_value_t = 0)]
        param: u16,
        #[arg(long, default_value_t = 100)]
        brightness: u8,
        #[arg(long, default_value_t = 50)]
        speed: u8,
        #[arg(long, default_value = "00FFFF")]
        color: String,
    },
    /// Control BRB03 decorative strip (0x17) and gear indicator light (0x19)
    Brb03Light {
        #[arg(long, value_enum, default_value_t = TransportArg::Auto)]
        transport: TransportArg,
        #[arg(long)]
        usb_path: Option<String>,
        #[arg(long)]
        device_id: Option<String>,
        /// Target light: decorative (0x17) or gear (0x19)
        #[arg(long, default_value = "decorative")]
        target: String,
        #[arg(long, default_value_t = 0)]
        zone_or_gear: u8,
        #[arg(long, default_value_t = 1)]
        mode: u8,
        #[arg(long, default_value_t = 0)]
        sub: u8,
        #[arg(long, default_value_t = 0)]
        extra: u8,
        #[arg(long, default_value_t = 0)]
        param: u16,
        #[arg(long, default_value_t = 80)]
        brightness: u8,
        #[arg(long, default_value_t = 30)]
        speed: u8,
        #[arg(long, default_value = "10D998")]
        color: String,
    },
    /// Stream live Windows WASAPI loopback audio spectrum levels (0x15) to the cooler
    AudioSync {
        #[arg(long, value_enum, default_value_t = TransportArg::Auto)]
        transport: TransportArg,
        #[arg(long)]
        usb_path: Option<String>,
        #[arg(long)]
        device_id: Option<String>,
        #[arg(long, default_value_t = 30)]
        secs: u64,
        #[arg(long, default_value_t = 1.0)]
        sensitivity: f32,
    },
    /// Check GitHub Releases for a newer version of SharkBox RS
    CheckUpdate,
    /// Control LCD screen switch or apply a 0xC2 layout template
    Lcd {
        #[arg(long, value_enum, default_value_t = TransportArg::Auto)]
        transport: TransportArg,
        #[arg(long)]
        usb_path: Option<String>,
        #[arg(long)]
        device_id: Option<String>,
        #[arg(long, value_enum)]
        switch: Option<Toggle>,
        /// Preset template ID: gaming, default, system, minimal
        #[arg(long)]
        template: Option<String>,
        /// Comma-separated metric names or IDs (e.g. "gpu_temp,fan_rpm,cpu_temp" or "2,4,0")
        #[arg(long)]
        slots: Option<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Toggle {
    On,
    Off,
}

impl Toggle {
    fn as_bool(self) -> bool {
        matches!(self, Self::On)
    }
}

fn fmt_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_bt_addr(s: &str) -> Result<u64> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 12 {
        bail!("invalid Bluetooth address '{s}': expected 12 hex digits");
    }
    Ok(u64::from_str_radix(&hex, 16)?)
}

async fn connect_transport(
    pref: TransportArg,
    usb_path: Option<String>,
    device_id: Option<String>,
    addr: Option<String>,
) -> Result<ActiveTransport> {
    if let Some(path) = usb_path {
        let t = Win32UsbHidTransport::connect_by_path(path).await?;
        return Ok(ActiveTransport::Usb(t));
    }
    if let Some(id) = device_id {
        let t = WinRtBleTransport::connect_by_id(id).await?;
        return Ok(ActiveTransport::Ble(t));
    }
    if let Some(a) = addr {
        let parsed = parse_bt_addr(&a)?;
        let t = WinRtBleTransport::connect_by_address(parsed, None).await?;
        return Ok(ActiveTransport::Ble(t));
    }

    match pref {
        TransportArg::Usb => {
            let t = Win32UsbHidTransport::connect_first(None).await?;
            Ok(ActiveTransport::Usb(t))
        }
        TransportArg::Ble => {
            let t = WinRtBleTransport::connect_first_cooler(None).await?;
            Ok(ActiveTransport::Ble(t))
        }
        TransportArg::Auto => match Win32UsbHidTransport::connect_first(None).await {
            Ok(t) => Ok(ActiveTransport::Usb(t)),
            Err(_) => {
                let t = WinRtBleTransport::connect_first_cooler(None).await?;
                Ok(ActiveTransport::Ble(t))
            }
        },
    }
}

fn print_transport_info(transport: &ActiveTransport) {
    let info = transport.info();
    println!(
        "Connected: {} ({:?} / {})",
        info.device_name,
        info.kind,
        info.model.short_name()
    );
    println!("ID/Path:   {}", info.device_id);
    if let (Some(vid), Some(pid)) = (info.usb_vid, info.usb_pid) {
        println!(
            "USB ID:    VID 0x{vid:04X} PID 0x{pid:04X} UP 0x{:04X}",
            info.usb_usage_page.unwrap_or(0)
        );
    } else {
        println!("Service:   {}", info.service_uuid);
    }
    println!("TX:        {} [{}]", info.tx_char_uuid, info.tx_write_option);
    println!("RX:        {} [{}]", info.rx_char_uuid, info.rx_cccd_mode);
    println!();
}

async fn drain_rx(
    rx: &mut mpsc::UnboundedReceiver<bs_transport::RawPacket>,
    decoder: &mut FrameDecoder,
    duration: Duration,
    start: Instant,
) {
    let deadline = tokio::time::Instant::now() + duration;
    loop {
        match tokio::time::timeout_at(deadline, rx.recv()).await {
            Ok(Some(pkt)) => {
                let elapsed = start.elapsed().as_secs_f32();
                println!(
                    "  [{elapsed:6.2}s] RX raw ({:2}B): {}",
                    pkt.bytes.len(),
                    fmt_hex(&pkt.bytes)
                );
                let frames = decoder.push(&pkt.bytes);
                let dropped = decoder.take_dropped_bytes();
                if !dropped.is_empty() {
                    println!("             dropped non-frame bytes: {}", fmt_hex(&dropped));
                }
                for frame in frames {
                    match Response::from_frame(frame.clone()) {
                        Ok(resp) => {
                            println!("             decoded cmd=0x{:02X} => {resp:?}", frame.cmd)
                        }
                        Err(e) => println!(
                            "             decode err cmd=0x{:02X} payload=[{}]: {e}",
                            frame.cmd,
                            fmt_hex(&frame.payload)
                        ),
                    }
                }
            }
            Ok(None) => {
                println!("  [RX channel closed]");
                break;
            }
            Err(_) => break,
        }
    }
}

async fn send_and_wait(
    transport: &ActiveTransport,
    rx: &mut mpsc::UnboundedReceiver<bs_transport::RawPacket>,
    decoder: &mut FrameDecoder,
    label: &str,
    req: Request,
    wait: Duration,
    start: Instant,
) -> Result<()> {
    let bytes = req.encode()?;
    let elapsed = start.elapsed().as_secs_f32();
    println!("[{elapsed:6.2}s] TX {label}: {}", fmt_hex(&bytes));
    transport.send_raw(bytes).await?;
    drain_rx(rx, decoder, wait, start).await;
    Ok(())
}

fn parse_lcd_metric(tok: &str) -> Result<LcdMetricKind> {
    let clean = tok.trim().to_ascii_lowercase();
    if let Ok(id) = clean.parse::<u8>() {
        return LcdMetricKind::from_u8(id)
            .with_context(|| format!("unknown LCD metric ID '{id}' (expected 0..=7)"));
    }
    match clean.as_str() {
        "cpu_temp" | "cputemp" => Ok(LcdMetricKind::CpuTemp),
        "cpu_load" | "cpuload" | "cpu_usage" => Ok(LcdMetricKind::CpuLoad),
        "gpu_temp" | "gputemp" => Ok(LcdMetricKind::GpuTemp),
        "gpu_load" | "gpuload" | "gpu_usage" => Ok(LcdMetricKind::GpuLoad),
        "fan_rpm" | "fanrpm" | "rpm" => Ok(LcdMetricKind::FanRpm),
        "mem" | "ram" | "memory_usage" | "ram_usage" => Ok(LcdMetricKind::MemoryUsage),
        "disk" | "disk_usage" | "dsk" => Ok(LcdMetricKind::DiskUsage),
        "time" | "time_minutes" | "clock" => Ok(LcdMetricKind::TimeMinutes),
        _ => bail!("unknown LCD metric '{tok}' (use cpu_temp,cpu_load,gpu_temp,gpu_load,fan_rpm,mem,disk,time or 0..=7)"),
    }
}

fn parse_rgb_hex(s: &str) -> Result<(u8, u8, u8)> {
    let clean = s.trim_start_matches('#');
    let bytes = hex::decode(clean).context("invalid hex color (expected RRGGBB)")?;
    if bytes.len() != 3 {
        bail!("color must be 6 hex digits (RRGGBB), got '{s}'");
    }
    Ok((bytes[0], bytes[1], bytes[2]))
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Scan { all, scan_secs } => {
            let usb_devices = discover_usb_coolers(all).await.unwrap_or_default();
            println!("=== USB HID cooler(s) (VID 0xE2B7): {} ===", usb_devices.len());
            for u in usb_devices {
                println!(
                    "USB: {} [{}] VID=0x{:04X} PID=0x{:04X} UP=0x{:04X} IN={}B OUT={}B",
                    u.product_name.as_deref().unwrap_or(u.model.display_name()),
                    u.model.short_name(),
                    u.vid,
                    u.pid,
                    u.usage_page,
                    u.input_report_len,
                    u.output_report_len
                );
                println!("  Path:      {}", u.path);
                if let Some(sn) = u.serial_number {
                    println!("  Serial:    {sn}");
                }
            }
            println!();

            let devices = discover_paired_devices(all).await?;
            println!("=== Paired BLE device(s): {} ===", devices.len());
            for d in devices {
                let conn_str = match d.is_connected {
                    Some(true) => "connected",
                    Some(false) => "disconnected",
                    None => "unknown",
                };
                let addr_str = d
                    .bluetooth_address
                    .map(|a| format!("{a:012X}"))
                    .unwrap_or_else(|| "unknown".into());
                println!("Device: {}", d.name);
                println!("  ID:        {}", d.id);
                println!("  Address:   {addr_str}");
                println!("  Status:    {conn_str}");
                if let Ok(chars) = probe_service_characteristics(d.id.clone()).await {
                    println!("  GATT Service AE30 Characteristics:");
                    for c in chars {
                        println!(
                            "    - {}  flags=0x{:04X}  props={:?}",
                            c.uuid, c.raw_flags, c.properties
                        );
                    }
                }
                println!();
            }

            println!("=== Active BLE Advertisement Scan ({scan_secs}s) ===");
            let advs = scan_advertisements(scan_secs, all).await?;
            for d in advs {
                let addr_str = d
                    .bluetooth_address
                    .map(|a| format!("{a:012X}"))
                    .unwrap_or_else(|| "unknown".into());
                println!("Adv: {} addr={addr_str} rssi={:?}", d.name, d.rssi);
                if let Some(addr) = d.bluetooth_address {
                    if let Ok(chars) =
                        probe_service_characteristics_by_addr(addr, d.address_type).await
                    {
                        for c in chars {
                            println!(
                                "    - {}  flags=0x{:04X}  props={:?}",
                                c.uuid, c.raw_flags, c.properties
                            );
                        }
                    }
                }
            }
        }
        Commands::Info {
            transport,
            usb_path,
            device_id,
            addr,
            listen_secs,
        } => {
            let mut conn = connect_transport(transport, usb_path, device_id, addr).await?;
            let is_brb03 = conn.info().model.supports_brb03_lights();
            print_transport_info(&conn);
            let mut rx = conn.take_raw_rx().context("RX channel unavailable")?;
            let mut decoder = FrameDecoder::new();
            let start = Instant::now();

            let mut queries: Vec<(String, Request)> = vec![
                ("GetFirmwareVersion (0x01)".into(), Request::GetFirmwareVersion),
                ("GetCurCoolingConfig (0x25)".into(), Request::GetCurCoolingConfig),
                ("GetCoolingSource (0x23)".into(), Request::GetCoolingSource),
                ("GetRgbLightingSwitch (0x11)".into(), Request::GetRgbLightingSwitch),
                (
                    "GetCurRgbLightingEffects (0x13)".into(),
                    Request::GetCurRgbLightingEffects,
                ),
                ("GetLcdScreenSwitch (0xC1)".into(), Request::GetLcdScreenSwitch),
            ];
            if is_brb03 {
                queries.push((
                    "GetCurDecorativeLight (0x29)".into(),
                    Request::GetCurDecorativeLight,
                ));
                queries.push((
                    "GetGearLight(gear=1, mode=0) (0x28)".into(),
                    Request::GetGearLight { gear: 1, mode: 0 },
                ));
            }
            for is_smart in 0..=1 {
                for gear in 1..=4 {
                    queries.push((
                        format!("GetAnyCoolingConfig(is_smart={is_smart}, gear={gear}) (0x26)"),
                        Request::GetAnyCoolingConfig { is_smart, gear },
                    ));
                }
            }

            for (label, req) in queries {
                send_and_wait(
                    &conn,
                    &mut rx,
                    &mut decoder,
                    &label,
                    req,
                    Duration::from_millis(450),
                    start,
                )
                .await?;
            }

            if listen_secs > 0 {
                println!(
                    "\n[{:6.2}s] Listening {listen_secs}s for async/heartbeat frames...",
                    start.elapsed().as_secs_f32()
                );
                drain_rx(&mut rx, &mut decoder, Duration::from_secs(listen_secs), start).await;
            }
        }
        Commands::Monitor {
            transport,
            usb_path,
            device_id,
            secs,
        } => {
            let mut conn = connect_transport(transport, usb_path, device_id, None).await?;
            print_transport_info(&conn);
            let mut rx = conn.take_raw_rx().context("RX channel unavailable")?;
            let mut decoder = FrameDecoder::new();
            let start = Instant::now();
            println!("Listening passively for {secs}s...");
            drain_rx(&mut rx, &mut decoder, Duration::from_secs(secs), start).await;
        }
        Commands::Telemetry => {
            let mut collector = TelemetryCollector::new(None);
            let specs = collector.hardware_specs();
            tokio::time::sleep(Duration::from_millis(400)).await;
            let snap = collector.sample();
            println!("=== Hardware Specs ===");
            println!("Host:   {} ({})", specs.hostname, specs.os_name);
            println!(
                "CPU:    {} ({} threads, {} MHz)",
                specs.cpu_brand, specs.cpu_cores, specs.cpu_freq_mhz
            );
            println!(
                "GPU:    {:?} (driver {:?}, VRAM {:?} MB)",
                specs.gpu_name, specs.gpu_driver, specs.gpu_vram_mb
            );
            println!("RAM:    {:.1} GB", specs.mem_total_gb);
            println!("Disks:  {} mounted", specs.disks.len());
            println!("\n=== Live Telemetry ===");
            println!(
                "CPU:    {:.1}%  Temp: {:?} (source: {})",
                snap.cpu_load_pct, snap.cpu_temp_c, snap.cpu_temp_source
            );
            println!(
                "GPU:    {:?}%  Temp: {:?}°C  VRAM: {:?}/{:?} MB",
                snap.gpu_load_pct, snap.gpu_temp_c, snap.gpu_mem_used_mb, snap.gpu_mem_total_mb
            );
            println!(
                "RAM:    {:.1}/{:.1} GB ({:.1}%)",
                snap.mem_used_gb, snap.mem_total_gb, snap.mem_usage_pct
            );
            println!(
                "Disk:   {:.1}/{:.1} GB ({:.1}%)",
                snap.disk_used_gb, snap.disk_total_gb, snap.disk_usage_pct
            );
            println!(
                "Net:    ↓ {:.1} KB/s  ↑ {:.1} KB/s",
                snap.net_rx_kbps, snap.net_tx_kbps
            );
            println!(
                "Power:  AC={}  Battery={:?}%",
                snap.power.on_ac, snap.power.battery_pct
            );
            println!("FG Win: {:?}", get_foreground_info());
            println!("Game Dirs: {:?}", scan_game_directories());
            println!("Conflicts: {:?}", detect_official_conflicts());
        }
        Commands::VerifyLive { transport } => {
            println!("=== Black Shark Cooler Live Read/Write/Verify/Restore Suite ===");
            let client = CoolerClient::connect_auto(transport.into()).await?;
            let mut events = client.subscribe();

            let fw = client.query_firmware_version().await?;
            println!("[1/6] Firmware: {fw}");

            let orig_cooling = client.query_cooling_config().await?;
            let orig_rgb_sw = client.query_rgb_switch().await?;
            let orig_lcd_sw = client.query_lcd_switch().await?;
            let orig_src = client.query_cooling_source().await?;
            println!("[2/6] Saved original state:");
            println!("      cooling = {orig_cooling:?}");
            println!("      source  = {orig_src}");
            println!("      rgb_sw  = {orig_rgb_sw}");
            println!("      lcd_sw  = {orig_lcd_sw}");

            println!("[3/6] Probing 0x26 presets [is_smart=0..1, gear=1..4]:");
            for is_smart in 0..=1 {
                for gear in 1..=4 {
                    match client.query_any_cooling_config(is_smart, gear).await {
                        Ok(cfg) => println!("      (smart={is_smart}, gear={gear}) => {cfg:?}"),
                        Err(e) => println!("      (smart={is_smart}, gear={gear}) => {e}"),
                    }
                    tokio::time::sleep(Duration::from_millis(80)).await;
                }
            }

            // Wait one heartbeat before changing fan
            let mut before_rpm = None;
            let deadline = tokio::time::Instant::now() + Duration::from_millis(1600);
            while tokio::time::Instant::now() < deadline {
                if let Ok(Ok(DeviceEvent::Response {
                    response: Response::Heartbeat { rpm, .. },
                    ..
                })) = tokio::time::timeout(Duration::from_millis(400), events.recv()).await
                {
                    before_rpm = Some(rpm);
                    break;
                }
            }
            println!("[4/6] Fan write test (Fixed gear=2 @ 1600 RPM), before heartbeat={before_rpm:?}");
            client
                .set_cooling_config(CoolingConfig::Fixed {
                    flag: 0,
                    gear: 2,
                    rpm: 1600,
                })
                .await?;
            tokio::time::sleep(Duration::from_millis(250)).await;
            let readback_cooling = client.query_cooling_config().await?;
            println!("      0x25 readback = {readback_cooling:?}");
            let mut after_rpms = Vec::new();
            let dl2 = tokio::time::Instant::now() + Duration::from_secs(3);
            while tokio::time::Instant::now() < dl2 {
                if let Ok(Ok(DeviceEvent::Response {
                    response: Response::Heartbeat { rpm, .. },
                    ..
                })) = tokio::time::timeout(Duration::from_millis(500), events.recv()).await
                {
                    after_rpms.push(rpm);
                }
            }
            println!("      heartbeats after write (3s) = {after_rpms:?}");

            // Toggle RGB switch and read back, then restore
            let toggled = !orig_rgb_sw;
            println!("[5/6] RGB switch write test -> {toggled}");
            client.set_rgb_switch(toggled).await?;
            tokio::time::sleep(Duration::from_millis(200)).await;
            let rgb_rb1 = client.query_rgb_switch().await?;
            println!("      0x11 readback after toggle = {rgb_rb1}");
            client.set_rgb_switch(orig_rgb_sw).await?;
            tokio::time::sleep(Duration::from_millis(200)).await;
            let rgb_rb2 = client.query_rgb_switch().await?;
            println!("      0x11 readback after restore = {rgb_rb2}");

            // Push live IssueSystemInfo (0x07)
            let mut col = TelemetryCollector::new(None);
            let snap = col.sample();
            let now = Local::now();
            if let Request::IssueSystemInfo(items) = Request::issue_system_snapshot(
                snap.cpu_temp_c.unwrap_or(55.0).round() as u16,
                snap.cpu_load_pct.round() as u16,
                snap.gpu_temp_c.unwrap_or(45.0).round() as u16,
                snap.gpu_load_pct.unwrap_or(0.0).round() as u16,
                snap.mem_usage_pct.round() as u16,
                snap.disk_usage_pct.round() as u16,
                now.hour() as u8,
                now.minute() as u8,
            ) {
                client.issue_system_info(items).await?;
                println!(
                    "[6/6] IssueSystemInfo (0x07) pushed live (GPU={}°C, RAM={:.0}%, {:02}:{:02})",
                    snap.gpu_temp_c.unwrap_or(45.0).round(),
                    snap.mem_usage_pct,
                    now.hour(),
                    now.minute()
                );
            }

            // Restore original cooling config!
            client.set_cooling_config(orig_cooling.clone()).await?;
            tokio::time::sleep(Duration::from_millis(250)).await;
            let restored = client.query_cooling_config().await?;
            println!("      Restored 0x25 readback = {restored:?}");
            println!("=== VerifyLive COMPLETE ===");
        }
        Commands::Serve { port } => {
            let cfg_path = AppConfig::default_path();
            let handle = EngineHandle::new(cfg_path);
            let port = port.unwrap_or(handle.get_config().await.general.api_port);
            let _bg = handle.clone().spawn_background();
            serve_local_api(handle, port).await?;
        }
        Commands::Fan {
            transport,
            usb_path,
            device_id,
            switch,
            gear,
            flag,
            rpm,
        } => {
            let mut conn = connect_transport(transport, usb_path, device_id, None).await?;
            print_transport_info(&conn);
            let mut rx = conn.take_raw_rx().context("RX channel unavailable")?;
            let mut decoder = FrameDecoder::new();
            let start = Instant::now();

            if let Some(sw) = switch {
                send_and_wait(
                    &conn,
                    &mut rx,
                    &mut decoder,
                    "SetFanSwitch (0x20)",
                    Request::SetFanSwitch(sw.as_bool()),
                    Duration::from_millis(500),
                    start,
                )
                .await?;
            }
            if let (Some(g), Some(speed)) = (gear, rpm) {
                let cfg = CoolingConfig::Fixed {
                    flag: flag.unwrap_or(0),
                    gear: g,
                    rpm: speed,
                };
                send_and_wait(
                    &conn,
                    &mut rx,
                    &mut decoder,
                    "SetCoolingConfig (0x24)",
                    Request::SetCoolingConfig(cfg),
                    Duration::from_millis(500),
                    start,
                )
                .await?;
            }
        }
        Commands::Rgb {
            transport,
            usb_path,
            device_id,
            switch,
            mode,
            sub,
            param,
            brightness,
            speed,
            color,
        } => {
            let mut conn = connect_transport(transport, usb_path, device_id, None).await?;
            print_transport_info(&conn);
            let mut rx = conn.take_raw_rx().context("RX channel unavailable")?;
            let mut decoder = FrameDecoder::new();
            let start = Instant::now();

            if let Some(sw) = switch {
                send_and_wait(
                    &conn,
                    &mut rx,
                    &mut decoder,
                    "SetRgbLightingSwitch (0x10)",
                    Request::SetRgbLightingSwitch(sw.as_bool()),
                    Duration::from_millis(500),
                    start,
                )
                .await?;
            }
            if let Some(m) = mode {
                let (r, g, b) = parse_rgb_hex(&color)?;
                let cfg = RgbEffectConfig {
                    mode: m,
                    sub_mode: sub,
                    param,
                    brightness,
                    speed,
                    r,
                    g,
                    b,
                };
                send_and_wait(
                    &conn,
                    &mut rx,
                    &mut decoder,
                    "SetRgbLightingEffects (0x12)",
                    Request::SetRgbLightingEffects(cfg),
                    Duration::from_millis(500),
                    start,
                )
                .await?;
            }
        }
        Commands::Brb03Light {
            transport,
            usb_path,
            device_id,
            target,
            zone_or_gear,
            mode,
            sub,
            extra,
            param,
            brightness,
            speed,
            color,
        } => {
            let mut conn = connect_transport(transport, usb_path, device_id, None).await?;
            print_transport_info(&conn);
            let mut rx = conn.take_raw_rx().context("RX channel unavailable")?;
            let mut decoder = FrameDecoder::new();
            let start = Instant::now();
            let (r, g, b) = parse_rgb_hex(&color)?;

            if target.eq_ignore_ascii_case("gear") {
                let cfg = GearLightConfig {
                    gear: zone_or_gear,
                    mode,
                    brightness,
                    param,
                    r,
                    g,
                    b,
                };
                send_and_wait(
                    &conn,
                    &mut rx,
                    &mut decoder,
                    "SetGearLight (0x19)",
                    Request::SetGearLight(cfg),
                    Duration::from_millis(500),
                    start,
                )
                .await?;
            } else {
                let cfg = DecorativeLightConfig {
                    zone: zone_or_gear,
                    mode,
                    sub_mode: sub,
                    extra,
                    brightness,
                    param,
                    speed,
                    r,
                    g,
                    b,
                };
                send_and_wait(
                    &conn,
                    &mut rx,
                    &mut decoder,
                    "SetDecorativeLight (0x17)",
                    Request::SetDecorativeLight(cfg),
                    Duration::from_millis(500),
                    start,
                )
                .await?;
            }
        }
        Commands::AudioSync {
            transport,
            usb_path,
            device_id,
            secs,
            sensitivity,
        } => {
            let conn = connect_transport(transport, usb_path, device_id, None).await?;
            print_transport_info(&conn);
            let mon = AudioSpectrumMonitor::start(sensitivity);
            let start = Instant::now();
            println!("Streaming WASAPI loopback AudioSync (0x15) for {secs}s (sensitivity={sensitivity})...");
            let mut last = u8::MAX;
            while start.elapsed() < Duration::from_secs(secs) {
                let lvl = mon.current_level();
                if lvl != last {
                    last = lvl;
                    let req = Request::IssueAudioSpectrumLevel(lvl);
                    conn.send_raw(req.encode()?).await?;
                    println!("  [{:5.1}s] level = {lvl:3}/100", start.elapsed().as_secs_f32());
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        Commands::CheckUpdate => {
            let res = check_github_latest_release(env!("CARGO_PKG_VERSION"))
                .await
                .map_err(|e| anyhow::anyhow!(e))?;
            println!("Current version: v{}", res.current_version);
            println!("Latest version:  v{}", res.latest_version);
            println!(
                "Update status:   {}",
                if res.has_update {
                    "NEW VERSION AVAILABLE"
                } else {
                    "Up to date"
                }
            );
            println!("Release URL:     {}", res.release_url);
            if let Some(msi) = res.msi_download_url {
                println!("MSI Asset:       {msi}");
            }
            if let Some(nsis) = res.nsis_download_url {
                println!("NSIS Asset:      {nsis}");
            }
        }
        Commands::Lcd {
            transport,
            usb_path,
            device_id,
            switch,
            template,
            slots,
        } => {
            let mut conn = connect_transport(transport, usb_path, device_id, None).await?;
            print_transport_info(&conn);
            let mut rx = conn.take_raw_rx().context("RX channel unavailable")?;
            let mut decoder = FrameDecoder::new();
            let start = Instant::now();

            if let Some(sw) = switch {
                send_and_wait(
                    &conn,
                    &mut rx,
                    &mut decoder,
                    "SetLcdScreenSwitch (0xC0)",
                    Request::SetLcdScreenSwitch(sw.as_bool()),
                    Duration::from_millis(500),
                    start,
                )
                .await?;
            }
            if let Some(slot_str) = slots {
                let metrics: Vec<LcdMetricKind> = slot_str
                    .split(',')
                    .filter(|s| !s.trim().is_empty())
                    .map(parse_lcd_metric)
                    .collect::<Result<_>>()?;
                if metrics.is_empty() {
                    bail!("--slots requires at least one metric");
                }
                send_and_wait(
                    &conn,
                    &mut rx,
                    &mut decoder,
                    "SetLcdShowPos (0xC2)",
                    Request::set_lcd_slots(0, &metrics),
                    Duration::from_millis(500),
                    start,
                )
                .await?;
            } else if let Some(tpl_id) = template {
                let presets = LcdLayoutTemplate::builtin_presets();
                let tpl = presets
                    .iter()
                    .find(|p| p.id.eq_ignore_ascii_case(&tpl_id))
                    .with_context(|| {
                        format!(
                            "unknown template '{tpl_id}' (expected: {})",
                            presets.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(", ")
                        )
                    })?;
                send_and_wait(
                    &conn,
                    &mut rx,
                    &mut decoder,
                    &format!("SetLcdShowPos template={} (0xC2)", tpl.id),
                    Request::SetLcdShowPos {
                        flag: tpl.flag,
                        items: tpl.to_lcd_show_items(),
                    },
                    Duration::from_millis(500),
                    start,
                )
                .await?;
            }
        }
    }

    Ok(())
}
