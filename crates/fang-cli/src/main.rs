//! Entry point for the `fang` CLI and local Web Control Panel daemon.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use clap::Parser;
use fang_hub::DaemonState;
use fang_hw::{DeviceRegistry, LightingProtocol};
use fang_presets::{ProfileStore, apply_profile_all};
use fang_usb::{
    DeviceSession, DiscoveredDevice, HidApiTransport, HidTransport, VirtualTransport,
    generate_udev_rules,
};
use fang_wire::{
    DeviceMode, DpiStages, DpiValue, LightingEffect, PollingProtocol, PollingRate, Rgb, ScrollMode,
    Storage, WaveDirection,
};
use tracing_subscriber::EnvFilter;

use crate::cli::{
    Cli, Command, DpiCommand, LogFormat, ModeCommand, PollCommand, PowerCommand, ProfileCommand,
    RgbCommand, ScrollCommand,
};

fn main() -> Result<()> {
    // Use a single-threaded Tokio runtime with a capped blocking pool (max 2 threads,
    // 512 KiB stacks) instead of spawning one OS worker thread per logical CPU core.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(2)
        .thread_stack_size(512 * 1024)
        .build()
        .context("failed to initialize Tokio runtime")?;
    rt.block_on(async_main())
}

async fn async_main() -> Result<()> {
    let args = Cli::parse();
    init_logging(args.log_format);

    let mut registry = DeviceRegistry::builtin();
    // Auto-load user TOML device overlays from the platform config directory so new
    // USB VID:PID definitions and quirks work immediately without recompiling.
    if let Some(default_overlay_dir) = fang_presets::ProfileStore::default_dir().parent() {
        let devices_dir = default_overlay_dir.join("devices");
        if devices_dir.is_dir() {
            let _ = registry.load_overlay_dir(&devices_dir);
        }
    }
    if let Some(dir) = &args.devices_dir {
        let _ = registry.load_overlay_dir(dir)?;
    }

    let profiles = ProfileStore::new(
        args.profiles_dir
            .clone()
            .unwrap_or_else(ProfileStore::default_dir),
    );

    let transport: Arc<dyn HidTransport> = if args.r#virtual {
        Arc::new(VirtualTransport::demo_desk(&registry))
    } else {
        Arc::new(HidApiTransport::new())
    };

    let command = args.command.unwrap_or_else(|| {
        open_control_panel_in_browser("127.0.0.1", 41937);
        Command::Serve(crate::cli::ServeArgs {
            host: "127.0.0.1".to_owned(),
            port: 41937,
        })
    });

    match command {
        Command::Version => cmd_version(args.json),
        Command::Catalog { query } => cmd_catalog(&registry, query.as_deref(), args.json),
        Command::Udev => {
            print!("{}", generate_udev_rules(&registry));
            Ok(())
        }
        Command::Doctor => cmd_doctor(transport.as_ref(), &registry, args.r#virtual, args.json),
        Command::List => cmd_list(transport.as_ref(), &registry, args.json),
        Command::Info { device } => {
            cmd_info(transport.as_ref(), &registry, device.as_deref(), args.json)
        }
        Command::Dpi { action } => cmd_dpi(transport.as_ref(), &registry, action, args.json),
        Command::Poll { action } => cmd_poll(transport.as_ref(), &registry, action, args.json),
        Command::Rgb { action } => cmd_rgb(transport.as_ref(), &registry, action, args.json),
        Command::Battery => cmd_battery(transport.as_ref(), &registry, args.json),
        Command::Power { action } => cmd_power(transport.as_ref(), &registry, action, args.json),
        Command::Scroll { action } => cmd_scroll(transport.as_ref(), &registry, action, args.json),
        Command::Mode { action } => cmd_mode(transport.as_ref(), &registry, action, args.json),
        Command::Profile { action } => {
            cmd_profile(transport.as_ref(), &registry, &profiles, action, args.json)
        }
        Command::Serve(serve_args) => {
            let state = Arc::new(DaemonState::new(
                registry,
                transport,
                profiles,
                args.r#virtual,
            ));
            println!(
                "Fang v{} Control Panel listening on http://{}:{} (mode: {})",
                env!("CARGO_PKG_VERSION"),
                serve_args.host,
                serve_args.port,
                if args.r#virtual { "virtual" } else { "hidapi" }
            );
            fang_hub::serve(&serve_args.host, serve_args.port, state).await?;
            Ok(())
        }
    }
}

fn open_control_panel_in_browser(host: &str, port: u16) {
    let url = format!("http://{host}:{port}");
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", &url])
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(&url).spawn();
}

fn init_logging(format: LogFormat) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    match format {
        LogFormat::Pretty => builder.with_target(false).init(),
        LogFormat::Json => builder.json().init(),
    }
}

fn select_device(
    devices: &[DiscoveredDevice],
    selector: Option<&str>,
    predicate: impl Fn(&DiscoveredDevice) -> bool,
    capability_hint: &str,
) -> Result<DiscoveredDevice> {
    if let Some(sel) = selector {
        let lower = sel.to_ascii_lowercase();
        devices
            .iter()
            .find(|d| {
                d.id.eq_ignore_ascii_case(&lower)
                    || d.spec.slug.eq_ignore_ascii_case(&lower)
                    || d.spec.name.to_ascii_lowercase().contains(&lower)
                    || format!("{:04x}", d.pid) == lower
            })
            .cloned()
            .with_context(|| format!("device `{sel}` not found"))
    } else {
        devices
            .iter()
            .find(|d| predicate(d))
            .cloned()
            .with_context(|| {
                format!(
                    "no connected Razer peripheral supporting `{capability_hint}` found (tip: try `--virtual` to test simulated hardware)"
                )
            })
    }
}

fn open_selected(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    selector: Option<&str>,
    predicate: impl Fn(&DiscoveredDevice) -> bool,
    capability_hint: &str,
) -> Result<DeviceSession> {
    let devices = transport.enumerate(registry)?;
    let chosen = select_device(&devices, selector, predicate, capability_hint)?;
    let handle = transport.open(&chosen)?;
    Ok(DeviceSession::new(chosen, handle))
}

fn cmd_version(json: bool) -> Result<()> {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "name": "fang",
                "version": env!("CARGO_PKG_VERSION"),
                "license": "MIT OR Apache-2.0",
                "repository": "https://github.com/root-Ultima/Fang",
            }))?
        );
    } else {
        println!("fang {}", env!("CARGO_PKG_VERSION"));
        println!("Ultra-lightweight pure-Rust Razer Synapse replacement");
        println!("License: MIT OR Apache-2.0");
    }
    Ok(())
}

fn cmd_catalog(registry: &DeviceRegistry, query: Option<&str>, json: bool) -> Result<()> {
    let items = registry.search(query.unwrap_or(""));
    if json {
        println!("{}", serde_json::to_string_pretty(&items)?);
        return Ok(());
    }
    println!(
        "{:<10} {:<11} {:<30} {:<42} {:<8}",
        "VID:PID", "CATEGORY", "SLUG", "NAME", "MAX DPI"
    );
    println!("{}", "-".repeat(105));
    for spec in &items {
        let dpi = if spec.capabilities.max_dpi > 0 {
            spec.capabilities.max_dpi.to_string()
        } else {
            "-".to_owned()
        };
        println!(
            "1532:{:04X}  {:<11} {:<30} {:<42} {:<8}",
            spec.pid,
            spec.category.to_string(),
            spec.slug,
            spec.name,
            dpi
        );
    }
    println!(
        "\nTotal matching devices: {} (built-in catalog: {})",
        items.len(),
        registry.len()
    );
    Ok(())
}

fn cmd_doctor(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    virtual_mode: bool,
    json: bool,
) -> Result<()> {
    let discovered = transport.enumerate(registry);
    let (ok, count, detail) = match discovered {
        Ok(devs) => (
            true,
            devs.len(),
            format!("{} Razer peripheral(s) detected", devs.len()),
        ),
        Err(err) => (false, 0, err.to_string()),
    };

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": ok,
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
                "transport": if virtual_mode { "virtual" } else { "hidapi" },
                "catalog_devices": registry.len(),
                "detected_devices": count,
                "detail": detail,
            }))?
        );
        return Ok(());
    }

    println!("Fang Doctor (v{})", env!("CARGO_PKG_VERSION"));
    println!(
        "  Platform   : {}/{}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!(
        "  Transport  : {}",
        if virtual_mode {
            "Virtual Demo Bus"
        } else {
            "Native Pure-Rust HIDAPI"
        }
    );
    println!(
        "  Catalog    : {} known Razer PIDs (+ generic 0x1532 fallback)",
        registry.len()
    );
    println!(
        "  Status     : {} ({})",
        if ok { "OK" } else { "WARN" },
        detail
    );
    if cfg!(target_os = "linux") && !virtual_mode {
        println!(
            "  Linux Tip  : Run `fang udev | sudo tee /etc/udev/rules.d/70-fang.rules` for rootless USB HID access."
        );
    } else if cfg!(target_os = "macos") && !virtual_mode {
        println!(
            "  macOS Tip  : Grant Input Monitoring permission to your terminal for keyboard control collections."
        );
    } else if cfg!(target_os = "windows") && !virtual_mode {
        println!(
            "  Windows Tip: Close Razer Synapse completely so it does not compete for feature reports."
        );
    }
    Ok(())
}

fn cmd_list(transport: &dyn HidTransport, registry: &DeviceRegistry, json: bool) -> Result<()> {
    let devices = transport.enumerate(registry)?;
    let mut snapshots = Vec::with_capacity(devices.len());
    for dev in devices {
        let handle = transport.open(&dev)?;
        let mut session = DeviceSession::new(dev, handle);
        snapshots.push(session.read_snapshot());
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&snapshots)?);
        return Ok(());
    }

    if snapshots.is_empty() {
        println!("No Razer peripherals detected.");
        println!(
            "Tip: Run `fang --virtual list` to explore with simulated hardware, or `fang doctor` to diagnose permissions."
        );
        return Ok(());
    }

    println!(
        "{:<28} {:<10} {:<10} {:<10} {:<10} {:<10}",
        "ID", "VID:PID", "FW", "DPI", "POLL", "BATTERY"
    );
    println!("{}", "-".repeat(84));
    for snap in &snapshots {
        let fw = snap
            .firmware
            .map_or_else(|| "-".to_owned(), |f| f.to_string());
        let dpi = snap.dpi.map_or_else(|| "-".to_owned(), |d| d.x.to_string());
        let poll = snap
            .polling_rate
            .map_or_else(|| "-".to_owned(), |p| format!("{}Hz", p.as_hz()));
        let bat = snap.battery.map_or_else(
            || "-".to_owned(),
            |b| format!("{}%{}", b.percent, if b.charging { "+" } else { "" }),
        );
        println!(
            "{:<28} 1532:{:04X}  {:<10} {:<10} {:<10} {:<10}",
            snap.id, snap.pid, fw, dpi, poll, bat
        );
    }
    Ok(())
}

fn cmd_info(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    selector: Option<&str>,
    json: bool,
) -> Result<()> {
    let mut session = open_selected(transport, registry, selector, |_| true, "any")?;
    let snap = session.read_snapshot();
    if json {
        println!("{}", serde_json::to_string_pretty(&snap)?);
        return Ok(());
    }
    println!("Device     : {} ({})", snap.spec.name, snap.id);
    println!(
        "USB ID     : 1532:{:04X} (TX 0x{:02X}, Report ID 0x{:02X})",
        snap.pid, snap.spec.tx_ids.default, snap.spec.report_id
    );
    println!(
        "Category   : {} ({})",
        snap.spec.category,
        if snap.spec.wireless {
            "Wireless"
        } else {
            "Wired"
        }
    );
    if let Some(fw) = snap.firmware {
        println!("Firmware   : {fw}");
    }
    if let Some(mode) = snap.device_mode {
        println!("Mode       : {mode:?}");
    }
    if let Some(dpi) = snap.dpi {
        println!(
            "DPI        : {dpi} (max {})",
            snap.spec.capabilities.max_dpi
        );
    }
    if let Some(stages) = &snap.dpi_stages {
        let list: Vec<String> = stages
            .stages
            .iter()
            .enumerate()
            .map(|(i, s)| {
                if usize::from(stages.active_stage) == i + 1 {
                    format!("[{}]", s.x)
                } else {
                    s.x.to_string()
                }
            })
            .collect();
        println!("DPI Stages : {}", list.join(" / "));
    }
    if let Some(poll) = snap.polling_rate {
        println!("Polling    : {poll}");
    }
    if let Some(bat) = snap.battery {
        println!(
            "Battery    : {}% ({})",
            bat.percent,
            if bat.charging {
                "charging"
            } else {
                "discharging"
            }
        );
    }
    if let Some(br) = snap.brightness {
        println!("Brightness : {br}/255 ({}%)", u16::from(br) * 100 / 255);
    }
    if let Some(scroll) = snap.scroll_mode {
        println!(
            "Scroll     : {:?} (smart_reel={}, accel={})",
            scroll,
            snap.smart_reel.unwrap_or(false),
            snap.scroll_acceleration.unwrap_or(false)
        );
    }
    Ok(())
}

fn cmd_dpi(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    action: DpiCommand,
    json: bool,
) -> Result<()> {
    match action {
        DpiCommand::Get { device } => {
            let mut session = open_selected(
                transport,
                registry,
                device.as_deref(),
                |d| d.spec.capabilities.dpi,
                "dpi",
            )?;
            let dpi = session.dpi()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&dpi)?);
            } else {
                println!("{}: {dpi}", session.device().id);
            }
        }
        DpiCommand::Set { x, y, device, save } => {
            let mut session = open_selected(
                transport,
                registry,
                device.as_deref(),
                |d| d.spec.capabilities.dpi,
                "dpi",
            )?;
            let actual = session.set_dpi(DpiValue::xy(x, y.unwrap_or(x)), save)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&actual)?);
            } else {
                println!("{}: DPI set to {actual}", session.device().id);
            }
        }
        DpiCommand::Stages {
            values,
            active,
            device,
        } => {
            let mut session = open_selected(
                transport,
                registry,
                device.as_deref(),
                |d| d.spec.capabilities.dpi_stages,
                "dpi_stages",
            )?;
            let result = if let Some(csv) = values {
                let parsed: Result<Vec<DpiValue>> = csv
                    .split(',')
                    .map(|part| {
                        let v: u16 = part
                            .trim()
                            .parse()
                            .with_context(|| format!("invalid DPI stage `{part}`"))?;
                        Ok(DpiValue::symmetric(v))
                    })
                    .collect();
                let stages = DpiStages {
                    active_stage: active,
                    stages: parsed?,
                };
                session.set_dpi_stages(&stages)?
            } else {
                session.dpi_stages()?
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let list: Vec<String> = result.stages.iter().map(|d| d.x.to_string()).collect();
                println!(
                    "{}: stages [{}] (active #{})",
                    session.device().id,
                    list.join(", "),
                    result.active_stage
                );
            }
        }
    }
    Ok(())
}

fn cmd_poll(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    action: PollCommand,
    json: bool,
) -> Result<()> {
    match action {
        PollCommand::Get { device } => {
            let mut session = open_selected(
                transport,
                registry,
                device.as_deref(),
                |d| d.spec.capabilities.polling != PollingProtocol::None,
                "polling_rate",
            )?;
            let rate = session.polling_rate()?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "device": session.device().id, "hz": rate.as_hz() })
                    )?
                );
            } else {
                println!("{}: {rate}", session.device().id);
            }
        }
        PollCommand::Set { hz, device } => {
            let rate = PollingRate::from_hz(hz)?;
            let mut session = open_selected(
                transport,
                registry,
                device.as_deref(),
                |d| d.spec.capabilities.polling != PollingProtocol::None,
                "polling_rate",
            )?;
            let actual = session.set_polling_rate(rate)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "device": session.device().id, "hz": actual.as_hz() })
                    )?
                );
            } else {
                println!("{}: polling rate set to {actual}", session.device().id);
            }
        }
    }
    Ok(())
}

fn apply_rgb_targets(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    selector: Option<&str>,
    effect: &LightingEffect,
    save: bool,
    json: bool,
) -> Result<()> {
    let devices = transport.enumerate(registry)?;
    let targets: Vec<DiscoveredDevice> = if let Some(sel) = selector {
        vec![select_device(
            &devices,
            Some(sel),
            |d| d.spec.capabilities.lighting != LightingProtocol::None,
            "lighting",
        )?]
    } else {
        devices
            .into_iter()
            .filter(|d| d.spec.capabilities.lighting != LightingProtocol::None)
            .collect()
    };

    if targets.is_empty() {
        bail!("no RGB-capable Razer peripherals connected");
    }

    let storage = if save {
        Storage::VarStore
    } else {
        Storage::NoStore
    };

    let mut applied = Vec::new();
    for dev in targets {
        let handle = transport.open(&dev)?;
        let mut session = DeviceSession::new(dev, handle);
        session.set_effect(effect, storage, None)?;
        applied.push(session.device().id.clone());
    }

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "devices": applied,
                "effect": effect,
                "persisted": save,
            }))?
        );
    } else {
        println!("Applied {effect:?} to {}", applied.join(", "));
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn cmd_rgb(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    action: RgbCommand,
    json: bool,
) -> Result<()> {
    match action {
        RgbCommand::Off { device, save } => apply_rgb_targets(
            transport,
            registry,
            device.as_deref(),
            &LightingEffect::Off,
            save,
            json,
        ),
        RgbCommand::Static {
            color,
            device,
            save,
        } => {
            let rgb = Rgb::parse(&color)?;
            apply_rgb_targets(
                transport,
                registry,
                device.as_deref(),
                &LightingEffect::Static { color: rgb },
                save,
                json,
            )
        }
        RgbCommand::Spectrum { device, save } => apply_rgb_targets(
            transport,
            registry,
            device.as_deref(),
            &LightingEffect::Spectrum,
            save,
            json,
        ),
        RgbCommand::Wave {
            direction,
            device,
            save,
        } => {
            let dir = if direction.eq_ignore_ascii_case("left") {
                WaveDirection::Left
            } else {
                WaveDirection::Right
            };
            apply_rgb_targets(
                transport,
                registry,
                device.as_deref(),
                &LightingEffect::Wave {
                    direction: dir,
                    speed: 0x28,
                },
                save,
                json,
            )
        }
        RgbCommand::Breathing {
            color1,
            color2,
            device,
            save,
        } => {
            let effect = match (color1, color2) {
                (Some(c1), Some(c2)) => LightingEffect::BreathingDual {
                    primary: Rgb::parse(&c1)?,
                    secondary: Rgb::parse(&c2)?,
                },
                (Some(c1), None) => LightingEffect::BreathingSingle {
                    color: Rgb::parse(&c1)?,
                },
                _ => LightingEffect::BreathingRandom,
            };
            apply_rgb_targets(transport, registry, device.as_deref(), &effect, save, json)
        }
        RgbCommand::Brightness {
            level,
            device,
            save,
        } => {
            let mut session = open_selected(
                transport,
                registry,
                device.as_deref(),
                |d| d.spec.capabilities.lighting != LightingProtocol::None,
                "lighting",
            )?;
            let storage = if save {
                Storage::VarStore
            } else {
                Storage::NoStore
            };
            let val = if let Some(raw) = level {
                let b = if let Some(pct_str) = raw.strip_suffix('%') {
                    let pct: u16 = pct_str.trim().parse().context("invalid brightness %")?;
                    u8::try_from((pct.min(100) * 255 + 50) / 100).unwrap_or(255)
                } else {
                    raw.trim().parse().context("invalid brightness (0..=255)")?
                };
                session.set_brightness(b, storage, None)?
            } else {
                session.brightness(None)?
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "device": session.device().id, "brightness": val })
                    )?
                );
            } else {
                println!(
                    "{}: brightness {val}/255 ({}%)",
                    session.device().id,
                    u16::from(val) * 100 / 255
                );
            }
            Ok(())
        }
    }
}

fn cmd_battery(transport: &dyn HidTransport, registry: &DeviceRegistry, json: bool) -> Result<()> {
    let devices = transport.enumerate(registry)?;
    let mut rows = Vec::new();
    for dev in devices {
        if !dev.spec.capabilities.battery {
            continue;
        }
        let handle = transport.open(&dev)?;
        let mut session = DeviceSession::new(dev, handle);
        let status = session.battery()?;
        rows.push(serde_json::json!({
            "id": session.device().id,
            "name": session.spec().name,
            "percent": status.percent,
            "charging": status.charging,
        }));
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }

    if rows.is_empty() {
        println!("No wireless Razer peripherals with battery telemetry detected.");
        return Ok(());
    }

    for row in &rows {
        println!(
            "{:<30} {}% ({})",
            row["name"].as_str().unwrap_or(""),
            row["percent"],
            if row["charging"].as_bool().unwrap_or(false) {
                "charging"
            } else {
                "discharging"
            }
        );
    }
    Ok(())
}

fn cmd_power(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    action: PowerCommand,
    json: bool,
) -> Result<()> {
    match action {
        PowerCommand::Idle { seconds, device } => {
            let mut session = open_selected(
                transport,
                registry,
                device.as_deref(),
                |d| d.spec.capabilities.idle_timer,
                "idle_timer",
            )?;
            let val = match seconds {
                Some(secs) => session.set_idle_time(secs)?,
                None => session.idle_time()?,
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "device": session.device().id, "idle_seconds": val })
                    )?
                );
            } else {
                println!("{}: idle sleep timer = {val}s", session.device().id);
            }
        }
        PowerCommand::LowBattery { percent, device } => {
            let mut session = open_selected(
                transport,
                registry,
                device.as_deref(),
                |d| d.spec.capabilities.low_battery_threshold,
                "low_battery_threshold",
            )?;
            let val = match percent {
                Some(pct) => session.set_low_battery_percent(pct)?,
                None => session.low_battery_percent()?,
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "device": session.device().id, "low_battery_percent": val })
                    )?
                );
            } else {
                println!("{}: low-battery threshold = {val}%", session.device().id);
            }
        }
    }
    Ok(())
}

fn parse_bool_toggle(value: &str) -> Result<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "enable" | "enabled" => Ok(true),
        "off" | "false" | "0" | "disable" | "disabled" => Ok(false),
        other => bail!("invalid toggle `{other}` (expected `on` or `off`)"),
    }
}

fn cmd_scroll(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    action: ScrollCommand,
    json: bool,
) -> Result<()> {
    match action {
        ScrollCommand::Mode { mode, device } => {
            let parsed = match mode.trim().to_ascii_lowercase().as_str() {
                "tactile" | "notch" | "notched" => ScrollMode::Tactile,
                "free" | "freespin" | "free-spin" | "free_spin" => ScrollMode::FreeSpin,
                other => bail!("invalid scroll mode `{other}` (expected `tactile` or `free-spin`)"),
            };
            let mut session = open_selected(
                transport,
                registry,
                device.as_deref(),
                |d| d.spec.capabilities.scroll_wheel,
                "scroll_wheel",
            )?;
            let actual = session.set_scroll_mode(parsed)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "device": session.device().id, "scroll_mode": actual })
                    )?
                );
            } else {
                println!("{}: scroll mode set to {actual:?}", session.device().id);
            }
        }
        ScrollCommand::SmartReel { state, device } => {
            let enabled = parse_bool_toggle(&state)?;
            let mut session = open_selected(
                transport,
                registry,
                device.as_deref(),
                |d| d.spec.capabilities.scroll_wheel,
                "scroll_wheel",
            )?;
            let actual = session.set_smart_reel(enabled)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "device": session.device().id, "smart_reel": actual })
                    )?
                );
            } else {
                println!("{}: Smart-Reel = {actual}", session.device().id);
            }
        }
        ScrollCommand::Accel { state, device } => {
            let enabled = parse_bool_toggle(&state)?;
            let mut session = open_selected(
                transport,
                registry,
                device.as_deref(),
                |d| d.spec.capabilities.scroll_wheel,
                "scroll_wheel",
            )?;
            let actual = session.set_scroll_acceleration(enabled)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "device": session.device().id, "scroll_acceleration": actual })
                    )?
                );
            } else {
                println!("{}: scroll acceleration = {actual}", session.device().id);
            }
        }
    }
    Ok(())
}

fn cmd_mode(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    action: ModeCommand,
    json: bool,
) -> Result<()> {
    match action {
        ModeCommand::Get { device } => {
            let mut session =
                open_selected(transport, registry, device.as_deref(), |_| true, "any")?;
            let mode = session.device_mode()?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "device": session.device().id, "mode": mode })
                    )?
                );
            } else {
                println!("{}: {mode:?}", session.device().id);
            }
        }
        ModeCommand::Normal { device } => {
            let devices = transport.enumerate(registry)?;
            let targets: Vec<DiscoveredDevice> = if let Some(sel) = device.as_deref() {
                vec![select_device(&devices, Some(sel), |_| true, "any")?]
            } else {
                devices
            };
            let mut restored = Vec::new();
            for dev in targets {
                let handle = transport.open(&dev)?;
                let mut session = DeviceSession::new(dev, handle);
                session.set_device_mode(DeviceMode::Normal)?;
                restored.push(session.device().id.clone());
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "restored_normal_mode": restored })
                    )?
                );
            } else {
                println!("Restored Normal Mode (0x00) on: {}", restored.join(", "));
            }
        }
    }
    Ok(())
}

fn cmd_profile(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    store: &ProfileStore,
    action: ProfileCommand,
    json: bool,
) -> Result<()> {
    match action {
        ProfileCommand::List => {
            let profiles = store.list()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&profiles)?);
                return Ok(());
            }
            for p in &profiles {
                println!(
                    "{:<22} {:<10} {}",
                    p.name,
                    if p.builtin { "[preset]" } else { "[user]" },
                    p.description
                );
            }
        }
        ProfileCommand::Show { name } => {
            let profile = store.get(&name)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&profile)?);
            } else {
                println!("{}", toml::to_string_pretty(&profile)?);
            }
        }
        ProfileCommand::Apply { name, dry_run } => {
            let profile = store.get(&name)?;
            let report = apply_profile_all(transport, registry, &profile, dry_run)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
                return Ok(());
            }
            println!(
                "{} profile `{}`:",
                if dry_run { "Dry-run for" } else { "Applied" },
                report.profile
            );
            for dev in &report.devices {
                println!("  • {} ({})", dev.device_name, dev.device_id);
                for item in &dev.applied {
                    println!("      ✓ {item}");
                }
                for skip in &dev.skipped {
                    println!("      · skipped {skip}");
                }
                for err in &dev.errors {
                    println!("      ✗ {err}");
                }
            }
        }
    }
    Ok(())
}
