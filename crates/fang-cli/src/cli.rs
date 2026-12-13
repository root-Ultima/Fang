//! Command-line argument schema for the `fang` binary.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Fang — Ultra-lightweight, 100% pure Rust replacement for Razer Synapse.
#[derive(Debug, Parser)]
#[command(
    name = "fang",
    version,
    about = "Fang — Ultra-lightweight Rust userspace driver and Synapse replacement for Razer peripherals",
    propagate_version = true
)]
pub struct Cli {
    /// Use the built-in wire-accurate virtual Razer desk (4 simulated devices) instead of physical USB hardware.
    #[arg(long, global = true, env = "FANG_VIRTUAL")]
    pub r#virtual: bool,

    /// Output machine-readable JSON instead of human tables.
    #[arg(long, global = true)]
    pub json: bool,

    /// Optional directory containing custom `*.toml` Razer device overlays.
    #[arg(long, global = true, env = "FANG_DEVICES_DIR")]
    pub devices_dir: Option<PathBuf>,

    /// Optional directory containing user `*.toml` profiles.
    #[arg(long, global = true, env = "FANG_PROFILES_DIR")]
    pub profiles_dir: Option<PathBuf>,

    /// Log output format (`pretty` or `json`).
    #[arg(long, global = true, default_value = "pretty", env = "FANG_LOG_FORMAT")]
    pub log_format: LogFormat,

    /// Subcommand to execute (defaults to launching the Web Control Panel).
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Structured logging output format.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum LogFormat {
    /// Human-friendly colored logs.
    Pretty,
    /// Structured JSON logs.
    Json,
}

/// Top-level `fang` commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// List connected Razer peripherals and live telemetry.
    List,

    /// Inspect full live telemetry and capabilities for one peripheral.
    Info {
        /// Device ID or slug (defaults to the first connected peripheral).
        device: Option<String>,
    },

    /// Read or set mouse DPI and onboard DPI stages.
    Dpi {
        #[command(subcommand)]
        action: DpiCommand,
    },

    /// Read or set USB polling rate (125–8000 Hz HyperPolling).
    Poll {
        #[command(subcommand)]
        action: PollCommand,
    },

    /// Control Razer Chroma RGB lighting effects and brightness.
    Rgb {
        #[command(subcommand)]
        action: RgbCommand,
    },

    /// Show battery percentage and charging status for wireless Razer peripherals.
    Battery,

    /// Configure wireless idle sleep timer and low-battery threshold.
    Power {
        #[command(subcommand)]
        action: PowerCommand,
    },

    /// Configure Basilisk HyperScroll wheel mode, acceleration, and Smart-Reel.
    Scroll {
        #[command(subcommand)]
        action: ScrollCommand,
    },

    /// Inspect or restore device mode (`normal` frees devices stuck in Synapse Driver Mode).
    Mode {
        #[command(subcommand)]
        action: ModeCommand,
    },

    /// Manage and apply declarative TOML peripheral profiles.
    Profile {
        #[command(subcommand)]
        action: ProfileCommand,
    },

    /// Search Fang's built-in catalog of 200+ USB peripherals across 35+ brands.
    Catalog {
        /// Optional search filter (model name, category, or hex PID).
        query: Option<String>,
    },

    /// Generate Linux `/etc/udev/rules.d/70-fang.rules` for rootless hidraw access.
    Udev,

    /// Diagnose USB HID permissions, backend health, and connected peripherals.
    Doctor,

    /// Launch the lightweight local HTTP API and embedded Web Control Panel.
    Serve(ServeArgs),

    /// Print version, build details, and license information.
    Version,
}

/// Mouse DPI subcommands.
#[derive(Debug, Subcommand)]
pub enum DpiCommand {
    /// Read current DPI X/Y.
    Get {
        /// Target mouse ID/slug (optional when only one mouse is connected).
        #[arg(short, long)]
        device: Option<String>,
    },
    /// Set DPI X (and optional independent Y).
    Set {
        /// Horizontal DPI (100–45000, clamped to device max).
        x: u16,
        /// Optional vertical DPI (defaults to X).
        y: Option<u16>,
        /// Target mouse ID/slug.
        #[arg(short, long)]
        device: Option<String>,
        /// Persist to onboard VARSTORE instead of session NOSTORE.
        #[arg(long)]
        save: bool,
    },
    /// Read or write 1–5 onboard DPI stages.
    Stages {
        /// Comma-separated DPI values (e.g., `800,1600,3200`). Omit to read current stages.
        values: Option<String>,
        /// 1-based active stage index.
        #[arg(long, default_value_t = 1)]
        active: u8,
        /// Target mouse ID/slug.
        #[arg(short, long)]
        device: Option<String>,
    },
}

/// USB polling rate subcommands.
#[derive(Debug, Subcommand)]
pub enum PollCommand {
    /// Read current USB polling rate.
    Get {
        /// Target device ID/slug.
        #[arg(short, long)]
        device: Option<String>,
    },
    /// Set USB polling rate in Hz (125, 250, 500, 1000, 2000, 4000, 8000).
    Set {
        /// Polling rate in Hertz.
        hz: u16,
        /// Target device ID/slug.
        #[arg(short, long)]
        device: Option<String>,
    },
}

/// Chroma RGB lighting subcommands.
#[derive(Debug, Subcommand)]
pub enum RgbCommand {
    /// Turn lighting off.
    Off {
        /// Target device ID/slug (applies to all RGB devices if omitted).
        #[arg(short, long)]
        device: Option<String>,
        /// Persist to onboard VARSTORE.
        #[arg(long)]
        save: bool,
    },
    /// Set solid static color (`#00FF66`, `cyan`, `razer`, etc.).
    Static {
        /// Hex color (`#RRGGBB` / `RRGGBB`) or color name.
        color: String,
        /// Target device ID/slug (applies to all RGB devices if omitted).
        #[arg(short, long)]
        device: Option<String>,
        /// Persist to onboard VARSTORE.
        #[arg(long)]
        save: bool,
    },
    /// Set continuous rainbow spectrum cycling.
    Spectrum {
        /// Target device ID/slug.
        #[arg(short, long)]
        device: Option<String>,
        /// Persist to onboard VARSTORE.
        #[arg(long)]
        save: bool,
    },
    /// Set travelling Chroma wave.
    Wave {
        /// Wave direction (`right` or `left`).
        #[arg(default_value = "right")]
        direction: String,
        /// Target device ID/slug.
        #[arg(short, long)]
        device: Option<String>,
        /// Persist to onboard VARSTORE.
        #[arg(long)]
        save: bool,
    },
    /// Set breathing effect (random if no color given, or 1–2 colors).
    Breathing {
        /// Optional primary color.
        color1: Option<String>,
        /// Optional secondary color.
        color2: Option<String>,
        /// Target device ID/slug.
        #[arg(short, long)]
        device: Option<String>,
        /// Persist to onboard VARSTORE.
        #[arg(long)]
        save: bool,
    },
    /// Get or set LED brightness (`0..=255` or `0%..=100%`).
    Brightness {
        /// Brightness level (`0..=255`, or `0%..=100%`). Omit to read current brightness.
        level: Option<String>,
        /// Target device ID/slug.
        #[arg(short, long)]
        device: Option<String>,
        /// Persist to onboard VARSTORE.
        #[arg(long)]
        save: bool,
    },
}

/// Wireless power subcommands.
#[derive(Debug, Subcommand)]
pub enum PowerCommand {
    /// Get or set wireless idle sleep timer (`60..=900` seconds).
    Idle {
        /// Sleep timeout in seconds (omit to read).
        seconds: Option<u16>,
        /// Target wireless device ID/slug.
        #[arg(short, long)]
        device: Option<String>,
    },
    /// Get or set low-battery warning percentage (`5..=25`).
    LowBattery {
        /// Threshold percentage (omit to read).
        percent: Option<u8>,
        /// Target wireless device ID/slug.
        #[arg(short, long)]
        device: Option<String>,
    },
}

/// Basilisk scroll wheel subcommands.
#[derive(Debug, Subcommand)]
pub enum ScrollCommand {
    /// Set tactile or free-spin wheel mode.
    Mode {
        /// Target mode (`tactile` or `free-spin`).
        mode: String,
        /// Target mouse ID/slug.
        #[arg(short, long)]
        device: Option<String>,
    },
    /// Toggle Smart-Reel automatic free-spin clutch.
    SmartReel {
        /// `on` or `off`.
        state: String,
        /// Target mouse ID/slug.
        #[arg(short, long)]
        device: Option<String>,
    },
    /// Toggle scroll wheel acceleration.
    Accel {
        /// `on` or `off`.
        state: String,
        /// Target mouse ID/slug.
        #[arg(short, long)]
        device: Option<String>,
    },
}

/// Device mode subcommands.
#[derive(Debug, Subcommand)]
pub enum ModeCommand {
    /// Read current operating mode.
    Get {
        /// Target device ID/slug.
        #[arg(short, long)]
        device: Option<String>,
    },
    /// Restore Normal Mode (`0x00`) on one or all peripherals (fixes Fn/media keys stuck after killing Synapse).
    Normal {
        /// Optional target device ID/slug (restores all devices if omitted).
        #[arg(short, long)]
        device: Option<String>,
    },
}

/// Profile subcommands.
#[derive(Debug, Subcommand)]
pub enum ProfileCommand {
    /// List all built-in presets and user TOML profiles.
    List,
    /// Print one profile definition in TOML or JSON.
    Show {
        /// Profile name.
        name: String,
    },
    /// Apply a profile across all connected peripherals.
    Apply {
        /// Profile name (e.g., `esports-8k`, `stealth-dark`, `work-productivity`, `chroma-showcase`).
        name: String,
        /// Preview changes without sending any HID writes.
        #[arg(long)]
        dry_run: bool,
    },
}

/// Arguments for `fang serve`.
#[derive(Debug, Args)]
pub struct ServeArgs {
    /// Bind host address.
    #[arg(long, default_value = "127.0.0.1", env = "FANG_HOST")]
    pub host: String,

    /// Bind TCP port.
    #[arg(long, default_value_t = fang_hub::DEFAULT_PORT, env = "FANG_PORT")]
    pub port: u16,
}
