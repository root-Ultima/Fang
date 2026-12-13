//! Strongly typed domain primitives for the Razer USB HID protocol.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{ProtocolError, Result};

/// Storage target for Razer commands (`NOSTORE` = RAM/session only, `VARSTORE` = onboard flash).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Storage {
    /// `0x00` — Session-only (lost on power cycle; safe default that avoids flash wear).
    #[default]
    NoStore,
    /// `0x01` — Persistent onboard memory (`VARSTORE`).
    VarStore,
}

impl Storage {
    /// Raw wire value (`0x00` or `0x01`).
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::NoStore => 0x00,
            Self::VarStore => 0x01,
        }
    }

    /// Decode a wire byte into [`Storage`].
    pub const fn from_byte(byte: u8) -> Self {
        if byte == 0x00 {
            Self::NoStore
        } else {
            Self::VarStore
        }
    }
}

/// Device operating mode (`0x00` Normal vs `0x03` Driver).
///
/// Factory test mode (`0x02`) is intentionally excluded so host software can never brick
/// keyboard Fn/macro layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceMode {
    /// `0x00` — Firmware handles Fn layer, media keys, command dial, and DPI buttons natively.
    #[default]
    Normal,
    /// `0x03` — Raw driver mode (used by Synapse to hijack special keys).
    Driver,
}

impl DeviceMode {
    /// Encode to wire byte (`0x00` or `0x03`).
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Normal => 0x00,
            Self::Driver => 0x03,
        }
    }

    /// Decode wire byte; any unknown or blocked (`0x02`) value safely maps to [`Self::Normal`].
    pub const fn from_byte(byte: u8) -> Self {
        match byte {
            0x03 => Self::Driver,
            _ => Self::Normal,
        }
    }
}

/// LED / lighting zone identifier used across Classic and Extended Matrix commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LedId {
    /// `0x00` — Whole device / default zone.
    #[default]
    Zero,
    /// `0x01` — Mouse scroll wheel LED.
    ScrollWheel,
    /// `0x03` — Battery indicator LED.
    Battery,
    /// `0x04` — Device logo LED.
    Logo,
    /// `0x05` — Keyboard main backlight matrix.
    Backlight,
    /// `0x07` — Macro indicator LED.
    Macro,
    /// `0x08` — Game Mode indicator LED.
    Game,
    /// `0x0A` — Underglow strip (e.g., Basilisk V3 Pro, BlackWidow V4 Pro).
    Underglow,
    /// `0x10` — Right side strip LED.
    RightSide,
    /// `0x11` — Left side strip LED.
    LeftSide,
    /// `0x1A..=0x1F` — ARGB controller channels 1–6.
    ArgbChannel(u8),
    /// `0x20` — Charging indicator LED.
    Charging,
    /// Arbitrary raw LED ID for device-specific zones.
    Custom(u8),
}

impl LedId {
    /// Encode this LED zone to its Razer wire byte.
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Zero => 0x00,
            Self::ScrollWheel => 0x01,
            Self::Battery => 0x03,
            Self::Logo => 0x04,
            Self::Backlight => 0x05,
            Self::Macro => 0x07,
            Self::Game => 0x08,
            Self::Underglow => 0x0A,
            Self::RightSide => 0x10,
            Self::LeftSide => 0x11,
            Self::ArgbChannel(ch) => {
                if ch >= 1 && ch <= 6 {
                    0x19 + ch
                } else {
                    0x1A
                }
            }
            Self::Charging => 0x20,
            Self::Custom(raw) => raw,
        }
    }

    /// Decode a raw LED zone byte.
    pub const fn from_byte(byte: u8) -> Self {
        match byte {
            0x00 => Self::Zero,
            0x01 => Self::ScrollWheel,
            0x03 => Self::Battery,
            0x04 => Self::Logo,
            0x05 => Self::Backlight,
            0x07 => Self::Macro,
            0x08 => Self::Game,
            0x0A => Self::Underglow,
            0x10 => Self::RightSide,
            0x11 => Self::LeftSide,
            0x1A..=0x1F => Self::ArgbChannel(byte - 0x19),
            0x20 => Self::Charging,
            raw => Self::Custom(raw),
        }
    }
}

/// 24-bit sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Rgb {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
}

impl Rgb {
    /// Iconic Razer emerald green (`#00FF00`).
    pub const RAZER_GREEN: Self = Self::new(0x00, 0xFF, 0x00);
    /// Pure white (`#FFFFFF`).
    pub const WHITE: Self = Self::new(0xFF, 0xFF, 0xFF);
    /// Off / black (`#000000`).
    pub const OFF: Self = Self::new(0x00, 0x00, 0x00);
    /// Cyan accent (`#00E5FF`).
    pub const CYAN: Self = Self::new(0x00, 0xE5, 0xFF);

    /// Construct an [`Rgb`] value.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Format as `#RRGGBB`.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Parse `#RRGGBB` or `RRGGBB` (case-insensitive) as well as common color names.
    pub fn parse(input: &str) -> Result<Self> {
        let trimmed = input.trim();
        match trimmed.to_ascii_lowercase().as_str() {
            "green" | "razer" => return Ok(Self::RAZER_GREEN),
            "red" => return Ok(Self::new(0xFF, 0x00, 0x00)),
            "blue" => return Ok(Self::new(0x00, 0x44, 0xFF)),
            "cyan" => return Ok(Self::CYAN),
            "purple" | "violet" => return Ok(Self::new(0x99, 0x00, 0xFF)),
            "magenta" | "pink" => return Ok(Self::new(0xFF, 0x00, 0xAA)),
            "orange" => return Ok(Self::new(0xFF, 0x66, 0x00)),
            "yellow" => return Ok(Self::new(0xFF, 0xD5, 0x00)),
            "white" => return Ok(Self::WHITE),
            "off" | "black" => return Ok(Self::OFF),
            _ => {}
        }

        let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
        if hex.len() != 6 {
            return Err(ProtocolError::InvalidColor {
                input: input.to_owned(),
            });
        }

        let r = u8::from_str_radix(&hex[0..2], 16).map_err(|_| ProtocolError::InvalidColor {
            input: input.to_owned(),
        })?;
        let g = u8::from_str_radix(&hex[2..4], 16).map_err(|_| ProtocolError::InvalidColor {
            input: input.to_owned(),
        })?;
        let b = u8::from_str_radix(&hex[4..6], 16).map_err(|_| ProtocolError::InvalidColor {
            input: input.to_owned(),
        })?;

        Ok(Self { r, g, b })
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl FromStr for Rgb {
    type Err = ProtocolError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

/// Wave / wheel animation direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaveDirection {
    /// Left-to-right (`0x01` in standard & extended matrix).
    #[default]
    Right,
    /// Right-to-left (`0x02` in standard & extended matrix).
    Left,
}

impl WaveDirection {
    /// Wire direction byte (`1` = right, `2` = left).
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Right => 0x01,
            Self::Left => 0x02,
        }
    }
}

/// Lighting effect specification supported across Razer Chroma firmware.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LightingEffect {
    /// Turn lighting off.
    Off,
    /// Solid single color.
    Static {
        /// Target RGB color.
        color: Rgb,
    },
    /// Smoothly pulse through random colors.
    BreathingRandom,
    /// Smoothly pulse one color.
    BreathingSingle {
        /// Target RGB color.
        color: Rgb,
    },
    /// Smoothly alternate between two colors.
    BreathingDual {
        /// First RGB color.
        primary: Rgb,
        /// Second RGB color.
        secondary: Rgb,
    },
    /// Continuous rainbow spectrum cycle.
    Spectrum,
    /// Travelling rainbow wave.
    Wave {
        /// Travel direction.
        direction: WaveDirection,
        /// Speed byte (lower is faster; firmware default `0x28`).
        #[serde(default = "default_wave_speed")]
        speed: u8,
    },
    /// Lights up on key press / click and fades out.
    Reactive {
        /// Fade duration `1..=4` (1 = fast, 4 = slow).
        speed: u8,
        /// Highlight color.
        color: Rgb,
    },
    /// Twinkling starlight with random colors.
    StarlightRandom {
        /// Speed `1..=3` (1 = fast, 3 = slow).
        speed: u8,
    },
    /// Twinkling starlight with a single color.
    StarlightSingle {
        /// Speed `1..=3`.
        speed: u8,
        /// Star color.
        color: Rgb,
    },
    /// Twinkling starlight alternating two colors.
    StarlightDual {
        /// Speed `1..=3`.
        speed: u8,
        /// Primary star color.
        primary: Rgb,
        /// Secondary star color.
        secondary: Rgb,
    },
    /// Spinning color wheel (BlackWidow V4 Pro and newer).
    Wheel {
        /// Spin direction.
        direction: WaveDirection,
        /// Speed byte (default `0x28`).
        #[serde(default = "default_wave_speed")]
        speed: u8,
    },
    /// Switch matrix into per-LED custom frame mode.
    CustomFrame,
}

const fn default_wave_speed() -> u8 {
    0x28
}

/// USB polling rate supported by Razer mice, dongles, and keyboards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PollingRate {
    /// 125 Hz (8 ms interval).
    Hz125,
    /// 250 Hz (4 ms interval — supported on HyperPolling v2 keyboards/mice).
    Hz250,
    /// 500 Hz (2 ms interval).
    Hz500,
    /// 1000 Hz (1 ms interval).
    Hz1000,
    /// 2000 Hz (0.5 ms interval — HyperPolling).
    Hz2000,
    /// 4000 Hz (0.25 ms interval — HyperPolling).
    Hz4000,
    /// 8000 Hz (0.125 ms interval — HyperPolling 8K).
    Hz8000,
}

impl PollingRate {
    /// Return numeric polling rate in Hertz.
    pub const fn as_hz(self) -> u16 {
        match self {
            Self::Hz125 => 125,
            Self::Hz250 => 250,
            Self::Hz500 => 500,
            Self::Hz1000 => 1000,
            Self::Hz2000 => 2000,
            Self::Hz4000 => 4000,
            Self::Hz8000 => 8000,
        }
    }

    /// Construct from a Hertz integer (`125`, `250`, `500`, `1000`, `2000`, `4000`, `8000`).
    pub fn from_hz(hz: u16) -> Result<Self> {
        match hz {
            125 => Ok(Self::Hz125),
            250 => Ok(Self::Hz250),
            500 => Ok(Self::Hz500),
            1000 => Ok(Self::Hz1000),
            2000 => Ok(Self::Hz2000),
            4000 => Ok(Self::Hz4000),
            8000 => Ok(Self::Hz8000),
            _ => Err(ProtocolError::InvalidParameter {
                field: "polling_rate",
                reason: format!(
                    "unsupported rate {hz} Hz (expected 125, 250, 500, 1000, 2000, 4000, or 8000)"
                ),
            }),
        }
    }

    /// Wire byte for classic `00/05` / `00/85` polling rate commands.
    pub fn to_classic_byte(self) -> Result<u8> {
        match self {
            Self::Hz1000 => Ok(0x01),
            Self::Hz500 => Ok(0x02),
            Self::Hz125 => Ok(0x08),
            other => Err(ProtocolError::InvalidParameter {
                field: "polling_rate",
                reason: format!(
                    "{} Hz requires HyperPolling v2 protocol (classic supports 125/500/1000 Hz)",
                    other.as_hz()
                ),
            }),
        }
    }

    /// Decode a wire byte from classic `00/85`.
    pub fn from_classic_byte(byte: u8) -> Result<Self> {
        match byte {
            0x01 => Ok(Self::Hz1000),
            0x02 => Ok(Self::Hz500),
            0x08 => Ok(Self::Hz125),
            other => Err(ProtocolError::InvalidParameter {
                field: "polling_rate",
                reason: format!("unrecognized classic polling byte 0x{other:02X}"),
            }),
        }
    }

    /// Wire byte for HyperPolling v2 `00/40` / `00/C0` commands.
    pub const fn to_hyperpolling_byte(self) -> u8 {
        match self {
            Self::Hz8000 => 0x01,
            Self::Hz4000 => 0x02,
            Self::Hz2000 => 0x04,
            Self::Hz1000 => 0x08,
            Self::Hz500 => 0x10,
            Self::Hz250 => 0x20,
            Self::Hz125 => 0x40,
        }
    }

    /// Decode a wire byte from HyperPolling v2 `00/C0`.
    pub fn from_hyperpolling_byte(byte: u8) -> Result<Self> {
        match byte {
            0x01 => Ok(Self::Hz8000),
            0x02 => Ok(Self::Hz4000),
            0x04 => Ok(Self::Hz2000),
            0x08 => Ok(Self::Hz1000),
            0x10 => Ok(Self::Hz500),
            0x20 => Ok(Self::Hz250),
            0x40 => Ok(Self::Hz125),
            other => Err(ProtocolError::InvalidParameter {
                field: "polling_rate",
                reason: format!("unrecognized HyperPolling byte 0x{other:02X}"),
            }),
        }
    }
}

impl fmt::Display for PollingRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} Hz", self.as_hz())
    }
}

/// Which polling-rate command variant a peripheral implements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PollingProtocol {
    /// Device does not expose polling rate controls.
    None,
    /// Classic `00/05` & `00/85` (125 / 500 / 1000 Hz).
    #[default]
    Classic,
    /// HyperPolling v2 `00/40` & `00/C0` (up to 8000 Hz), single write (`arg0 = 0x00`).
    HyperPolling,
    /// HyperPolling v2 requiring dual write (`arg0 = 0x00`, then `arg0 = 0x01` on `tx_id = 0xFF` or `0x1F`).
    HyperPollingDualWrite,
}

/// Mouse DPI setting with independent X and Y axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DpiValue {
    /// Horizontal DPI.
    pub x: u16,
    /// Vertical DPI.
    pub y: u16,
}

impl DpiValue {
    /// Create a symmetric X/Y DPI value.
    pub const fn symmetric(dpi: u16) -> Self {
        Self { x: dpi, y: dpi }
    }

    /// Create an independent X/Y DPI value.
    pub const fn xy(x: u16, y: u16) -> Self {
        Self { x, y }
    }

    /// Clamp both axes to `[min, max]`.
    #[must_use]
    pub fn clamp(self, min: u16, max: u16) -> Self {
        Self {
            x: self.x.clamp(min, max),
            y: self.y.clamp(min, max),
        }
    }
}

impl fmt::Display for DpiValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.x == self.y {
            write!(f, "{} DPI", self.x)
        } else {
            write!(f, "{}×{} DPI", self.x, self.y)
        }
    }
}

/// Multi-stage DPI configuration stored in mouse onboard memory (up to 5 stages).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpiStages {
    /// 1-based active stage index (`1..=stages.len()`).
    pub active_stage: u8,
    /// Ordered list of 1 to 5 DPI stages.
    pub stages: Vec<DpiValue>,
}

/// Firmware version reported by `00/81`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FirmwareVersion {
    /// Major firmware version.
    pub major: u8,
    /// Minor firmware version.
    pub minor: u8,
}

impl fmt::Display for FirmwareVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "v{}.{:02}", self.major, self.minor)
    }
}

/// Battery telemetry reported by `07/80` and `07/84`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BatteryStatus {
    /// Raw battery byte (`0..=255`).
    pub raw: u8,
    /// Normalized percentage (`0..=100`).
    pub percent: u8,
    /// Whether the peripheral is actively charging.
    pub charging: bool,
}

impl BatteryStatus {
    /// Construct from raw wire values (`raw` in `0..=255`, `charging` bool).
    pub fn from_raw(raw: u8, charging: bool) -> Self {
        let percent = ((u16::from(raw) * 100 + 127) / 255).min(100) as u8;
        Self {
            raw,
            percent,
            charging,
        }
    }
}

/// Basilisk V3 scroll wheel actuation mode (`02/14` / `02/94`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollMode {
    /// `0x00` — Tactile notched scrolling.
    #[default]
    Tactile,
    /// `0x01` — Free-spin smooth inertia scrolling.
    FreeSpin,
}

impl ScrollMode {
    /// Encode to wire byte.
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Tactile => 0x00,
            Self::FreeSpin => 0x01,
        }
    }

    /// Decode from wire byte.
    pub const fn from_byte(byte: u8) -> Self {
        if byte == 0x01 {
            Self::FreeSpin
        } else {
            Self::Tactile
        }
    }
}

/// HyperPolling Wireless Dongle status LED mode (`07/10` / `07/90`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DongleLedMode {
    /// `0x01` — Indicates connection status.
    #[default]
    ConnectionStatus,
    /// `0x02` — Indicates battery percentage color.
    BatteryStatus,
    /// `0x03` — Blinks only on low battery warning.
    BatteryWarningOnly,
}

impl DongleLedMode {
    /// Encode to wire byte (`1..=3`).
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::ConnectionStatus => 0x01,
            Self::BatteryStatus => 0x02,
            Self::BatteryWarningOnly => 0x03,
        }
    }

    /// Decode from wire byte.
    pub const fn from_byte(byte: u8) -> Self {
        match byte {
            0x02 => Self::BatteryStatus,
            0x03 => Self::BatteryWarningOnly,
            _ => Self::ConnectionStatus,
        }
    }
}

/// Keyboard keyswitch debounce optimization mode (`02/02`, `02/15`, `02/82`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyswitchMode {
    /// `0x00` — Typing optimization (higher debounce filter).
    Typing,
    /// `0x01` — Gaming optimization (minimum latency).
    #[default]
    Gaming,
}

/// Onboard key/button mapping layer (`0` = Normal, `1` = Hypershift / Fn).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyLayer {
    /// `0x00` — Normal layer.
    #[default]
    Normal,
    /// `0x01` — Hypershift / Fn layer.
    Hypershift,
}

impl KeyLayer {
    /// Encode to wire byte.
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Normal => 0x00,
            Self::Hypershift => 0x01,
        }
    }

    /// Decode from wire byte.
    pub const fn from_byte(byte: u8) -> Self {
        if byte == 0x01 {
            Self::Hypershift
        } else {
            Self::Normal
        }
    }
}

/// Onboard key/button action function (`fn` byte in `02/0D` & `02/0C`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum KeyFunction {
    /// `fn = 0` — Disabled.
    Off,
    /// `fn = 1` — Standard mouse button code (1=left, 2=right, 3=middle, 4=back, 5=forward, 9/10=wheel, 104/105=tilt).
    MouseButton {
        /// Razer mouse button code.
        button: u8,
    },
    /// `fn = 2` — HID keyboard keycode with modifier bitmask (LCtrl=1, LShift=2, LAlt=4, LWin=8, RCtrl=16, RShift=32, RAlt=64, RWin=128).
    KeyCode {
        /// Modifier bitmask.
        modifiers: u8,
        /// USB HID Keyboard/Keypad Usage ID (`0x04` = A, `0x46` = PrintScreen, etc.).
        hid_usage: u8,
    },
    /// `fn = 6, [6]` — Cycle DPI stage up.
    DpiCycleUp,
    /// `fn = 6, [5, x_hi, x_lo, y_hi, y_lo]` — Temporary DPI clutch while held.
    DpiClutch {
        /// Clutch X DPI.
        x: u16,
        /// Clutch Y DPI.
        y: u16,
    },
    /// `fn = 7, [4]` — Cycle onboard profile up.
    ProfileCycleUp,
    /// `fn = 11, [1]` — Double-click left mouse button.
    DoubleClick,
    /// `fn = 12, [1]` — Hold for Hypershift layer.
    HypershiftToggle,
    /// `fn = 17, [code]` — Vendor RazerKey event emitted on vendor HID input report 4.
    RazerKey {
        /// RazerKey event code.
        code: u8,
    },
    /// `fn = 18, [1]` — Toggle Basilisk scroll wheel tactile / free-spin mode.
    ScrollModeToggle,
    /// Raw pass-through function for device-specific or unmapped bindings.
    Raw {
        /// Function ID byte.
        fn_id: u8,
        /// Raw function payload bytes (up to 5 bytes).
        data: Vec<u8>,
    },
}

impl KeyFunction {
    /// Encode into `(fn_id, data_bytes)`.
    pub fn to_wire(&self) -> (u8, Vec<u8>) {
        match self {
            Self::Off => (0, Vec::new()),
            Self::MouseButton { button } => (1, vec![*button]),
            Self::KeyCode {
                modifiers,
                hid_usage,
            } => (2, vec![*modifiers, *hid_usage]),
            Self::DpiCycleUp => (6, vec![6]),
            Self::DpiClutch { x, y } => {
                let xb = x.to_be_bytes();
                let yb = y.to_be_bytes();
                (6, vec![5, xb[0], xb[1], yb[0], yb[1]])
            }
            Self::ProfileCycleUp => (7, vec![4]),
            Self::DoubleClick => (11, vec![1]),
            Self::HypershiftToggle => (12, vec![1]),
            Self::RazerKey { code } => (17, vec![*code]),
            Self::ScrollModeToggle => (18, vec![1]),
            Self::Raw { fn_id, data } => (*fn_id, data.clone()),
        }
    }

    /// Decode `(fn_id, data_slice)` returned by `02/8D` or `02/8C`.
    pub fn from_wire(fn_id: u8, data: &[u8]) -> Self {
        match (fn_id, data) {
            (0, _) => Self::Off,
            (1, [button, ..]) => Self::MouseButton { button: *button },
            (2, [modifiers, hid_usage, ..]) => Self::KeyCode {
                modifiers: *modifiers,
                hid_usage: *hid_usage,
            },
            (6, [6, ..]) => Self::DpiCycleUp,
            (6, [5, xh, xl, yh, yl, ..]) => Self::DpiClutch {
                x: u16::from_be_bytes([*xh, *xl]),
                y: u16::from_be_bytes([*yh, *yl]),
            },
            (7, [4, ..]) => Self::ProfileCycleUp,
            (11, [1, ..]) => Self::DoubleClick,
            (12, [1, ..]) => Self::HypershiftToggle,
            (17, [code, ..]) => Self::RazerKey { code: *code },
            (18, [1, ..]) => Self::ScrollModeToggle,
            _ => Self::Raw {
                fn_id,
                data: data.to_vec(),
            },
        }
    }
}

/// Complete onboard key or mouse button binding record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyMapping {
    /// Onboard profile ID (usually `1`).
    pub profile: u8,
    /// AT-101 key position ID (keyboards) or button ID (mice).
    pub key_id: u8,
    /// Target layer (`Normal` or `Hypershift`).
    pub layer: KeyLayer,
    /// Bound action.
    pub function: KeyFunction,
}

/// Physical keyboard layout reported by `00/86`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardLayout {
    /// US ANSI (`0x01`).
    UsAnsi,
    /// UK ISO (`0x06`).
    UkIso,
    /// German ISO (`0x03`).
    GermanIso,
    /// French ISO (`0x04`).
    FrenchIso,
    /// Nordic ISO (`0x07`).
    NordicIso,
    /// Japanese JIS (`0x0C`).
    JapaneseJis,
    /// US Mac ANSI (`0x81`).
    UsMacAnsi,
    /// Other raw layout code.
    Other(u8),
}

impl KeyboardLayout {
    /// Decode wire layout byte from `00/86`.
    pub const fn from_byte(byte: u8) -> Self {
        match byte {
            0x01 => Self::UsAnsi,
            0x03 => Self::GermanIso,
            0x04 => Self::FrenchIso,
            0x06 => Self::UkIso,
            0x07 => Self::NordicIso,
            0x0C => Self::JapaneseJis,
            0x81 => Self::UsMacAnsi,
            other => Self::Other(other),
        }
    }
}

/// Hardware edition colorway reported in byte 1 of `00/86`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditionColor {
    /// Standard matte black (`0x00`).
    Black,
    /// Quartz Pink (`0x80`).
    Quartz,
    /// Mercury White (`0x82`).
    Mercury,
    /// Other raw edition byte.
    Other(u8),
}

impl EditionColor {
    /// Decode wire colorway byte from `00/86`.
    pub const fn from_byte(byte: u8) -> Self {
        match byte {
            0x00 => Self::Black,
            0x80 => Self::Quartz,
            0x82 => Self::Mercury,
            other => Self::Other(other),
        }
    }
}

/// Lighting region geometry returned by `0F/80`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LightingRegion {
    /// LED zone identifier.
    pub led_id: LedId,
    /// Matrix row count.
    pub rows: u8,
    /// Matrix column count.
    pub cols: u8,
}
