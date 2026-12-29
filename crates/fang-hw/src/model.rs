//! Device metadata, capability flags, and protocol quirk descriptors.

use std::fmt;

use fang_wire::{DEFAULT_REPORT_ID, LedId, PollingProtocol, Storage};
use serde::{Deserialize, Serialize};

/// High-level peripheral family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceCategory {
    /// Wired or wireless gaming mouse.
    Mouse,
    /// Wired or wireless keyboard.
    Keyboard,
    /// Illuminated mousemat / deskmat.
    Mousemat,
    /// Wireless charging dock or HyperPolling receiver dongle.
    Dock,
    /// Speakers, soundbars, or desktop audio interfaces.
    Audio,
    /// USB/wireless gaming headsets.
    Headset,
    /// USB microphones and broadcast audio interfaces.
    Microphone,
    /// Webcams, PTZ cameras, and video capture devices.
    Camera,
    /// Macro decks, Stream Decks, and broadcast control surfaces.
    StreamController,
    /// One-handed gaming keypad (Tartarus / Orbweaver).
    Keypad,
    /// Gamepad or flight/racing controller.
    Gamepad,
    /// Motherboard onboard RGB / ARGB USB HID controller (ASUS Aura, Gigabyte RGB Fusion).
    Motherboard,
    /// ARGB controller, laptop stand, mouse bungee, or eGPU enclosure.
    Accessory,
    /// Unlisted USB HID peripheral discovered via generic fallback.
    Unknown,
}

impl fmt::Display for DeviceCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Mouse => "Mouse",
            Self::Keyboard => "Keyboard",
            Self::Mousemat => "Mousemat",
            Self::Dock => "Dock / Dongle",
            Self::Audio => "Audio",
            Self::Headset => "Headset",
            Self::Microphone => "Microphone",
            Self::Camera => "Camera",
            Self::StreamController => "Stream Deck",
            Self::Keypad => "Keypad",
            Self::Gamepad => "Gamepad",
            Self::Motherboard => "Motherboard",
            Self::Accessory => "Accessory",
            Self::Unknown => "Unknown",
        };
        f.write_str(label)
    }
}

/// Wire protocol family spoken by a USB HID peripheral.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VendorProtocol {
    /// Verified 90-byte Razer USB HID Feature Report protocol (`0x1532`).
    #[default]
    Razer90Byte,
    /// Logitech HID++ 2.0 / UVC protocol (`0x046D`).
    HidPlusPlus,
    /// Corsair iCUE / Bragi HID protocol (`0x1B1C`).
    CorsairCue,
    /// `SteelSeries` HID control protocol (`0x1038`).
    SteelSeries,
    /// Wooting analog keyboard HID protocol (`0x31E3` / `0x03EB`).
    Wooting,
    /// QMK / VIA / Keychron raw HID protocol (`0x3434` and community boards).
    QmkVia,
    /// Glorious HID protocol (`0x258A` / `0x320F`).
    Glorious,
    /// `HyperX` HID protocol (`0x0951` / `0x03F0`).
    HyperX,
    /// ASUS ROG Aura/Armoury HID protocol (`0x0B05`).
    AsusRog,
    /// Gigabyte RGB Fusion 2.0 USB HID protocol (`0x048D` ITE IT8297/IT5702 / `0x1458`).
    GigabyteRgbFusion,
    /// Elgato Stream Deck / Wave / Facecam HID protocol (`0x0FD9`).
    Elgato,
    /// Broadcast USB audio / microphone HID control (Shure, Rode, Blue, Audio-Technica, Focusrite, Fifine).
    UsbAudioHid,
    /// USB Video Class / camera HID control (Logitech Brio, Insta360, OBSBOT, `AverMedia`).
    UsbCameraHid,
    /// Console / PC Gamepad HID protocol (Sony `DualSense`, Xbox, Nintendo, Valve, 8BitDo).
    GamepadHid,
    /// Standard OS USB HID peripheral (universal descriptor & telemetry inspection).
    GenericHid,
}

impl VendorProtocol {
    /// Human-readable label for UI badges and CLI output.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Razer90Byte => "Razer 90-Byte HID",
            Self::HidPlusPlus => "Logitech HID++",
            Self::CorsairCue => "Corsair HID",
            Self::SteelSeries => "SteelSeries HID",
            Self::Wooting => "Wooting Analog HID",
            Self::QmkVia => "QMK / VIA Raw HID",
            Self::Glorious => "Glorious HID",
            Self::HyperX => "HyperX HID",
            Self::AsusRog => "ASUS Aura / ROG HID",
            Self::GigabyteRgbFusion => "Gigabyte RGB Fusion 2.0 HID",
            Self::Elgato => "Elgato HID",
            Self::UsbAudioHid => "USB Audio / Mic HID",
            Self::UsbCameraHid => "USB Camera / UVC",
            Self::GamepadHid => "Gamepad HID",
            Self::GenericHid => "Universal USB HID",
        }
    }
}

/// Resolve a friendly brand name from a USB Vendor ID.
pub const fn vendor_name_for_vid(vid: u16) -> &'static str {
    match vid {
        0x1532 => "Razer",
        0x046D => "Logitech",
        0x1B1C => "Corsair",
        0x1038 => "SteelSeries",
        0x31E3 | 0x03EB => "Wooting",
        0x3434 => "Keychron",
        0x258A | 0x320F => "Glorious",
        0x0951 | 0x03F0 => "HyperX",
        0x0B05 => "ASUS ROG",
        0x048D | 0x1458 => "Gigabyte",
        0x0FD9 => "Elgato",
        0x14ED => "Shure",
        0x19F7 => "Rode",
        0xB58E => "Blue Microphones",
        0x0909 => "Audio-Technica",
        0x1235 => "Focusrite",
        0x3142 => "Fifine",
        0x1220 => "TC-Helicon / GoXLR",
        0x2E1A => "Insta360",
        0x3564 => "OBSBOT",
        0x07CA => "AVerMedia",
        0x1395 => "Sennheiser / EPOS",
        0x05A7 => "Bose",
        0x041E => "Creative",
        0x1E7D | 0x10F5 => "Turtle Beach / Roccat",
        0x3554 => "Pulsar / Lamzu",
        0x25A7 | 0x3367 => "Endgame Gear",
        0x361D => "Finalmouse",
        0x04D9 => "Ducky",
        0x359B => "NuPhy",
        0x3151 => "Akko / MonsGeek",
        0x362D => "Lemokey",
        0x3710 => "Ninjutso",
        0x054C => "Sony",
        0x045E => "Microsoft",
        0x057E => "Nintendo",
        0x28DE => "Valve",
        0x2DC8 => "8BitDo",
        0x05AC => "Apple",
        _ => "USB HID",
    }
}

/// Resolve the default wire protocol family for a USB Vendor ID.
pub const fn vendor_protocol_for_vid(vid: u16) -> VendorProtocol {
    match vid {
        0x1532 => VendorProtocol::Razer90Byte,
        0x046D => VendorProtocol::HidPlusPlus,
        0x1B1C => VendorProtocol::CorsairCue,
        0x1038 => VendorProtocol::SteelSeries,
        0x31E3 | 0x03EB => VendorProtocol::Wooting,
        0x3434 | 0x04D9 | 0x359B | 0x3151 | 0x362D => VendorProtocol::QmkVia,
        0x258A | 0x320F => VendorProtocol::Glorious,
        0x0951 | 0x03F0 => VendorProtocol::HyperX,
        0x0B05 => VendorProtocol::AsusRog,
        0x048D | 0x1458 => VendorProtocol::GigabyteRgbFusion,
        0x0FD9 => VendorProtocol::Elgato,
        0x14ED | 0x19F7 | 0xB58E | 0x0909 | 0x1235 | 0x3142 | 0x1220 | 0x1395 | 0x05A7 | 0x041E => {
            VendorProtocol::UsbAudioHid
        }
        0x2E1A | 0x3564 | 0x07CA => VendorProtocol::UsbCameraHid,
        0x054C | 0x045E | 0x057E | 0x28DE | 0x2DC8 => VendorProtocol::GamepadHid,
        _ => VendorProtocol::GenericHid,
    }
}

/// Which Razer Chroma lighting command set a peripheral implements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightingProtocol {
    /// Peripheral has no controllable RGB lighting (e.g., esports ultralight wireless mice).
    None,
    /// Modern `0F/02`, `0F/03`, `0F/04` Extended Matrix protocol.
    #[default]
    ExtendedMatrix,
    /// Classic `03/0A`, `03/0B` Standard Matrix protocol.
    StandardMatrix,
    /// Older `03/0D` Mouse Extended Matrix protocol.
    MouseExtendedMatrix,
    /// Simple `03/00..03/03` single-LED controls.
    ClassicLed,
}

/// Command groups that may require distinct transaction IDs on specific Razer firmwares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandGroup {
    /// Default device info / mode commands.
    Default,
    /// Mouse DPI & DPI stage commands (`04/05`, `04/06`).
    Dpi,
    /// USB polling rate commands (`00/05`, `00/40`).
    Polling,
    /// Lighting & brightness commands (`0F/*`, `03/*`).
    Lighting,
    /// Battery, sleep timer, and low-battery threshold commands (`07/*`).
    Power,
    /// Basilisk scroll wheel commands (`02/14`, `02/16`, `02/17`).
    Scroll,
    /// Onboard key/button mapping commands (`02/0C`, `02/0D`).
    Keymap,
}

/// Per-command-group transaction IDs (e.g., Basilisk V3 Pro uses `0x1F` default, `0xFF` for low-battery threshold).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionIds {
    /// Primary transaction ID (`0x1F`, `0x3F`, `0x9F`, or `0xFF`).
    pub default: u8,
    /// Optional override for DPI commands.
    #[serde(default)]
    pub dpi: Option<u8>,
    /// Optional override for polling rate commands.
    #[serde(default)]
    pub polling: Option<u8>,
    /// Optional override for Chroma lighting commands.
    #[serde(default)]
    pub lighting: Option<u8>,
    /// Optional override for battery & power management commands.
    #[serde(default)]
    pub power: Option<u8>,
    /// Optional override for scroll wheel commands.
    #[serde(default)]
    pub scroll: Option<u8>,
    /// Optional override for onboard key/button mapping commands.
    #[serde(default)]
    pub keymap: Option<u8>,
}

impl TransactionIds {
    /// Uniform transaction ID across all command groups.
    pub const fn uniform(tx: u8) -> Self {
        Self {
            default: tx,
            dpi: None,
            polling: None,
            lighting: None,
            power: None,
            scroll: None,
            keymap: None,
        }
    }

    /// Resolve the transaction ID for a given [`CommandGroup`].
    pub const fn for_group(&self, group: CommandGroup) -> u8 {
        let candidate = match group {
            CommandGroup::Default => Some(self.default),
            CommandGroup::Dpi => self.dpi,
            CommandGroup::Polling => self.polling,
            CommandGroup::Lighting => self.lighting,
            CommandGroup::Power => self.power,
            CommandGroup::Scroll => self.scroll,
            CommandGroup::Keymap => self.keymap,
        };
        match candidate {
            Some(tx) if tx != 0x00 => tx,
            _ => self.default,
        }
    }
}

impl Default for TransactionIds {
    fn default() -> Self {
        Self::uniform(0x1F)
    }
}

/// Optional HID interface / usage page hint used to pick the right control collection on Windows, Linux, and macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidEndpointHint {
    /// USB interface number (`-1` / `None` means wildcard).
    #[serde(default)]
    pub interface: Option<i32>,
    /// HID Usage Page (e.g. `0x0001` Generic Desktop, `0x000C` Consumer, `0xFF00` Vendor).
    #[serde(default)]
    pub usage_page: Option<u16>,
    /// HID Usage ID within `usage_page`.
    #[serde(default)]
    pub usage: Option<u16>,
}

/// Feature capabilities exposed by a specific Razer peripheral.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct DeviceCapabilities {
    /// Supports reading/writing sensor DPI X/Y (`04/05`, `04/85`).
    #[serde(default)]
    pub dpi: bool,
    /// Supports 1–5 onboard DPI stages (`04/06`, `04/86`).
    #[serde(default)]
    pub dpi_stages: bool,
    /// Maximum sensor DPI supported by hardware.
    #[serde(default)]
    pub max_dpi: u16,
    /// USB polling rate protocol variant.
    #[serde(default)]
    pub polling: PollingProtocol,
    /// Supports battery level & charging queries (`07/80`, `07/84`).
    #[serde(default)]
    pub battery: bool,
    /// Supports wireless idle sleep timer (`07/03`, `07/83`).
    #[serde(default)]
    pub idle_timer: bool,
    /// Supports low-battery warning threshold (`07/01`, `07/81`).
    #[serde(default)]
    pub low_battery_threshold: bool,
    /// Supports Basilisk V3 tactile/free-spin/Smart-Reel scroll wheel (`02/14`, `02/16`, `02/17`).
    #[serde(default)]
    pub scroll_wheel: bool,
    /// Chroma lighting command set.
    #[serde(default)]
    pub lighting: LightingProtocol,
    /// Primary LED zone targeted by lighting & brightness commands.
    #[serde(default)]
    pub default_led: LedId,
    /// LED matrix row count (`0` if non-matrix).
    #[serde(default)]
    pub matrix_rows: u8,
    /// LED matrix column count (`0` if non-matrix).
    #[serde(default)]
    pub matrix_cols: u8,
    /// Supports onboard key/button remapping (`02/0C` / `02/0D`).
    #[serde(default)]
    pub onboard_keymap: bool,
    /// Supports keyboard keyswitch debounce optimization (`02/02`, `02/15`).
    #[serde(default)]
    pub keyswitch_optimization: bool,
    /// Supports HyperPolling Wireless Dongle LED indicator mode (`07/10`, `07/90`).
    #[serde(default)]
    pub dongle_led: bool,
}

impl Default for DeviceCapabilities {
    fn default() -> Self {
        Self {
            dpi: false,
            dpi_stages: false,
            max_dpi: 0,
            polling: PollingProtocol::None,
            battery: false,
            idle_timer: false,
            low_battery_threshold: false,
            scroll_wheel: false,
            lighting: LightingProtocol::None,
            default_led: LedId::Zero,
            matrix_rows: 0,
            matrix_cols: 0,
            onboard_keymap: false,
            keyswitch_optimization: false,
            dongle_led: false,
        }
    }
}

/// Complete specification of a USB HID peripheral.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSpec {
    /// USB Vendor ID (defaults to `0x1532` for Razer catalog entries).
    #[serde(default = "default_vid")]
    pub vid: u16,
    /// Human-readable brand / vendor name (e.g., `Razer`, `Logitech`, `Corsair`, `Wooting`).
    #[serde(default = "default_vendor")]
    pub vendor: String,
    /// Wire protocol family spoken by this peripheral.
    #[serde(default)]
    pub protocol: VendorProtocol,
    /// USB Product ID.
    pub pid: u16,
    /// Stable kebab-case identifier (e.g., `viper-v3-pro-wireless`).
    pub slug: String,
    /// Human-readable marketing name (e.g., `Razer Viper V3 Pro (Wireless)`).
    pub name: String,
    /// Peripheral family.
    pub category: DeviceCategory,
    /// Whether this PID represents a wireless receiver / dongle connection.
    #[serde(default)]
    pub wireless: bool,
    /// Feature report ID byte (`0x00` for almost all devices; `0x07` for Leviathan V2 / Nommo V2 X).
    #[serde(default = "default_report_id")]
    pub report_id: u8,
    /// Microseconds to wait between `SET_REPORT` and `GET_REPORT`.
    #[serde(default = "default_wait_us")]
    pub reply_wait_us: u64,
    /// Transaction IDs by command group.
    #[serde(default)]
    pub tx_ids: TransactionIds,
    /// Default storage flag for DPI writes (`NoStore` on modern mice, `VarStore` on legacy/Naga).
    #[serde(default)]
    pub dpi_storage: Storage,
    /// Preferred HID interface/usage hints (checked in order; empty accepts standard control interface).
    #[serde(default)]
    pub endpoints: Vec<HidEndpointHint>,
    /// Supported hardware features.
    #[serde(default)]
    pub capabilities: DeviceCapabilities,
    /// Optional human-readable notes or hardware quirks.
    #[serde(default)]
    pub notes: Option<String>,
}

const fn default_vid() -> u16 {
    fang_wire::RAZER_VID
}

fn default_vendor() -> String {
    "Razer".to_owned()
}

const fn default_report_id() -> u8 {
    DEFAULT_REPORT_ID
}

const fn default_wait_us() -> u64 {
    600
}
