//! Built-in catalog of 100+ Razer USB peripherals and user TOML overlay registry.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use fang_wire::{DEFAULT_REPORT_ID, LedId, PollingProtocol, RAZER_VID, Storage};
use thiserror::Error;

use crate::model::{
    DeviceCapabilities, DeviceCategory, DeviceSpec, HidEndpointHint, LightingProtocol,
    TransactionIds, VendorProtocol, vendor_name_for_vid, vendor_protocol_for_vid,
};

/// Errors encountered while loading custom device TOML overlays.
#[derive(Debug, Error)]
pub enum CatalogError {
    /// Failed to read directory or file from disk.
    #[error("failed to read device catalog path `{path}`: {source}")]
    Io {
        /// File or directory path.
        path: String,
        /// Underlying OS I/O error.
        #[source]
        source: std::io::Error,
    },

    /// Failed to parse a custom device TOML file.
    #[error("failed to parse device definition `{path}`: {source}")]
    Parse {
        /// File path.
        path: String,
        /// TOML parse error.
        #[source]
        source: toml::de::Error,
    },
}

/// Registry combining Fang's built-in multi-vendor hardware database with optional user TOML overrides.
#[derive(Debug, Clone)]
pub struct DeviceRegistry {
    by_vid_pid: BTreeMap<(u16, u16), DeviceSpec>,
}

impl Default for DeviceRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl DeviceRegistry {
    /// Construct a registry populated with all built-in peripheral specifications.
    pub fn builtin() -> Self {
        let mut by_vid_pid = BTreeMap::new();
        for spec in builtin_specs() {
            by_vid_pid.insert((spec.vid, spec.pid), spec);
        }
        Self { by_vid_pid }
    }

    /// Overlay custom `*.toml` device definitions from a user directory (e.g., `~/.config/fang/devices`).
    pub fn load_overlay_dir(&mut self, dir: &Path) -> Result<usize, CatalogError> {
        if !dir.exists() {
            return Ok(0);
        }

        let entries = fs::read_dir(dir).map_err(|source| CatalogError::Io {
            path: dir.display().to_string(),
            source,
        })?;

        let mut loaded = 0usize;
        for entry in entries {
            let entry = entry.map_err(|source| CatalogError::Io {
                path: dir.display().to_string(),
                source,
            })?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let content = fs::read_to_string(&path).map_err(|source| CatalogError::Io {
                path: path.display().to_string(),
                source,
            })?;
            let spec: DeviceSpec =
                toml::from_str(&content).map_err(|source| CatalogError::Parse {
                    path: path.display().to_string(),
                    source,
                })?;
            self.by_vid_pid.insert((spec.vid, spec.pid), spec);
            loaded += 1;
        }
        Ok(loaded)
    }

    /// Look up a Razer peripheral by USB Product ID.
    pub fn get_by_pid(&self, pid: u16) -> Option<&DeviceSpec> {
        self.by_vid_pid.get(&(RAZER_VID, pid))
    }

    /// Look up any peripheral by `(vid, pid)`.
    pub fn get_by_vid_pid(&self, vid: u16, pid: u16) -> Option<&DeviceSpec> {
        self.by_vid_pid.get(&(vid, pid))
    }

    /// Look up a peripheral by slug (case-insensitive).
    pub fn get_by_slug(&self, slug: &str) -> Option<&DeviceSpec> {
        let needle = slug.to_ascii_lowercase();
        self.by_vid_pid
            .values()
            .find(|spec| spec.slug.eq_ignore_ascii_case(&needle))
    }

    /// Return all registered device specifications sorted by `(vid, pid)`.
    pub fn all(&self) -> Vec<&DeviceSpec> {
        self.by_vid_pid.values().collect()
    }

    /// Search registered devices by substring match on vendor, name, slug, category, or hex VID/PID.
    pub fn search(&self, query: &str) -> Vec<&DeviceSpec> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.all();
        }
        self.by_vid_pid
            .values()
            .filter(|spec| {
                spec.vendor.to_ascii_lowercase().contains(&q)
                    || spec.name.to_ascii_lowercase().contains(&q)
                    || spec.slug.to_ascii_lowercase().contains(&q)
                    || spec.category.to_string().to_ascii_lowercase().contains(&q)
                    || format!("{:04x}:{:04x}", spec.vid, spec.pid).contains(&q)
                    || format!("{:04x}", spec.pid).contains(&q)
            })
            .collect()
    }

    /// Total number of registered device specifications.
    pub fn len(&self) -> usize {
        self.by_vid_pid.len()
    }

    /// Returns `true` if the registry contains no devices.
    pub fn is_empty(&self) -> bool {
        self.by_vid_pid.is_empty()
    }

    /// Synthesize a specification for any connected USB HID peripheral from any vendor.
    #[allow(clippy::too_many_lines)]
    pub fn generic_hid_device(
        vid: u16,
        pid: u16,
        product_name: Option<&str>,
        usage_page: u16,
        usage: u16,
    ) -> DeviceSpec {
        if vid == RAZER_VID {
            return Self::generic_fallback(pid, product_name);
        }

        let vendor = vendor_name_for_vid(vid);
        // Any USB HID keyboard exposing QMK/VIA's Raw HID collection (0xFF60:0x0061)
        // supports live VIA V3 lighting & brightness control regardless of vendor ID.
        let is_qmk_via_raw_hid = usage_page == 0xFF60 && usage == 0x0061;
        let protocol = if is_qmk_via_raw_hid {
            VendorProtocol::QmkVia
        } else {
            vendor_protocol_for_vid(vid)
        };
        let name = product_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || format!("{vendor} Peripheral ({vid:04X}:{pid:04X})"),
                ToOwned::to_owned,
            );
        let lower = name.to_ascii_lowercase();
        let category = if is_qmk_via_raw_hid {
            DeviceCategory::Keyboard
        } else if lower.contains("mic")
            || lower.contains("yeti")
            || lower.contains("quadcast")
            || lower.contains("solocast")
            || lower.contains("mv7")
            || lower.contains("wave:")
            || lower.contains("wave xlr")
            || lower.contains("podmic")
            || lower.contains("seiren")
            || lower.contains("goxlr")
            || lower.contains("scarlett")
        {
            DeviceCategory::Microphone
        } else if lower.contains("cam")
            || lower.contains("brio")
            || lower.contains("c920")
            || lower.contains("c922")
            || lower.contains("kiyo")
            || lower.contains("tiny 2")
            || lower.contains("insta360")
        {
            DeviceCategory::Camera
        } else if lower.contains("stream deck") || lower.contains("loupedeck") {
            DeviceCategory::StreamController
        } else if lower.contains("headset")
            || lower.contains("arctis")
            || lower.contains("cloud ")
            || lower.contains("virtuoso")
            || lower.contains("hs80")
            || lower.contains("blackshark")
            || lower.contains("kraken")
            || lower.contains("barracuda")
            || lower.contains("astro")
            || lower.contains("inzone")
            || lower.contains("g733")
        {
            DeviceCategory::Headset
        } else if lower.contains("mouse")
            || lower.contains("superlight")
            || lower.contains("g502")
            || lower.contains("model o")
            || lower.contains("aerox")
            || lower.contains("pulsefire")
            || lower.contains("harpe")
            || (usage_page == 0x0001 && usage == 0x0002)
        {
            DeviceCategory::Mouse
        } else if lower.contains("keyboard")
            || lower.contains("wooting")
            || lower.contains("keychron")
            || lower.contains("apex")
            || lower.contains("gmmk")
            || lower.contains("azoth")
            || (usage_page == 0x0001 && usage == 0x0006)
        {
            DeviceCategory::Keyboard
        } else if lower.contains("controller")
            || lower.contains("gamepad")
            || lower.contains("dualsense")
            || lower.contains("dualshock")
            || lower.contains("xbox")
            || lower.contains("8bitdo")
            || (usage_page == 0x0001 && matches!(usage, 0x0004 | 0x0005))
        {
            DeviceCategory::Gamepad
        } else if lower.contains("audio") || lower.contains("speaker") || lower.contains("dac") {
            DeviceCategory::Audio
        } else if lower.contains("receiver") || lower.contains("dongle") || lower.contains("dock") {
            DeviceCategory::Dock
        } else {
            DeviceCategory::Accessory
        };

        let wireless = lower.contains("wireless")
            || lower.contains("receiver")
            || lower.contains("dongle")
            || lower.contains("lightspeed")
            || lower.contains("bluetooth");

        let vendor_slug = vendor
            .to_ascii_lowercase()
            .replace([' ', '/'], "-")
            .replace("--", "-");

        let capabilities =
            capabilities_for_protocol_and_category(protocol, category, wireless, &name);
        let endpoints = endpoints_for_protocol(protocol);

        DeviceSpec {
            vid,
            vendor: vendor.to_owned(),
            protocol,
            pid,
            slug: format!("{vendor_slug}-{vid:04x}-{pid:04x}"),
            name,
            category,
            wireless,
            report_id: DEFAULT_REPORT_ID,
            reply_wait_us: 1_000,
            tx_ids: TransactionIds::uniform(0x00),
            dpi_storage: Storage::NoStore,
            endpoints,
            capabilities,
            notes: Some(format!(
                "Auto-detected {} peripheral ({vid:04X}:{pid:04X}) via universal USB HID discovery.",
                protocol.label()
            )),
        }
    }

    /// Synthesize a safe generic specification for any unlisted Razer (`0x1532`) USB peripheral.
    ///
    /// Fang's HID session layer probes transaction IDs (`0x1F`, `0x3F`, `0x9F`, `0xFF`) automatically
    /// using read-only firmware version queries so newly released Razer hardware works out of the box.
    pub fn generic_fallback(pid: u16, product_name: Option<&str>) -> DeviceSpec {
        let name = product_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || format!("Razer Peripheral (0x{pid:04X})"),
                ToOwned::to_owned,
            );

        let lower = name.to_ascii_lowercase();
        let category = if lower.contains("mouse")
            || lower.contains("viper")
            || lower.contains("deathadder")
            || lower.contains("basilisk")
            || lower.contains("cobra")
            || lower.contains("naga")
            || lower.contains("orochi")
        {
            DeviceCategory::Mouse
        } else if lower.contains("keyboard")
            || lower.contains("blackwidow")
            || lower.contains("huntsman")
            || lower.contains("deathstalker")
            || lower.contains("ornata")
            || lower.contains("cynosa")
        {
            DeviceCategory::Keyboard
        } else if lower.contains("firefly")
            || lower.contains("goliathus")
            || lower.contains("strider")
        {
            DeviceCategory::Mousemat
        } else if lower.contains("dock") || lower.contains("dongle") {
            DeviceCategory::Dock
        } else if lower.contains("nommo") || lower.contains("leviathan") || lower.contains("kraken")
        {
            DeviceCategory::Audio
        } else {
            DeviceCategory::Unknown
        };

        let is_mouse = category == DeviceCategory::Mouse;
        let wireless =
            lower.contains("wireless") || lower.contains("dongle") || lower.contains("receiver");

        DeviceSpec {
            vid: RAZER_VID,
            vendor: "Razer".to_owned(),
            protocol: VendorProtocol::Razer90Byte,
            pid,
            slug: format!("razer-{pid:04x}"),
            name,
            category,
            wireless,
            report_id: DEFAULT_REPORT_ID,
            reply_wait_us: if wireless { 31_000 } else { 1_000 },
            tx_ids: TransactionIds::uniform(0x1F),
            dpi_storage: Storage::NoStore,
            endpoints: Vec::new(),
            capabilities: DeviceCapabilities {
                dpi: is_mouse,
                dpi_stages: is_mouse,
                max_dpi: if is_mouse { 30_000 } else { 0 },
                polling: if is_mouse {
                    PollingProtocol::Classic
                } else {
                    PollingProtocol::None
                },
                battery: wireless,
                idle_timer: wireless,
                low_battery_threshold: wireless,
                scroll_wheel: false,
                lighting: LightingProtocol::ExtendedMatrix,
                default_led: if category == DeviceCategory::Keyboard {
                    LedId::Backlight
                } else {
                    LedId::Zero
                },
                matrix_rows: 0,
                matrix_cols: 0,
                onboard_keymap: false,
                keyswitch_optimization: false,
                dongle_led: false,
            },
            notes: Some(
                "Auto-detected via generic Razer 0x1532 fallback; transaction ID is probed on connect."
                    .to_owned(),
            ),
        }
    }
}

/// Helper builder for concise mouse catalog definitions.
struct MouseBuilder {
    pid: u16,
    slug: &'static str,
    name: &'static str,
    wireless: bool,
    max_dpi: u16,
    polling: PollingProtocol,
    lighting: LightingProtocol,
    led: LedId,
    tx: TransactionIds,
    wait_us: u64,
    scroll: bool,
    dpi_storage: Storage,
    onboard_keymap: bool,
}

impl MouseBuilder {
    fn modern(
        pid: u16,
        slug: &'static str,
        name: &'static str,
        wireless: bool,
        max_dpi: u16,
    ) -> Self {
        Self {
            pid,
            slug,
            name,
            wireless,
            max_dpi,
            polling: PollingProtocol::Classic,
            lighting: LightingProtocol::ExtendedMatrix,
            led: LedId::Zero,
            tx: TransactionIds::uniform(0x1F),
            wait_us: if wireless { 31_000 } else { 600 },
            scroll: false,
            dpi_storage: Storage::NoStore,
            onboard_keymap: true,
        }
    }

    fn polling(mut self, protocol: PollingProtocol) -> Self {
        self.polling = protocol;
        self
    }

    fn no_rgb(mut self) -> Self {
        self.lighting = LightingProtocol::None;
        self
    }

    fn lighting(mut self, protocol: LightingProtocol, led: LedId) -> Self {
        self.lighting = protocol;
        self.led = led;
        self
    }

    fn tx(mut self, tx: TransactionIds) -> Self {
        self.tx = tx;
        self
    }

    fn wait_us(mut self, wait_us: u64) -> Self {
        self.wait_us = wait_us;
        self
    }

    fn scroll(mut self) -> Self {
        self.scroll = true;
        self
    }

    fn varstore_dpi(mut self) -> Self {
        self.dpi_storage = Storage::VarStore;
        self
    }

    fn build(self) -> DeviceSpec {
        DeviceSpec {
            vid: RAZER_VID,
            vendor: "Razer".to_owned(),
            protocol: VendorProtocol::Razer90Byte,
            pid: self.pid,
            slug: self.slug.to_owned(),
            name: self.name.to_owned(),
            category: DeviceCategory::Mouse,
            wireless: self.wireless,
            report_id: DEFAULT_REPORT_ID,
            reply_wait_us: self.wait_us,
            tx_ids: self.tx,
            dpi_storage: self.dpi_storage,
            endpoints: Vec::new(),
            capabilities: DeviceCapabilities {
                dpi: true,
                dpi_stages: true,
                max_dpi: self.max_dpi,
                polling: self.polling,
                battery: self.wireless,
                idle_timer: self.wireless,
                low_battery_threshold: self.wireless,
                scroll_wheel: self.scroll,
                lighting: self.lighting,
                default_led: self.led,
                matrix_rows: 0,
                matrix_cols: 0,
                onboard_keymap: self.onboard_keymap,
                keyswitch_optimization: false,
                dongle_led: false,
            },
            notes: None,
        }
    }
}

/// Helper builder for concise keyboard catalog definitions.
struct KeyboardBuilder {
    pid: u16,
    slug: &'static str,
    name: &'static str,
    wireless: bool,
    rows: u8,
    cols: u8,
    lighting: LightingProtocol,
    polling: PollingProtocol,
    tx: TransactionIds,
    onboard_keymap: bool,
    keyswitch_opt: bool,
    endpoints: Vec<HidEndpointHint>,
}

impl KeyboardBuilder {
    fn modern(pid: u16, slug: &'static str, name: &'static str, rows: u8, cols: u8) -> Self {
        Self {
            pid,
            slug,
            name,
            wireless: false,
            rows,
            cols,
            lighting: LightingProtocol::ExtendedMatrix,
            polling: PollingProtocol::None,
            tx: TransactionIds::uniform(0x1F),
            onboard_keymap: true,
            keyswitch_opt: false,
            endpoints: Vec::new(),
        }
    }

    fn wireless(mut self) -> Self {
        self.wireless = true;
        self
    }

    fn standard_matrix(mut self) -> Self {
        self.lighting = LightingProtocol::StandardMatrix;
        self.tx = TransactionIds::uniform(0x3F);
        self.onboard_keymap = false;
        self
    }

    fn hyperpolling(mut self) -> Self {
        self.polling = PollingProtocol::HyperPolling;
        self
    }

    fn tx(mut self, tx: TransactionIds) -> Self {
        self.tx = tx;
        self
    }

    fn keyswitch_opt(mut self) -> Self {
        self.keyswitch_opt = true;
        self
    }

    fn endpoints(mut self, endpoints: Vec<HidEndpointHint>) -> Self {
        self.endpoints = endpoints;
        self
    }

    fn build(self) -> DeviceSpec {
        DeviceSpec {
            vid: RAZER_VID,
            vendor: "Razer".to_owned(),
            protocol: VendorProtocol::Razer90Byte,
            pid: self.pid,
            slug: self.slug.to_owned(),
            name: self.name.to_owned(),
            category: DeviceCategory::Keyboard,
            wireless: self.wireless,
            report_id: DEFAULT_REPORT_ID,
            reply_wait_us: if self.wireless { 4_900 } else { 600 },
            tx_ids: self.tx,
            dpi_storage: Storage::NoStore,
            endpoints: self.endpoints,
            capabilities: DeviceCapabilities {
                dpi: false,
                dpi_stages: false,
                max_dpi: 0,
                polling: self.polling,
                battery: self.wireless,
                idle_timer: self.wireless,
                low_battery_threshold: self.wireless,
                scroll_wheel: false,
                lighting: self.lighting,
                default_led: LedId::Backlight,
                matrix_rows: self.rows,
                matrix_cols: self.cols,
                onboard_keymap: self.onboard_keymap,
                keyswitch_optimization: self.keyswitch_opt,
                dongle_led: false,
            },
            notes: None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn accessory(
    pid: u16,
    slug: &'static str,
    name: &'static str,
    category: DeviceCategory,
    tx: u8,
    lighting: LightingProtocol,
    led: LedId,
    cols: u8,
) -> DeviceSpec {
    DeviceSpec {
        vid: RAZER_VID,
        vendor: "Razer".to_owned(),
        protocol: VendorProtocol::Razer90Byte,
        pid,
        slug: slug.to_owned(),
        name: name.to_owned(),
        category,
        wireless: false,
        report_id: DEFAULT_REPORT_ID,
        reply_wait_us: 900,
        tx_ids: TransactionIds::uniform(tx),
        dpi_storage: Storage::NoStore,
        endpoints: Vec::new(),
        capabilities: DeviceCapabilities {
            lighting,
            default_led: led,
            matrix_rows: u8::from(cols > 0),
            matrix_cols: cols,
            ..DeviceCapabilities::default()
        },
        notes: None,
    }
}

#[allow(clippy::too_many_lines)]
fn builtin_specs() -> Vec<DeviceSpec> {
    let basilisk_v3_tx = TransactionIds {
        default: 0x1F,
        power: Some(0xFF),
        ..TransactionIds::uniform(0x1F)
    };
    let viper_mini_tx = TransactionIds {
        default: 0x3F,
        dpi: Some(0xFF),
        polling: Some(0xFF),
        ..TransactionIds::uniform(0x3F)
    };
    let bw_v4_endpoints = vec![
        HidEndpointHint {
            interface: Some(3),
            usage_page: Some(0x000C),
            usage: Some(0x0001),
        },
        HidEndpointHint {
            interface: Some(3),
            usage_page: Some(0x0001),
            usage: Some(0x0000),
        },
    ];

    let mut specs = vec![
        // ====================================================================
        // MICE — Modern Flagships & Wireless Series
        // ====================================================================
        MouseBuilder::modern(
            0x00E5,
            "viper-v4-pro-wired",
            "Razer Viper V4 Pro (Wired)",
            false,
            45_000,
        )
        .polling(PollingProtocol::HyperPolling)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00E6,
            "viper-v4-pro-wireless",
            "Razer Viper V4 Pro (Wireless)",
            true,
            45_000,
        )
        .polling(PollingProtocol::HyperPolling)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00C0,
            "viper-v3-pro-wired",
            "Razer Viper V3 Pro (Wired)",
            false,
            35_000,
        )
        .polling(PollingProtocol::Classic)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00C1,
            "viper-v3-pro-wireless",
            "Razer Viper V3 Pro (Wireless)",
            true,
            35_000,
        )
        .polling(PollingProtocol::HyperPolling)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00DE,
            "viper-v3-pro-se-wired",
            "Razer Viper V3 Pro SE (Wired)",
            false,
            35_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00DF,
            "viper-v3-pro-se-wireless",
            "Razer Viper V3 Pro SE (Wireless)",
            true,
            35_000,
        )
        .polling(PollingProtocol::HyperPolling)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00B8,
            "viper-v3-hyperspeed",
            "Razer Viper V3 HyperSpeed",
            true,
            30_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00A5,
            "viper-v2-pro-wired",
            "Razer Viper V2 Pro (Wired)",
            false,
            30_000,
        )
        .tx(basilisk_v3_tx)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00A6,
            "viper-v2-pro-wireless",
            "Razer Viper V2 Pro (Wireless)",
            true,
            30_000,
        )
        .tx(basilisk_v3_tx)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x009E,
            "viper-mini-se-wired",
            "Razer Viper Mini Signature Edition (Wired)",
            false,
            30_000,
        )
        .polling(PollingProtocol::HyperPollingDualWrite)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x009F,
            "viper-mini-se-wireless",
            "Razer Viper Mini Signature Edition (Wireless)",
            true,
            30_000,
        )
        .polling(PollingProtocol::HyperPollingDualWrite)
        .no_rgb()
        .build(),
        MouseBuilder::modern(0x0091, "viper-8k", "Razer Viper 8KHz", false, 20_000)
            .polling(PollingProtocol::HyperPollingDualWrite)
            .tx(TransactionIds::uniform(0x3F))
            .build(),
        MouseBuilder::modern(0x008A, "viper-mini", "Razer Viper Mini", false, 8_500)
            .tx(viper_mini_tx)
            .build(),
        MouseBuilder::modern(0x0078, "viper", "Razer Viper", false, 16_000)
            .tx(TransactionIds::uniform(0x3F))
            .build(),
        MouseBuilder::modern(
            0x007A,
            "viper-ultimate-wired",
            "Razer Viper Ultimate (Wired)",
            false,
            20_000,
        )
        .tx(TransactionIds::uniform(0x3F))
        .build(),
        MouseBuilder::modern(
            0x007B,
            "viper-ultimate-wireless",
            "Razer Viper Ultimate (Wireless)",
            true,
            20_000,
        )
        .tx(TransactionIds::uniform(0x3F))
        .wait_us(59_900)
        .build(),
        // DeathAdder family
        MouseBuilder::modern(
            0x00BE,
            "deathadder-v4-pro-wired",
            "Razer DeathAdder V4 Pro (Wired)",
            false,
            45_000,
        )
        .polling(PollingProtocol::HyperPolling)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00BF,
            "deathadder-v4-pro-wireless",
            "Razer DeathAdder V4 Pro (Wireless)",
            true,
            45_000,
        )
        .polling(PollingProtocol::HyperPolling)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00B2,
            "deathadder-v3",
            "Razer DeathAdder V3",
            false,
            30_000,
        )
        .polling(PollingProtocol::HyperPolling)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00B6,
            "deathadder-v3-pro-wired",
            "Razer DeathAdder V3 Pro (Wired)",
            false,
            30_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00B7,
            "deathadder-v3-pro-wireless",
            "Razer DeathAdder V3 Pro (Wireless)",
            true,
            30_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00C2,
            "deathadder-v3-pro-wired-alt",
            "Razer DeathAdder V3 Pro Alt (Wired)",
            false,
            30_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00C3,
            "deathadder-v3-pro-wireless-alt",
            "Razer DeathAdder V3 Pro Alt (Wireless)",
            true,
            30_000,
        )
        .polling(PollingProtocol::HyperPollingDualWrite)
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00C4,
            "deathadder-v3-hyperspeed-wired",
            "Razer DeathAdder V3 HyperSpeed (Wired)",
            false,
            26_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00C5,
            "deathadder-v3-hyperspeed-wireless",
            "Razer DeathAdder V3 HyperSpeed (Wireless)",
            true,
            26_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x0084,
            "deathadder-v2",
            "Razer DeathAdder V2",
            false,
            20_000,
        )
        .tx(TransactionIds::uniform(0x3F))
        .build(),
        MouseBuilder::modern(
            0x007C,
            "deathadder-v2-pro-wired",
            "Razer DeathAdder V2 Pro (Wired)",
            false,
            20_000,
        )
        .tx(TransactionIds::uniform(0x3F))
        .build(),
        MouseBuilder::modern(
            0x007D,
            "deathadder-v2-pro-wireless",
            "Razer DeathAdder V2 Pro (Wireless)",
            true,
            20_000,
        )
        .tx(TransactionIds::uniform(0x3F))
        .build(),
        MouseBuilder::modern(
            0x008C,
            "deathadder-v2-mini",
            "Razer DeathAdder V2 Mini",
            false,
            8_500,
        )
        .tx(TransactionIds::uniform(0x3F))
        .build(),
        MouseBuilder::modern(
            0x009C,
            "deathadder-v2-x-hyperspeed",
            "Razer DeathAdder V2 X HyperSpeed",
            true,
            14_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x005C,
            "deathadder-elite",
            "Razer DeathAdder Elite",
            false,
            16_000,
        )
        .lighting(LightingProtocol::MouseExtendedMatrix, LedId::Logo)
        .tx(TransactionIds::uniform(0xFF))
        .build(),
        MouseBuilder::modern(
            0x006E,
            "deathadder-essential",
            "Razer DeathAdder Essential",
            false,
            6_400,
        )
        .lighting(LightingProtocol::ClassicLed, LedId::Logo)
        .tx(TransactionIds::uniform(0xFF))
        .build(),
        MouseBuilder::modern(
            0x0098,
            "deathadder-essential-2021",
            "Razer DeathAdder Essential (2021)",
            false,
            6_400,
        )
        .lighting(LightingProtocol::ClassicLed, LedId::Logo)
        .tx(TransactionIds::uniform(0xFF))
        .build(),
        // Basilisk family (with tactile/free-spin/Smart-Reel scroll wheel support!)
        MouseBuilder::modern(
            0x00CC,
            "basilisk-v3-pro-35k-wired",
            "Razer Basilisk V3 Pro 35K (Wired)",
            false,
            35_000,
        )
        .tx(basilisk_v3_tx)
        .scroll()
        .build(),
        MouseBuilder::modern(
            0x00CD,
            "basilisk-v3-pro-35k-wireless",
            "Razer Basilisk V3 Pro 35K (Wireless)",
            true,
            35_000,
        )
        .tx(basilisk_v3_tx)
        .scroll()
        .build(),
        MouseBuilder::modern(
            0x00CB,
            "basilisk-v3-35k",
            "Razer Basilisk V3 35K",
            false,
            35_000,
        )
        .scroll()
        .build(),
        MouseBuilder::modern(
            0x00AA,
            "basilisk-v3-pro-wired",
            "Razer Basilisk V3 Pro (Wired)",
            false,
            30_000,
        )
        .tx(basilisk_v3_tx)
        .scroll()
        .build(),
        MouseBuilder::modern(
            0x00AB,
            "basilisk-v3-pro-wireless",
            "Razer Basilisk V3 Pro (Wireless)",
            true,
            30_000,
        )
        .tx(basilisk_v3_tx)
        .scroll()
        .build(),
        MouseBuilder::modern(0x0099, "basilisk-v3", "Razer Basilisk V3", false, 26_000)
            .scroll()
            .build(),
        MouseBuilder::modern(
            0x00B9,
            "basilisk-v3-x-hyperspeed",
            "Razer Basilisk V3 X HyperSpeed",
            true,
            18_000,
        )
        .build(),
        MouseBuilder::modern(0x0085, "basilisk-v2", "Razer Basilisk V2", false, 20_000)
            .tx(TransactionIds::uniform(0x3F))
            .build(),
        MouseBuilder::modern(
            0x0086,
            "basilisk-ultimate-wired",
            "Razer Basilisk Ultimate (Wired)",
            false,
            20_000,
        )
        .tx(TransactionIds::uniform(0x3F))
        .build(),
        MouseBuilder::modern(
            0x0088,
            "basilisk-ultimate-receiver",
            "Razer Basilisk Ultimate (Wireless)",
            true,
            20_000,
        )
        .tx(TransactionIds::uniform(0x3F))
        .build(),
        MouseBuilder::modern(
            0x0083,
            "basilisk-x-hyperspeed",
            "Razer Basilisk X HyperSpeed",
            true,
            16_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00D3,
            "basilisk-mobile-wired",
            "Razer Basilisk Mobile (Wired)",
            false,
            18_000,
        )
        .build(),
        MouseBuilder::modern(
            0x00D4,
            "basilisk-mobile-wireless",
            "Razer Basilisk Mobile (Wireless)",
            true,
            18_000,
        )
        .build(),
        // Cobra, Naga, Orochi, Pro Click, Mamba
        MouseBuilder::modern(0x00A3, "cobra", "Razer Cobra", false, 8_500).build(),
        MouseBuilder::modern(
            0x00AF,
            "cobra-pro-wired",
            "Razer Cobra Pro (Wired)",
            false,
            30_000,
        )
        .tx(basilisk_v3_tx)
        .build(),
        MouseBuilder::modern(
            0x00B0,
            "cobra-pro-wireless",
            "Razer Cobra Pro (Wireless)",
            true,
            30_000,
        )
        .tx(basilisk_v3_tx)
        .build(),
        MouseBuilder::modern(
            0x00DA,
            "cobra-hyperspeed-wired",
            "Razer Cobra HyperSpeed (Wired)",
            false,
            26_000,
        )
        .build(),
        MouseBuilder::modern(
            0x00DB,
            "cobra-hyperspeed-wireless",
            "Razer Cobra HyperSpeed (Wireless)",
            true,
            26_000,
        )
        .build(),
        MouseBuilder::modern(
            0x00A7,
            "naga-v2-pro-wired",
            "Razer Naga V2 Pro (Wired)",
            false,
            30_000,
        )
        .varstore_dpi()
        .build(),
        MouseBuilder::modern(
            0x00A8,
            "naga-v2-pro-wireless",
            "Razer Naga V2 Pro (Wireless)",
            true,
            30_000,
        )
        .varstore_dpi()
        .build(),
        MouseBuilder::modern(
            0x00B4,
            "naga-v2-hyperspeed",
            "Razer Naga V2 HyperSpeed",
            true,
            30_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x008F,
            "naga-pro-wired",
            "Razer Naga Pro (Wired)",
            false,
            20_000,
        )
        .varstore_dpi()
        .build(),
        MouseBuilder::modern(
            0x0090,
            "naga-pro-wireless",
            "Razer Naga Pro (Wireless)",
            true,
            20_000,
        )
        .varstore_dpi()
        .build(),
        MouseBuilder::modern(0x0067, "naga-trinity", "Razer Naga Trinity", false, 16_000)
            .tx(TransactionIds::uniform(0x3F))
            .build(),
        MouseBuilder::modern(0x0096, "naga-x", "Razer Naga X", false, 18_000)
            .tx(TransactionIds::uniform(0x3F))
            .build(),
        MouseBuilder::modern(
            0x008D,
            "naga-left-handed-2020",
            "Razer Naga Left-Handed Edition (2020)",
            false,
            20_000,
        )
        .tx(TransactionIds::uniform(0x3F))
        .build(),
        MouseBuilder::modern(
            0x0094,
            "orochi-v2",
            "Razer Orochi V2 (Wireless)",
            true,
            18_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00E0,
            "orochi-v2-2026",
            "Razer Orochi V2 (2026 Receiver)",
            true,
            18_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(
            0x00D0,
            "pro-click-v2-wired",
            "Razer Pro Click V2 (Wired)",
            false,
            30_000,
        )
        .build(),
        MouseBuilder::modern(
            0x00D1,
            "pro-click-v2-wireless",
            "Razer Pro Click V2 (Wireless)",
            true,
            30_000,
        )
        .build(),
        MouseBuilder::modern(
            0x00C7,
            "pro-click-v2-vertical-wired",
            "Razer Pro Click V2 Vertical (Wired)",
            false,
            30_000,
        )
        .build(),
        MouseBuilder::modern(
            0x00C8,
            "pro-click-v2-vertical-wireless",
            "Razer Pro Click V2 Vertical (Wireless)",
            true,
            30_000,
        )
        .build(),
        MouseBuilder::modern(
            0x009A,
            "pro-click-mini",
            "Razer Pro Click Mini",
            true,
            12_000,
        )
        .no_rgb()
        .build(),
        MouseBuilder::modern(0x006C, "mamba-elite", "Razer Mamba Elite", false, 16_000)
            .tx(TransactionIds::uniform(0x3F))
            .build(),
        MouseBuilder::modern(
            0x0072,
            "mamba-wireless-receiver",
            "Razer Mamba Wireless (Receiver)",
            true,
            16_000,
        )
        .tx(TransactionIds::uniform(0x3F))
        .build(),
        MouseBuilder::modern(
            0x0073,
            "mamba-wireless-wired",
            "Razer Mamba Wireless (Wired)",
            false,
            16_000,
        )
        .tx(TransactionIds::uniform(0x3F))
        .build(),
        // HyperPolling 8K Wireless Dongle
        DeviceSpec {
            vid: RAZER_VID,
            vendor: "Razer".to_owned(),
            protocol: VendorProtocol::Razer90Byte,
            pid: 0x00B3,
            slug: "hyperpolling-wireless-dongle".to_owned(),
            name: "Razer HyperPolling 8KHz Wireless Dongle".to_owned(),
            category: DeviceCategory::Dock,
            wireless: true,
            report_id: DEFAULT_REPORT_ID,
            reply_wait_us: 31_000,
            tx_ids: TransactionIds::uniform(0x1F),
            dpi_storage: Storage::NoStore,
            endpoints: Vec::new(),
            capabilities: DeviceCapabilities {
                dpi: true,
                dpi_stages: true,
                max_dpi: 35_000,
                polling: PollingProtocol::HyperPollingDualWrite,
                battery: true,
                idle_timer: true,
                low_battery_threshold: true,
                dongle_led: true,
                ..DeviceCapabilities::default()
            },
            notes: Some(
                "Supports up to 8000 Hz wireless polling and configurable status LED.".to_owned(),
            ),
        },
        // ====================================================================
        // KEYBOARDS — BlackWidow, Huntsman, DeathStalker, Ornata, Cynosa, Joro
        // ====================================================================
        KeyboardBuilder::modern(
            0x028D,
            "blackwidow-v4-pro",
            "Razer BlackWidow V4 Pro",
            6,
            22,
        )
        .hyperpolling()
        .endpoints(bw_v4_endpoints.clone())
        .build(),
        KeyboardBuilder::modern(
            0x02B3,
            "blackwidow-v4-pro-75",
            "Razer BlackWidow V4 Pro 75%",
            6,
            18,
        )
        .hyperpolling()
        .endpoints(bw_v4_endpoints.clone())
        .build(),
        KeyboardBuilder::modern(0x02A5, "blackwidow-v4-75", "Razer BlackWidow V4 75%", 6, 18)
            .hyperpolling()
            .endpoints(bw_v4_endpoints.clone())
            .build(),
        KeyboardBuilder::modern(0x0287, "blackwidow-v4", "Razer BlackWidow V4", 6, 22)
            .hyperpolling()
            .endpoints(bw_v4_endpoints)
            .build(),
        KeyboardBuilder::modern(0x0293, "blackwidow-v4-x", "Razer BlackWidow V4 X", 6, 22).build(),
        KeyboardBuilder::modern(
            0x02B9,
            "blackwidow-v4-mini-wired",
            "Razer BlackWidow V4 Mini HyperSpeed (Wired)",
            6,
            16,
        )
        .build(),
        KeyboardBuilder::modern(
            0x02BA,
            "blackwidow-v4-mini-wireless",
            "Razer BlackWidow V4 Mini HyperSpeed (Wireless)",
            6,
            16,
        )
        .wireless()
        .tx(TransactionIds::uniform(0x9F))
        .build(),
        KeyboardBuilder::modern(
            0x02D7,
            "blackwidow-v4-tkl-wired",
            "Razer BlackWidow V4 TKL HyperSpeed (Wired)",
            6,
            18,
        )
        .hyperpolling()
        .build(),
        KeyboardBuilder::modern(
            0x02D5,
            "blackwidow-v4-tkl-wireless",
            "Razer BlackWidow V4 TKL HyperSpeed (Wireless)",
            6,
            18,
        )
        .wireless()
        .hyperpolling()
        .tx(TransactionIds::uniform(0x9F))
        .build(),
        KeyboardBuilder::modern(
            0x02C9,
            "blackwidow-v4-lp-hyperspeed",
            "Razer BlackWidow V4 Low-Profile HyperSpeed",
            6,
            22,
        )
        .wireless()
        .hyperpolling()
        .tx(TransactionIds::uniform(0x9F))
        .build(),
        KeyboardBuilder::modern(
            0x02D4,
            "blackwidow-v4-lp-tkl-wired",
            "Razer BlackWidow V4 Low-Profile TKL (Wired)",
            6,
            18,
        )
        .hyperpolling()
        .build(),
        KeyboardBuilder::modern(
            0x02D2,
            "blackwidow-v4-lp-tkl-wireless",
            "Razer BlackWidow V4 Low-Profile TKL (Wireless)",
            6,
            18,
        )
        .wireless()
        .hyperpolling()
        .tx(TransactionIds::uniform(0x9F))
        .build(),
        KeyboardBuilder::modern(0x024E, "blackwidow-v3", "Razer BlackWidow V3", 6, 22)
            .tx(TransactionIds {
                default: 0x3F,
                lighting: Some(0x1F),
                ..TransactionIds::uniform(0x3F)
            })
            .build(),
        KeyboardBuilder::modern(
            0x025A,
            "blackwidow-v3-pro-wired",
            "Razer BlackWidow V3 Pro (Wired)",
            6,
            22,
        )
        .tx(TransactionIds::uniform(0x1F))
        .build(),
        KeyboardBuilder::modern(
            0x025C,
            "blackwidow-v3-pro-wireless",
            "Razer BlackWidow V3 Pro (Wireless)",
            6,
            22,
        )
        .wireless()
        .tx(TransactionIds::uniform(0x1F))
        .build(),
        KeyboardBuilder::modern(
            0x0258,
            "blackwidow-v3-mini-wired",
            "Razer BlackWidow V3 Mini HyperSpeed (Wired)",
            6,
            16,
        )
        .build(),
        KeyboardBuilder::modern(
            0x0271,
            "blackwidow-v3-mini-wireless",
            "Razer BlackWidow V3 Mini HyperSpeed (Wireless)",
            6,
            16,
        )
        .wireless()
        .build(),
        KeyboardBuilder::modern(0x0228, "blackwidow-elite", "Razer BlackWidow Elite", 6, 22)
            .tx(TransactionIds::uniform(0x1F))
            .build(),
        KeyboardBuilder::modern(
            0x0221,
            "blackwidow-chroma-v2",
            "Razer BlackWidow Chroma V2",
            6,
            22,
        )
        .standard_matrix()
        .build(),
        KeyboardBuilder::modern(
            0x0203,
            "blackwidow-chroma",
            "Razer BlackWidow Chroma",
            6,
            22,
        )
        .standard_matrix()
        .build(),
        // Huntsman family
        KeyboardBuilder::modern(
            0x02CF,
            "huntsman-v3-pro-8khz",
            "Razer Huntsman V3 Pro 8KHz",
            6,
            22,
        )
        .hyperpolling()
        .build(),
        KeyboardBuilder::modern(
            0x02EA,
            "huntsman-v3-he-tkl-8khz",
            "Razer Huntsman V3 HE Magnetic TKL 8KHz",
            6,
            18,
        )
        .hyperpolling()
        .build(),
        KeyboardBuilder::modern(0x02A6, "huntsman-v3-pro", "Razer Huntsman V3 Pro", 6, 22).build(),
        KeyboardBuilder::modern(
            0x02A7,
            "huntsman-v3-pro-tkl",
            "Razer Huntsman V3 Pro TKL",
            6,
            18,
        )
        .build(),
        KeyboardBuilder::modern(
            0x02B0,
            "huntsman-v3-pro-mini",
            "Razer Huntsman V3 Pro Mini",
            6,
            15,
        )
        .build(),
        KeyboardBuilder::modern(0x026C, "huntsman-v2", "Razer Huntsman V2", 6, 22)
            .hyperpolling()
            .keyswitch_opt()
            .build(),
        KeyboardBuilder::modern(
            0x026B,
            "huntsman-v2-tkl",
            "Razer Huntsman V2 Tenkeyless",
            6,
            18,
        )
        .hyperpolling()
        .keyswitch_opt()
        .build(),
        KeyboardBuilder::modern(
            0x0266,
            "huntsman-v2-analog",
            "Razer Huntsman V2 Analog",
            6,
            22,
        )
        .build(),
        KeyboardBuilder::modern(0x0257, "huntsman-mini", "Razer Huntsman Mini", 6, 15).build(),
        KeyboardBuilder::modern(
            0x0282,
            "huntsman-mini-analog",
            "Razer Huntsman Mini Analog",
            6,
            15,
        )
        .build(),
        KeyboardBuilder::modern(0x0226, "huntsman-elite", "Razer Huntsman Elite", 6, 22)
            .tx(TransactionIds::uniform(0x1F))
            .build(),
        KeyboardBuilder::modern(0x0227, "huntsman", "Razer Huntsman", 6, 22)
            .tx(TransactionIds::uniform(0x1F))
            .build(),
        KeyboardBuilder::modern(
            0x0243,
            "huntsman-te",
            "Razer Huntsman Tournament Edition",
            6,
            18,
        )
        .tx(TransactionIds::uniform(0x1F))
        .build(),
        // DeathStalker, Ornata, Cynosa, Joro, Tartarus
        KeyboardBuilder::modern(
            0x0292,
            "deathstalker-v2-pro-wired",
            "Razer DeathStalker V2 Pro (Wired)",
            6,
            22,
        )
        .build(),
        KeyboardBuilder::modern(
            0x0290,
            "deathstalker-v2-pro-wireless",
            "Razer DeathStalker V2 Pro (Wireless)",
            6,
            22,
        )
        .wireless()
        .build(),
        KeyboardBuilder::modern(
            0x0298,
            "deathstalker-v2-pro-tkl-wired",
            "Razer DeathStalker V2 Pro TKL (Wired)",
            6,
            18,
        )
        .build(),
        KeyboardBuilder::modern(
            0x0296,
            "deathstalker-v2-pro-tkl-wireless",
            "Razer DeathStalker V2 Pro TKL (Wireless)",
            6,
            18,
        )
        .wireless()
        .build(),
        KeyboardBuilder::modern(0x0295, "deathstalker-v2", "Razer DeathStalker V2", 6, 22).build(),
        KeyboardBuilder::modern(0x02A1, "ornata-v3", "Razer Ornata V3", 1, 10).build(),
        KeyboardBuilder::modern(0x0294, "ornata-v3-x", "Razer Ornata V3 X", 1, 1).build(),
        KeyboardBuilder::modern(0x02A3, "ornata-v3-tkl", "Razer Ornata V3 Tenkeyless", 1, 8)
            .build(),
        KeyboardBuilder::modern(0x025D, "ornata-v2", "Razer Ornata V2", 6, 22).build(),
        KeyboardBuilder::modern(0x025E, "cynosa-v2", "Razer Cynosa V2", 6, 22).build(),
        KeyboardBuilder::modern(0x022A, "cynosa-chroma", "Razer Cynosa Chroma", 6, 22)
            .tx(TransactionIds::uniform(0x3F))
            .build(),
        KeyboardBuilder::modern(0x02CD, "joro", "Razer Joro", 6, 16)
            .endpoints(vec![HidEndpointHint {
                interface: Some(3),
                usage_page: None,
                usage: None,
            }])
            .build(),
        DeviceSpec {
            vid: RAZER_VID,
            vendor: "Razer".to_owned(),
            protocol: VendorProtocol::Razer90Byte,
            pid: 0x0244,
            slug: "tartarus-pro".to_owned(),
            name: "Razer Tartarus Pro".to_owned(),
            category: DeviceCategory::Keypad,
            wireless: false,
            report_id: DEFAULT_REPORT_ID,
            reply_wait_us: 600,
            tx_ids: TransactionIds::uniform(0x1F),
            dpi_storage: Storage::NoStore,
            endpoints: Vec::new(),
            capabilities: DeviceCapabilities {
                lighting: LightingProtocol::ExtendedMatrix,
                default_led: LedId::Backlight,
                matrix_rows: 4,
                matrix_cols: 6,
                onboard_keymap: true,
                ..DeviceCapabilities::default()
            },
            notes: None,
        },
        DeviceSpec {
            vid: RAZER_VID,
            vendor: "Razer".to_owned(),
            protocol: VendorProtocol::Razer90Byte,
            pid: 0x022B,
            slug: "tartarus-v2".to_owned(),
            name: "Razer Tartarus V2".to_owned(),
            category: DeviceCategory::Keypad,
            wireless: false,
            report_id: DEFAULT_REPORT_ID,
            reply_wait_us: 600,
            tx_ids: TransactionIds::uniform(0x1F),
            dpi_storage: Storage::NoStore,
            endpoints: Vec::new(),
            capabilities: DeviceCapabilities {
                lighting: LightingProtocol::ExtendedMatrix,
                default_led: LedId::Backlight,
                matrix_rows: 4,
                matrix_cols: 6,
                onboard_keymap: true,
                ..DeviceCapabilities::default()
            },
            notes: None,
        },
        // ====================================================================
        // MOUSEMATS, DOCKS, AUDIO & CHROMA ACCESSORIES
        // ====================================================================
        accessory(
            0x0C08,
            "firefly-v2-pro",
            "Razer Firefly V2 Pro",
            DeviceCategory::Mousemat,
            0x1F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            15,
        ),
        accessory(
            0x0C04,
            "firefly-v2",
            "Razer Firefly V2",
            DeviceCategory::Mousemat,
            0x3F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            19,
        ),
        accessory(
            0x0C00,
            "firefly",
            "Razer Firefly Chroma",
            DeviceCategory::Mousemat,
            0x3F,
            LightingProtocol::StandardMatrix,
            LedId::Zero,
            15,
        ),
        accessory(
            0x0C01,
            "goliathus-chroma",
            "Razer Goliathus Chroma",
            DeviceCategory::Mousemat,
            0x3F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            1,
        ),
        accessory(
            0x0C02,
            "goliathus-chroma-extended",
            "Razer Goliathus Chroma Extended",
            DeviceCategory::Mousemat,
            0x3F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            1,
        ),
        accessory(
            0x0C06,
            "goliathus-chroma-3xl",
            "Razer Goliathus Chroma 3XL",
            DeviceCategory::Mousemat,
            0x3F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            1,
        ),
        accessory(
            0x0C05,
            "strider-chroma",
            "Razer Strider Chroma",
            DeviceCategory::Mousemat,
            0x1F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            19,
        ),
        accessory(
            0x0068,
            "firefly-hyperflux",
            "Razer Firefly HyperFlux",
            DeviceCategory::Mousemat,
            0x3F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            1,
        ),
        accessory(
            0x007E,
            "mouse-dock-chroma",
            "Razer Mouse Dock Chroma",
            DeviceCategory::Dock,
            0x3F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            1,
        ),
        accessory(
            0x00A4,
            "mouse-dock-pro",
            "Razer Mouse Dock Pro",
            DeviceCategory::Dock,
            0x1F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            8,
        ),
        accessory(
            0x00F1,
            "mouse-dock-v2-pro",
            "Razer Mouse Dock V2 Pro",
            DeviceCategory::Dock,
            0x1F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            8,
        ),
        accessory(
            0x0F20,
            "base-station-v2-chroma",
            "Razer Base Station V2 Chroma",
            DeviceCategory::Accessory,
            0x1F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            8,
        ),
        accessory(
            0x0F08,
            "base-station-chroma",
            "Razer Base Station Chroma",
            DeviceCategory::Accessory,
            0x3F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            15,
        ),
        accessory(
            0x0F1F,
            "chroma-argb-controller",
            "Razer Chroma Addressable RGB Controller",
            DeviceCategory::Accessory,
            0x1F,
            LightingProtocol::ExtendedMatrix,
            LedId::ArgbChannel(1),
            40,
        ),
        accessory(
            0x0F1D,
            "mouse-bungee-v3-chroma",
            "Razer Mouse Bungee V3 Chroma",
            DeviceCategory::Accessory,
            0x1F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            8,
        ),
        accessory(
            0x0F26,
            "charging-pad-chroma",
            "Razer Charging Pad Chroma",
            DeviceCategory::Dock,
            0x1F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            10,
        ),
        accessory(
            0x0F2B,
            "laptop-stand-chroma-v2",
            "Razer Laptop Stand Chroma V2",
            DeviceCategory::Accessory,
            0x1F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            16,
        ),
        accessory(
            0x0F0D,
            "laptop-stand-chroma",
            "Razer Laptop Stand Chroma",
            DeviceCategory::Accessory,
            0x3F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            16,
        ),
        accessory(
            0x0F1A,
            "core-x-chroma",
            "Razer Core X Chroma",
            DeviceCategory::Accessory,
            0x3F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            1,
        ),
        accessory(
            0x0F21,
            "thunderbolt-4-dock-chroma",
            "Razer Thunderbolt 4 Dock Chroma",
            DeviceCategory::Dock,
            0x1F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            1,
        ),
        accessory(
            0x0517,
            "nommo-chroma",
            "Razer Nommo Chroma",
            DeviceCategory::Audio,
            0x3F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            24,
        ),
        accessory(
            0x0518,
            "nommo-pro",
            "Razer Nommo Pro",
            DeviceCategory::Audio,
            0x3F,
            LightingProtocol::ExtendedMatrix,
            LedId::Zero,
            24,
        ),
    ];

    // Special Report ID 0x07 audio peripherals (Leviathan V2 & Nommo V2 X)
    specs.push(DeviceSpec {
        vid: RAZER_VID,
        vendor: "Razer".to_owned(),
        protocol: VendorProtocol::Razer90Byte,
        pid: 0x0532,
        slug: "leviathan-v2".to_owned(),
        name: "Razer Leviathan V2".to_owned(),
        category: DeviceCategory::Audio,
        wireless: false,
        report_id: 0x07,
        reply_wait_us: 1_000,
        tx_ids: TransactionIds::uniform(0x3F),
        dpi_storage: Storage::NoStore,
        endpoints: vec![HidEndpointHint {
            interface: Some(2),
            usage_page: None,
            usage: None,
        }],
        capabilities: DeviceCapabilities {
            lighting: LightingProtocol::ExtendedMatrix,
            default_led: LedId::Zero,
            matrix_rows: 1,
            matrix_cols: 18,
            ..DeviceCapabilities::default()
        },
        notes: Some("Uses HID Feature Report ID 0x07 on interface 2.".to_owned()),
    });

    specs.push(DeviceSpec {
        vid: RAZER_VID,
        vendor: "Razer".to_owned(),
        protocol: VendorProtocol::Razer90Byte,
        pid: 0x055E,
        slug: "nommo-v2-x".to_owned(),
        name: "Razer Nommo V2 X".to_owned(),
        category: DeviceCategory::Audio,
        wireless: false,
        report_id: 0x07,
        reply_wait_us: 1_000,
        tx_ids: TransactionIds::uniform(0x3F),
        dpi_storage: Storage::NoStore,
        endpoints: vec![HidEndpointHint {
            interface: Some(0),
            usage_page: Some(0x000C),
            usage: Some(0x0001),
        }],
        capabilities: DeviceCapabilities {
            lighting: LightingProtocol::ExtendedMatrix,
            default_led: LedId::Zero,
            ..DeviceCapabilities::default()
        },
        notes: Some("Uses HID Feature Report ID 0x07 on Consumer Control collection.".to_owned()),
    });

    specs.extend(multi_vendor_specs());
    specs
}

fn endpoints_for_protocol(protocol: VendorProtocol) -> Vec<HidEndpointHint> {
    match protocol {
        VendorProtocol::HidPlusPlus => vec![
            HidEndpointHint {
                interface: None,
                usage_page: Some(0xFF00),
                usage: Some(0x0001),
            },
            HidEndpointHint {
                interface: None,
                usage_page: Some(0xFF00),
                usage: Some(0x0002),
            },
            HidEndpointHint {
                interface: None,
                usage_page: Some(0xFF00),
                usage: None,
            },
        ],
        VendorProtocol::QmkVia => vec![HidEndpointHint {
            interface: None,
            usage_page: Some(0xFF60),
            usage: Some(0x0061),
        }],
        VendorProtocol::SteelSeries => vec![
            HidEndpointHint {
                interface: None,
                usage_page: Some(0xFFC0),
                usage: Some(0x0001),
            },
            HidEndpointHint {
                interface: None,
                usage_page: Some(0xFFC0),
                usage: None,
            },
        ],
        VendorProtocol::CorsairCue => vec![HidEndpointHint {
            interface: None,
            usage_page: Some(0xFF42),
            usage: None,
        }],
        VendorProtocol::Wooting => vec![HidEndpointHint {
            interface: None,
            usage_page: Some(0xFF55),
            usage: None,
        }],
        _ => Vec::new(),
    }
}

#[allow(clippy::too_many_lines)]
fn capabilities_for_protocol_and_category(
    protocol: VendorProtocol,
    category: DeviceCategory,
    wireless: bool,
    name: &str,
) -> DeviceCapabilities {
    let lower = name.to_ascii_lowercase();
    let has_8k = lower.contains("8k")
        || lower.contains("8000")
        || lower.contains("superlight 2")
        || lower.contains("haste 2")
        || lower.contains("sabre")
        || lower.contains("harpe");
    let explicit_rgb = lower.contains("rgb")
        || lower.contains("lightsync")
        || lower.contains("quadcast s")
        || lower.contains("g733")
        || lower.contains("g502")
        || lower.contains("aerox");

    let mut caps = DeviceCapabilities::default();
    match (protocol, category) {
        (VendorProtocol::HidPlusPlus, DeviceCategory::Mouse) => {
            caps.dpi = true;
            caps.max_dpi = if lower.contains("superlight 2") || lower.contains("x plus") {
                32_000
            } else {
                25_600
            };
            caps.polling = if has_8k {
                PollingProtocol::HyperPolling
            } else {
                PollingProtocol::Classic
            };
            caps.battery = wireless;
            if explicit_rgb {
                caps.lighting = LightingProtocol::ExtendedMatrix;
                caps.default_led = LedId::Logo;
            }
        }
        (VendorProtocol::HidPlusPlus, DeviceCategory::Dock) => {
            caps.dpi = true;
            caps.max_dpi = 32_000;
            caps.polling = PollingProtocol::Classic;
            caps.battery = true;
        }
        (
            VendorProtocol::HidPlusPlus
            | VendorProtocol::SteelSeries
            | VendorProtocol::CorsairCue
            | VendorProtocol::Wooting
            | VendorProtocol::Glorious
            | VendorProtocol::HyperX
            | VendorProtocol::AsusRog,
            DeviceCategory::Keyboard,
        ) => {
            caps.lighting = LightingProtocol::ExtendedMatrix;
            caps.default_led = LedId::Backlight;
            caps.matrix_rows = 6;
            caps.matrix_cols = 22;
            caps.battery = wireless;
        }
        (
            VendorProtocol::HidPlusPlus
            | VendorProtocol::CorsairCue
            | VendorProtocol::HyperX
            | VendorProtocol::AsusRog,
            DeviceCategory::Headset,
        ) => {
            caps.battery = wireless;
            if explicit_rgb {
                caps.lighting = LightingProtocol::ExtendedMatrix;
                caps.default_led = LedId::Logo;
            }
        }
        (VendorProtocol::QmkVia, DeviceCategory::Keyboard | DeviceCategory::Keypad) => {
            caps.lighting = LightingProtocol::ExtendedMatrix;
            caps.default_led = LedId::Backlight;
            caps.matrix_rows = 6;
            caps.matrix_cols = 16;
            caps.battery = wireless;
        }
        (VendorProtocol::SteelSeries, DeviceCategory::Mouse) => {
            caps.dpi = true;
            caps.max_dpi = 18_000;
            caps.polling = PollingProtocol::Classic;
            caps.battery = wireless;
            caps.lighting = LightingProtocol::ExtendedMatrix;
            caps.default_led = LedId::Logo;
        }
        (VendorProtocol::SteelSeries, DeviceCategory::Headset) => {
            caps.battery = wireless;
        }
        (
            VendorProtocol::CorsairCue
            | VendorProtocol::Wooting
            | VendorProtocol::Glorious
            | VendorProtocol::HyperX
            | VendorProtocol::AsusRog,
            DeviceCategory::Mouse,
        ) => {
            caps.dpi = true;
            caps.max_dpi = 26_000;
            caps.polling = if has_8k {
                PollingProtocol::HyperPolling
            } else {
                PollingProtocol::Classic
            };
            caps.battery = wireless;
            caps.lighting = LightingProtocol::ExtendedMatrix;
            caps.default_led = LedId::Logo;
        }
        (VendorProtocol::GamepadHid, DeviceCategory::Gamepad) => {
            caps.battery = wireless;
            if lower.contains("dualsense") || lower.contains("dualshock") {
                caps.lighting = LightingProtocol::ClassicLed;
                caps.default_led = LedId::Logo;
            }
        }
        (VendorProtocol::Elgato, DeviceCategory::StreamController) => {
            caps.lighting = LightingProtocol::ClassicLed;
            caps.default_led = LedId::Backlight;
        }
        (_, DeviceCategory::Microphone) if explicit_rgb => {
            caps.lighting = LightingProtocol::ExtendedMatrix;
            caps.default_led = LedId::Backlight;
        }
        _ => {}
    }
    caps
}

#[allow(clippy::too_many_arguments)]
fn universal_spec(
    vid: u16,
    pid: u16,
    slug: &str,
    name: &str,
    category: DeviceCategory,
    wireless: bool,
    protocol: VendorProtocol,
    note: &str,
) -> DeviceSpec {
    let capabilities = capabilities_for_protocol_and_category(protocol, category, wireless, name);
    let endpoints = endpoints_for_protocol(protocol);
    DeviceSpec {
        vid,
        vendor: vendor_name_for_vid(vid).to_owned(),
        protocol,
        pid,
        slug: slug.to_owned(),
        name: name.to_owned(),
        category,
        wireless,
        report_id: DEFAULT_REPORT_ID,
        reply_wait_us: 1_000,
        tx_ids: TransactionIds::uniform(0x00),
        dpi_storage: Storage::NoStore,
        endpoints,
        capabilities,
        notes: Some(note.to_owned()),
    }
}

/// Curated multi-vendor catalog covering mice, keyboards, headsets, microphones, cameras,
/// stream controllers, and gamepads across 25+ major hardware brands.
#[allow(clippy::too_many_lines)]
fn multi_vendor_specs() -> Vec<DeviceSpec> {
    use DeviceCategory::{
        Camera, Dock, Gamepad, Headset, Keyboard, Microphone, Mouse, StreamController,
    };
    use VendorProtocol::{
        AsusRog, CorsairCue, Elgato, GamepadHid, Glorious, HidPlusPlus, HyperX, QmkVia,
        SteelSeries, UsbAudioHid, UsbCameraHid, Wooting,
    };

    vec![
        // ── Logitech G Mice, Keyboards, Headsets & Webcams ──────────────────────────────
        universal_spec(
            0x046D,
            0xC094,
            "logitech-g-pro-x-superlight",
            "Logitech G PRO X SUPERLIGHT",
            Mouse,
            true,
            HidPlusPlus,
            "HID++ 2.0 Lightspeed wireless mouse",
        ),
        universal_spec(
            0x046D,
            0xC09B,
            "logitech-g-pro-x-superlight-2",
            "Logitech G PRO X SUPERLIGHT 2",
            Mouse,
            true,
            HidPlusPlus,
            "HID++ 2.0 8K/4K Lightspeed wireless mouse",
        ),
        universal_spec(
            0x046D,
            0xC08B,
            "logitech-g502-hero",
            "Logitech G502 HERO",
            Mouse,
            false,
            HidPlusPlus,
            "HID++ 2.0 wired gaming mouse",
        ),
        universal_spec(
            0x046D,
            0xC099,
            "logitech-g502-x-plus",
            "Logitech G502 X PLUS",
            Mouse,
            true,
            HidPlusPlus,
            "HID++ 2.0 Lightspeed RGB gaming mouse",
        ),
        universal_spec(
            0x046D,
            0xC095,
            "logitech-g502-x",
            "Logitech G502 X",
            Mouse,
            false,
            HidPlusPlus,
            "HID++ 2.0 wired Lightforce gaming mouse",
        ),
        universal_spec(
            0x046D,
            0xC53F,
            "logitech-g305-lightspeed",
            "Logitech G305 LIGHTSPEED",
            Mouse,
            true,
            HidPlusPlus,
            "HID++ 2.0 HERO wireless gaming mouse",
        ),
        universal_spec(
            0x046D,
            0xB034,
            "logitech-mx-master-3s",
            "Logitech MX Master 3S",
            Mouse,
            true,
            HidPlusPlus,
            "HID++ 2.0 MagSpeed productivity mouse",
        ),
        universal_spec(
            0x046D,
            0xC547,
            "logitech-lightspeed-receiver",
            "Logitech LIGHTSPEED Receiver",
            Dock,
            true,
            HidPlusPlus,
            "Logitech 2.4 GHz wireless USB receiver",
        ),
        universal_spec(
            0x046D,
            0xC548,
            "logitech-bolt-receiver",
            "Logitech Logi Bolt Receiver",
            Dock,
            true,
            HidPlusPlus,
            "Logitech Bolt wireless receiver",
        ),
        universal_spec(
            0x046D,
            0xC33F,
            "logitech-g815",
            "Logitech G815 LIGHTSYNC",
            Keyboard,
            false,
            HidPlusPlus,
            "Low-profile mechanical RGB keyboard",
        ),
        universal_spec(
            0x046D,
            0xC343,
            "logitech-g915-tkl",
            "Logitech G915 TKL LIGHTSPEED",
            Keyboard,
            true,
            HidPlusPlus,
            "Wireless low-profile TKL keyboard",
        ),
        universal_spec(
            0x046D,
            0x0AAA,
            "logitech-g-pro-x-headset",
            "Logitech G PRO X Headset",
            Headset,
            false,
            HidPlusPlus,
            "USB DAC gaming headset",
        ),
        universal_spec(
            0x046D,
            0x0ABA,
            "logitech-g-pro-x-wireless",
            "Logitech G PRO X Wireless",
            Headset,
            true,
            HidPlusPlus,
            "Lightspeed wireless gaming headset",
        ),
        universal_spec(
            0x046D,
            0x0AB5,
            "logitech-g733",
            "Logitech G733 LIGHTSPEED",
            Headset,
            true,
            HidPlusPlus,
            "Lightspeed RGB wireless headset",
        ),
        universal_spec(
            0x046D,
            0x082D,
            "logitech-c920",
            "Logitech HD Pro Webcam C920",
            Camera,
            false,
            UsbCameraHid,
            "1080p UVC webcam",
        ),
        universal_spec(
            0x046D,
            0x085C,
            "logitech-c922",
            "Logitech C922 Pro Stream Webcam",
            Camera,
            false,
            UsbCameraHid,
            "1080p/60fps streaming UVC webcam",
        ),
        universal_spec(
            0x046D,
            0x085E,
            "logitech-brio-4k",
            "Logitech BRIO 4K Pro Webcam",
            Camera,
            false,
            UsbCameraHid,
            "4K HDR UVC webcam",
        ),
        universal_spec(
            0x046D,
            0x0893,
            "logitech-streamcam",
            "Logitech StreamCam",
            Camera,
            false,
            UsbCameraHid,
            "USB-C 1080p60 UVC webcam",
        ),
        // ── Corsair Mice, Keyboards & Headsets ──────────────────────────────────────────
        universal_spec(
            0x1B1C,
            0x1B8B,
            "corsair-k70-rgb-pro",
            "Corsair K70 RGB PRO",
            Keyboard,
            false,
            CorsairCue,
            "8000 Hz AXON mechanical keyboard",
        ),
        universal_spec(
            0x1B1C,
            0x1B7C,
            "corsair-k100-rgb",
            "Corsair K100 RGB Optical",
            Keyboard,
            false,
            CorsairCue,
            "Flagship OPX mechanical keyboard",
        ),
        universal_spec(
            0x1B1C,
            0x1B80,
            "corsair-dark-core-rgb-pro",
            "Corsair DARK CORE RGB PRO",
            Mouse,
            true,
            CorsairCue,
            "Slipstream wireless gaming mouse",
        ),
        universal_spec(
            0x1B1C,
            0x1B96,
            "corsair-sabre-rgb-pro",
            "Corsair SABRE RGB PRO",
            Mouse,
            false,
            CorsairCue,
            "Ultralight 8000 Hz gaming mouse",
        ),
        universal_spec(
            0x1B1C,
            0x0A40,
            "corsair-virtuoso-rgb-wireless",
            "Corsair VIRTUOSO RGB Wireless",
            Headset,
            true,
            CorsairCue,
            "Hi-fi Slipstream wireless headset",
        ),
        universal_spec(
            0x1B1C,
            0x0A6B,
            "corsair-hs80-rgb-wireless",
            "Corsair HS80 RGB Wireless",
            Headset,
            true,
            CorsairCue,
            "Dolby Atmos wireless headset",
        ),
        // ── SteelSeries Mice, Keyboards & Headsets ──────────────────────────────────────
        universal_spec(
            0x1038,
            0x1610,
            "steelseries-apex-pro",
            "SteelSeries Apex Pro",
            Keyboard,
            false,
            SteelSeries,
            "OmniPoint adjustable actuation keyboard",
        ),
        universal_spec(
            0x1038,
            0x1628,
            "steelseries-apex-pro-tkl-2023",
            "SteelSeries Apex Pro TKL (2023)",
            Keyboard,
            false,
            SteelSeries,
            "OmniPoint 2.0 rapid trigger keyboard",
        ),
        universal_spec(
            0x1038,
            0x1838,
            "steelseries-aerox-3-wireless-dongle",
            "SteelSeries Aerox 3 Wireless (2.4 GHz)",
            Mouse,
            true,
            SteelSeries,
            "Quantum 2.0 2.4 GHz wireless dongle (0xFFC0)",
        ),
        universal_spec(
            0x1038,
            0x183A,
            "steelseries-aerox-3-wireless",
            "SteelSeries Aerox 3 Wireless (Wired)",
            Mouse,
            true,
            SteelSeries,
            "Ultralight Quantum 2.0 wireless mouse (USB-C)",
        ),
        universal_spec(
            0x1038,
            0x1854,
            "steelseries-aerox-5-wireless",
            "SteelSeries Aerox 5 Wireless",
            Mouse,
            true,
            SteelSeries,
            "Multi-genre wireless gaming mouse",
        ),
        universal_spec(
            0x1038,
            0x1858,
            "steelseries-aerox-9-wireless",
            "SteelSeries Aerox 9 Wireless",
            Mouse,
            true,
            SteelSeries,
            "18-button MMO Quantum 2.0 wireless mouse",
        ),
        universal_spec(
            0x1038,
            0x1872,
            "steelseries-rival-3-wireless-g2",
            "SteelSeries Rival 3 Wireless Gen 2",
            Mouse,
            true,
            SteelSeries,
            "Dual-wireless TrueMove Air gaming mouse",
        ),
        universal_spec(
            0x1038,
            0x12E0,
            "steelseries-arctis-nova-pro",
            "SteelSeries Arctis Nova Pro Wireless",
            Headset,
            true,
            SteelSeries,
            "Dual-wireless ANC gaming headset",
        ),
        universal_spec(
            0x1038,
            0x2202,
            "steelseries-arctis-nova-7",
            "SteelSeries Arctis Nova 7",
            Headset,
            true,
            SteelSeries,
            "Simultaneous 2.4 GHz + BT headset",
        ),
        // ── Wooting, Keychron, Glorious, HyperX, ASUS ROG ───────────────────────────────
        universal_spec(
            0x31E3,
            0x1310,
            "wooting-60he",
            "Wooting 60HE",
            Keyboard,
            false,
            Wooting,
            "Hall-effect rapid trigger analog keyboard",
        ),
        universal_spec(
            0x31E3,
            0x1312,
            "wooting-60he-plus",
            "Wooting 60HE+",
            Keyboard,
            false,
            Wooting,
            "Lekker Hall-effect 60% analog keyboard",
        ),
        universal_spec(
            0x31E3,
            0x1400,
            "wooting-80he",
            "Wooting 80HE",
            Keyboard,
            false,
            Wooting,
            "8K Hz Hall-effect analog keyboard",
        ),
        universal_spec(
            0x31E3,
            0x1220,
            "wooting-two-he",
            "Wooting Two HE",
            Keyboard,
            false,
            Wooting,
            "Full-size analog Hall-effect keyboard",
        ),
        universal_spec(
            0x3434,
            0x0101,
            "keychron-q1",
            "Keychron Q1 QMK/VIA",
            Keyboard,
            false,
            QmkVia,
            "CNC aluminum QMK/VIA custom keyboard",
        ),
        universal_spec(
            0x3434,
            0x0610,
            "keychron-q1-pro",
            "Keychron Q1 Pro",
            Keyboard,
            true,
            QmkVia,
            "Wireless QMK/VIA mechanical keyboard",
        ),
        universal_spec(
            0x3434,
            0x0311,
            "keychron-v1",
            "Keychron V1 QMK/VIA",
            Keyboard,
            false,
            QmkVia,
            "75% QMK/VIA mechanical keyboard",
        ),
        universal_spec(
            0x3434,
            0x0620,
            "keychron-q2-pro",
            "Keychron Q2 Pro QMK/VIA",
            Keyboard,
            true,
            QmkVia,
            "65% wireless CNC QMK/VIA keyboard",
        ),
        universal_spec(
            0x3434,
            0x0930,
            "keychron-q3-max",
            "Keychron Q3 Max QMK/VIA",
            Keyboard,
            true,
            QmkVia,
            "TKL 2.4 GHz QMK/VIA mechanical keyboard",
        ),
        universal_spec(
            0x3434,
            0x0220,
            "keychron-k2-pro",
            "Keychron K2 Pro QMK/VIA",
            Keyboard,
            true,
            QmkVia,
            "75% wireless QMK/VIA mechanical keyboard",
        ),
        universal_spec(
            0x359B,
            0x0011,
            "nuphy-air75-v2",
            "NuPhy Air75 V2 QMK/VIA",
            Keyboard,
            true,
            QmkVia,
            "Low-profile 75% QMK/VIA wireless keyboard",
        ),
        universal_spec(
            0x359B,
            0x0015,
            "nuphy-halo75-v2",
            "NuPhy Halo75 V2 QMK/VIA",
            Keyboard,
            true,
            QmkVia,
            "75% gasket-mount QMK/VIA wireless keyboard",
        ),
        universal_spec(
            0x04D9,
            0x0356,
            "ducky-one-3",
            "Ducky One 3 Mechanical",
            Keyboard,
            false,
            QmkVia,
            "Hot-swap RGB mechanical keyboard",
        ),
        universal_spec(
            0x258A,
            0x0036,
            "glorious-model-o",
            "Glorious Model O",
            Mouse,
            false,
            Glorious,
            "Ultralight honeycomb gaming mouse",
        ),
        universal_spec(
            0x320F,
            0x5044,
            "glorious-gmmk-pro",
            "Glorious GMMK Pro",
            Keyboard,
            false,
            Glorious,
            "75% gasket-mounted mechanical keyboard",
        ),
        universal_spec(
            0x03F0,
            0x0F8F,
            "hyperx-pulsefire-haste-2",
            "HyperX Pulsefire Haste 2",
            Mouse,
            false,
            HyperX,
            "8000 Hz ultralight gaming mouse",
        ),
        universal_spec(
            0x0951,
            0x16E5,
            "hyperx-alloy-origins",
            "HyperX Alloy Origins",
            Keyboard,
            false,
            HyperX,
            "Aluminum mechanical RGB keyboard",
        ),
        universal_spec(
            0x0951,
            0x16A4,
            "hyperx-cloud-ii",
            "HyperX Cloud II USB",
            Headset,
            false,
            HyperX,
            "7.1 USB audio control box headset",
        ),
        universal_spec(
            0x03F0,
            0x098D,
            "hyperx-cloud-iii",
            "HyperX Cloud III",
            Headset,
            false,
            HyperX,
            "DTS Headphone:X USB gaming headset",
        ),
        universal_spec(
            0x0951,
            0x16DF,
            "hyperx-quadcast",
            "HyperX QuadCast",
            Microphone,
            false,
            UsbAudioHid,
            "USB condenser gaming microphone",
        ),
        universal_spec(
            0x0951,
            0x171F,
            "hyperx-quadcast-s",
            "HyperX QuadCast S",
            Microphone,
            false,
            UsbAudioHid,
            "RGB USB condenser microphone",
        ),
        universal_spec(
            0x0951,
            0x170F,
            "hyperx-solocast",
            "HyperX SoloCast",
            Microphone,
            false,
            UsbAudioHid,
            "Compact tap-to-mute USB microphone",
        ),
        universal_spec(
            0x0B05,
            0x1A68,
            "asus-rog-harpe-ace",
            "ASUS ROG Harpe Ace Aim Lab",
            Mouse,
            true,
            AsusRog,
            "54g SpeedNova wireless esports mouse",
        ),
        universal_spec(
            0x0B05,
            0x1A83,
            "asus-rog-azoth",
            "ASUS ROG Azoth",
            Keyboard,
            true,
            AsusRog,
            "75% OLED wireless custom keyboard",
        ),
        // ── Microphones, Broadcast Audio & Streaming Gear ───────────────────────────────
        universal_spec(
            0x0FD9,
            0x0080,
            "elgato-stream-deck-mk2",
            "Elgato Stream Deck MK.2",
            StreamController,
            false,
            Elgato,
            "15-key LCD broadcast control surface",
        ),
        universal_spec(
            0x0FD9,
            0x006C,
            "elgato-stream-deck-xl",
            "Elgato Stream Deck XL",
            StreamController,
            false,
            Elgato,
            "32-key LCD broadcast control surface",
        ),
        universal_spec(
            0x0FD9,
            0x0084,
            "elgato-stream-deck-plus",
            "Elgato Stream Deck +",
            StreamController,
            false,
            Elgato,
            "LCD keys + rotary encoders + touch strip",
        ),
        universal_spec(
            0x0FD9,
            0x0070,
            "elgato-wave-3",
            "Elgato Wave:3",
            Microphone,
            false,
            Elgato,
            "96 kHz USB-C condenser microphone",
        ),
        universal_spec(
            0x0FD9,
            0x0078,
            "elgato-facecam",
            "Elgato Facecam",
            Camera,
            false,
            Elgato,
            "1080p60 uncompressed UVC camera",
        ),
        universal_spec(
            0xB58E,
            0x9E84,
            "blue-yeti",
            "Blue Yeti USB Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Tri-capsule USB condenser microphone",
        ),
        universal_spec(
            0x046D,
            0x0AAF,
            "blue-yeti-x",
            "Blue Yeti X",
            Microphone,
            false,
            UsbAudioHid,
            "Four-capsule USB condenser microphone",
        ),
        universal_spec(
            0x14ED,
            0x1012,
            "shure-mv7",
            "Shure MV7 USB/XLR Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Hybrid dynamic podcast microphone",
        ),
        universal_spec(
            0x19F7,
            0x0003,
            "rode-nt-usb",
            "RØDE NT-USB",
            Microphone,
            false,
            UsbAudioHid,
            "Studio-grade USB condenser microphone",
        ),
        universal_spec(
            0x19F7,
            0x0037,
            "rode-podmic-usb",
            "RØDE PodMic USB",
            Microphone,
            false,
            UsbAudioHid,
            "Dynamic broadcast USB/XLR microphone",
        ),
        universal_spec(
            0x0909,
            0x001C,
            "audio-technica-at2020usb-plus",
            "Audio-Technica AT2020USB+",
            Microphone,
            false,
            UsbAudioHid,
            "Cardioid USB condenser microphone",
        ),
        universal_spec(
            0x1235,
            0x8211,
            "focusrite-scarlett-solo-3rd",
            "Focusrite Scarlett Solo (3rd Gen)",
            Microphone,
            false,
            UsbAudioHid,
            "USB-C audio interface",
        ),
        universal_spec(
            0x1235,
            0x8210,
            "focusrite-scarlett-2i2-3rd",
            "Focusrite Scarlett 2i2 (3rd Gen)",
            Microphone,
            false,
            UsbAudioHid,
            "2-in/2-out USB-C audio interface",
        ),
        universal_spec(
            0x3142,
            0x0001,
            "fifine-usb-microphone",
            "Fifine USB Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Plug-and-play USB broadcast microphone",
        ),
        universal_spec(
            0x1220,
            0x8FE0,
            "tc-helicon-goxlr",
            "TC-Helicon GoXLR",
            Microphone,
            false,
            UsbAudioHid,
            "4-channel motorized broadcast mixer",
        ),
        universal_spec(
            0x2E1A,
            0x4C01,
            "insta360-link",
            "Insta360 Link 4K PTZ Webcam",
            Camera,
            false,
            UsbCameraHid,
            "AI-tracking 4K gimbal UVC webcam",
        ),
        universal_spec(
            0x3564,
            0xFEF8,
            "obsbot-tiny-2",
            "OBSBOT Tiny 2 4K PTZ Webcam",
            Camera,
            false,
            UsbCameraHid,
            "AI-tracking 4K UVC webcam",
        ),
        // ── Gamepads & Controllers ──────────────────────────────────────────────────────
        universal_spec(
            0x054C,
            0x0CE6,
            "sony-dualsense",
            "Sony DualSense Wireless Controller",
            Gamepad,
            true,
            GamepadHid,
            "PS5 haptic USB/BT controller",
        ),
        universal_spec(
            0x054C,
            0x0DF2,
            "sony-dualsense-edge",
            "Sony DualSense Edge",
            Gamepad,
            true,
            GamepadHid,
            "Pro modular PS5 controller",
        ),
        universal_spec(
            0x054C,
            0x09CC,
            "sony-dualshock-4",
            "Sony DualShock 4 (v2)",
            Gamepad,
            true,
            GamepadHid,
            "PS4 USB/BT controller",
        ),
        universal_spec(
            0x045E,
            0x0B12,
            "xbox-series-controller",
            "Xbox Series X|S Controller",
            Gamepad,
            true,
            GamepadHid,
            "USB-C / Xbox Wireless controller",
        ),
        universal_spec(
            0x045E,
            0x0B00,
            "xbox-elite-series-2",
            "Xbox Elite Wireless Controller Series 2",
            Gamepad,
            true,
            GamepadHid,
            "Pro paddle controller",
        ),
        universal_spec(
            0x057E,
            0x2009,
            "nintendo-switch-pro",
            "Nintendo Switch Pro Controller",
            Gamepad,
            true,
            GamepadHid,
            "USB/BT Pro controller",
        ),
        universal_spec(
            0x28DE,
            0x1205,
            "valve-steam-deck",
            "Valve Steam Deck Controller",
            Gamepad,
            false,
            GamepadHid,
            "Integrated HID gamepad",
        ),
        universal_spec(
            0x2DC8,
            0x3106,
            "8bitdo-ultimate",
            "8BitDo Ultimate Controller",
            Gamepad,
            true,
            GamepadHid,
            "Hall-effect 2.4 GHz / BT gamepad",
        ),
        // ── v2.3.0 Expanded Multi-Vendor Catalog (2025–2026 Peripherals) ────────────────
        universal_spec(
            0x046D,
            0xC09E,
            "logitech-g-pro-x-superlight-2-dex",
            "Logitech G PRO X SUPERLIGHT 2 DEX",
            Mouse,
            true,
            HidPlusPlus,
            "HID++ 2.0 8K Hz ergonomic LIGHTSPEED wireless mouse",
        ),
        universal_spec(
            0x046D,
            0xC351,
            "logitech-g515-lightspeed",
            "Logitech G515 LIGHTSPEED TKL",
            Keyboard,
            true,
            HidPlusPlus,
            "HID++ 2.0 low-profile wireless mechanical keyboard",
        ),
        universal_spec(
            0x046D,
            0xC354,
            "logitech-g915-x-lightspeed",
            "Logitech G915 X LIGHTSPEED",
            Keyboard,
            true,
            HidPlusPlus,
            "HID++ 2.0 flagship low-profile RGB wireless keyboard",
        ),
        universal_spec(
            0x046D,
            0xC52B,
            "logitech-unifying-receiver",
            "Logitech Unifying Receiver",
            Dock,
            true,
            HidPlusPlus,
            "Multi-device HID++ 2.0 wireless USB receiver (slots 1–6)",
        ),
        universal_spec(
            0x0FD9,
            0x0060,
            "elgato-stream-deck-original",
            "Elgato Stream Deck (Original 2017)",
            StreamController,
            false,
            Elgato,
            "15-key Gen 1 LCD broadcast control surface",
        ),
        universal_spec(
            0x0FD9,
            0x0063,
            "elgato-stream-deck-mini",
            "Elgato Stream Deck Mini",
            StreamController,
            false,
            Elgato,
            "6-key Gen 1 compact LCD control surface",
        ),
        universal_spec(
            0x0FD9,
            0x006D,
            "elgato-stream-deck-2019",
            "Elgato Stream Deck (2019 Rev 2)",
            StreamController,
            false,
            Elgato,
            "15-key Gen 2 LCD broadcast control surface",
        ),
        universal_spec(
            0x0FD9,
            0x008F,
            "elgato-stream-deck-xl-v2",
            "Elgato Stream Deck XL (V2)",
            StreamController,
            false,
            Elgato,
            "32-key Gen 2 LCD broadcast control surface",
        ),
        universal_spec(
            0x0FD9,
            0x0090,
            "elgato-stream-deck-mini-v2",
            "Elgato Stream Deck Mini (V2)",
            StreamController,
            false,
            Elgato,
            "6-key Gen 2 compact LCD control surface",
        ),
        universal_spec(
            0x0FD9,
            0x009A,
            "elgato-stream-deck-neo",
            "Elgato Stream Deck Neo",
            StreamController,
            false,
            Elgato,
            "8-key LCD + infobar control surface",
        ),
        universal_spec(
            0x0FD9,
            0x00A5,
            "elgato-stream-deck-mk2-scissor",
            "Elgato Stream Deck MK.2 (Scissor Keys)",
            StreamController,
            false,
            Elgato,
            "15-key scissor-switch LCD control surface",
        ),
        universal_spec(
            0x054C,
            0x05C4,
            "sony-dualshock-4-v1",
            "Sony DualShock 4 (v1)",
            Gamepad,
            true,
            GamepadHid,
            "PS4 USB/BT controller with RGB lightbar",
        ),
        universal_spec(
            0x1B1C,
            0x1B7F,
            "corsair-dark-core-rgb-pro-se-dongle",
            "Corsair DARK CORE RGB PRO SE (SLIPSTREAM)",
            Mouse,
            true,
            CorsairCue,
            "Corsair Bragi SLIPSTREAM wireless mouse",
        ),
        universal_spec(
            0x1B1C,
            0x1BD5,
            "corsair-m75-air-wireless",
            "Corsair M75 AIR Wireless",
            Mouse,
            true,
            CorsairCue,
            "Corsair Bragi ultralight 60 g wireless mouse",
        ),
        universal_spec(
            0x1B1C,
            0x1BB2,
            "corsair-darkstar-wireless",
            "Corsair DARKSTAR Wireless",
            Mouse,
            true,
            CorsairCue,
            "Corsair Bragi MMO RGB wireless mouse",
        ),
        universal_spec(
            0x1B1C,
            0x1BE3,
            "corsair-scimitar-elite-wireless",
            "Corsair SCIMITAR ELITE Wireless",
            Mouse,
            true,
            CorsairCue,
            "Corsair Bragi 16-button MMO wireless mouse",
        ),
        universal_spec(
            0x1B1C,
            0x1BC3,
            "corsair-k70-max",
            "Corsair K70 MAX RGB Magnetic-Mechanical",
            Keyboard,
            false,
            CorsairCue,
            "Corsair Bragi Hall-effect 8K Hz gaming keyboard",
        ),
        universal_spec(
            0x1B1C,
            0x0A97,
            "corsair-hs80-max-wireless",
            "Corsair HS80 MAX Wireless",
            Headset,
            true,
            CorsairCue,
            "Corsair Bragi SLIPSTREAM wireless headset",
        ),
        universal_spec(
            0x1038,
            0x1642,
            "steelseries-apex-pro-gen3",
            "SteelSeries Apex Pro Gen 3",
            Keyboard,
            false,
            SteelSeries,
            "OmniPoint 3.0 Hall-effect RGB gaming keyboard",
        ),
        universal_spec(
            0x1038,
            0x2232,
            "steelseries-arctis-nova-5-wireless",
            "SteelSeries Arctis Nova 5 Wireless",
            Headset,
            true,
            SteelSeries,
            "2.4 GHz + Bluetooth wireless gaming headset",
        ),
        universal_spec(
            0x31E3,
            0x1402,
            "wooting-80he-tenz",
            "Wooting 80HE (PCR / Zinc)",
            Keyboard,
            false,
            Wooting,
            "8K Hz Hall-effect analog rapid-trigger keyboard",
        ),
        universal_spec(
            0x3434,
            0x0B10,
            "keychron-q1-he",
            "Keychron Q1 HE QMK/VIA",
            Keyboard,
            true,
            QmkVia,
            "QMK/VIA wireless Hall-effect magnetic keyboard",
        ),
        universal_spec(
            0x3434,
            0x0B20,
            "keychron-k2-he",
            "Keychron K2 HE QMK/VIA",
            Keyboard,
            true,
            QmkVia,
            "QMK/VIA 75% Hall-effect wireless keyboard",
        ),
        universal_spec(
            0x362D,
            0x0101,
            "lemokey-p1-pro",
            "Lemokey P1 Pro QMK/VIA",
            Keyboard,
            true,
            QmkVia,
            "QMK/VIA 75% aluminum wireless mechanical keyboard",
        ),
        universal_spec(
            0x3151,
            0x4015,
            "monsgeek-m1w-qmk",
            "MonsGeek M1W V3 QMK/VIA",
            Keyboard,
            true,
            QmkVia,
            "QMK/VIA 75% aluminum wireless mechanical keyboard",
        ),
        universal_spec(
            0x3367,
            0x1953,
            "endgame-gear-op1-8k",
            "Endgame Gear OP1 8k",
            Mouse,
            false,
            VendorProtocol::GenericHid,
            "8000 Hz wired competitive gaming mouse",
        ),
        // ── v2.4.0 Broadcast Microphones & Studio Audio Interfaces ────────────────────────
        universal_spec(
            0x14ED,
            0x1019,
            "shure-mv7-plus",
            "Shure MV7+ Podcast Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Shure MOTIV binary HID DSP (gain, mute, auto-level, denoiser, popper stopper, HPF, EQ)",
        ),
        universal_spec(
            0x14ED,
            0x101A,
            "shure-mv6",
            "Shure MV6 USB Gaming Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Shure MOTIV binary HID DSP gaming dynamic microphone",
        ),
        universal_spec(
            0x14ED,
            0x1011,
            "shure-mv88-plus",
            "Shure MV88+ Stereo USB Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Shure MOTIV stereo condenser USB microphone",
        ),
        universal_spec(
            0x14ED,
            0x1016,
            "shure-mvx2u",
            "Shure MVX2U XLR-to-USB Interface",
            Microphone,
            false,
            UsbAudioHid,
            "Shure MOTIV single-channel XLR interface with onboard DSP",
        ),
        universal_spec(
            0x14ED,
            0x1009,
            "shure-mvi",
            "Shure MVi Digital Audio Interface",
            Microphone,
            false,
            UsbAudioHid,
            "Shure MOTIV portable XLR/instrument USB interface",
        ),
        universal_spec(
            0x03F0,
            0x0F8B,
            "hyperx-quadcast-s-hp",
            "HyperX QuadCast S (HP Rev)",
            Microphone,
            false,
            HyperX,
            "Dual-zone RGB USB condenser microphone (0xFF90 HID RGB)",
        ),
        universal_spec(
            0x03F0,
            0x028C,
            "hyperx-quadcast-s-rgb",
            "HyperX QuadCast S RGB",
            Microphone,
            false,
            HyperX,
            "Dual-zone RGB USB condenser microphone (0xFF90 HID RGB)",
        ),
        universal_spec(
            0x03F0,
            0x098C,
            "hyperx-quadcast-s-rev3",
            "HyperX QuadCast S (Rev 3)",
            Microphone,
            false,
            HyperX,
            "Dual-zone RGB USB condenser microphone (0xFF90 HID RGB)",
        ),
        universal_spec(
            0x03F0,
            0x048C,
            "hyperx-duocast",
            "HyperX DuoCast RGB Microphone",
            Microphone,
            false,
            HyperX,
            "Compact RGB USB condenser microphone (0xFF90 HID RGB)",
        ),
        universal_spec(
            0x03F0,
            0x068C,
            "hyperx-quadcast-2-s",
            "HyperX QuadCast 2 S RGB Microphone",
            Microphone,
            false,
            HyperX,
            "32-bit/192 kHz RGB USB condenser microphone",
        ),
        universal_spec(
            0x19F7,
            0x0015,
            "rode-nt-usb-mini",
            "Rode NT-USB Mini",
            Microphone,
            false,
            UsbAudioHid,
            "Compact studio USB-C condenser microphone",
        ),
        universal_spec(
            0x19F7,
            0x0049,
            "rode-xdm-100",
            "Rode XDM-100 Dynamic USB Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Broadcast dynamic USB-C microphone with Revolution preamp",
        ),
        universal_spec(
            0x19F7,
            0x0052,
            "rode-rodecaster-duo",
            "Rode RODECaster Duo",
            Microphone,
            false,
            UsbAudioHid,
            "Dual-USB broadcast production console",
        ),
        universal_spec(
            0x0FD9,
            0x006E,
            "elgato-wave-1",
            "Elgato Wave:1",
            Microphone,
            false,
            Elgato,
            "USB-C condenser microphone with Clipguard",
        ),
        universal_spec(
            0x0FD9,
            0x007A,
            "elgato-wave-xlr",
            "Elgato Wave XLR",
            Microphone,
            false,
            Elgato,
            "75 dB low-noise XLR-to-USB-C interface",
        ),
        universal_spec(
            0x0FD9,
            0x009B,
            "elgato-wave-neo",
            "Elgato Wave Neo",
            Microphone,
            false,
            Elgato,
            "Plug-and-play USB-C condenser microphone",
        ),
        universal_spec(
            0x046D,
            0x0AD8,
            "logitech-yeti-gx",
            "Logitech G Yeti GX RGB Microphone",
            Microphone,
            false,
            HidPlusPlus,
            "Dynamic supercardioid RGB USB broadcast microphone",
        ),
        universal_spec(
            0x046D,
            0x0AD9,
            "logitech-yeti-orb",
            "Logitech G Yeti Orb RGB Microphone",
            Microphone,
            false,
            HidPlusPlus,
            "Compact LIGHTSYNC RGB USB condenser microphone",
        ),
        universal_spec(
            0xB58E,
            0x9E85,
            "blue-yeti-nano",
            "Blue Yeti Nano",
            Microphone,
            false,
            UsbAudioHid,
            "Compact 24-bit USB condenser microphone",
        ),
        universal_spec(
            0x17A0,
            0x0305,
            "samson-q2u",
            "Samson Q2U USB/XLR Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Dynamic handheld USB/XLR broadcast microphone",
        ),
        universal_spec(
            0x17A0,
            0x030C,
            "samson-q9u",
            "Samson Q9U Broadcast Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "24-bit/96 kHz dynamic USB-C/XLR broadcast microphone",
        ),
        universal_spec(
            0x3142,
            0x0024,
            "fifine-am8",
            "Fifine AM8 RGB Dynamic USB/XLR Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Dynamic USB-C/XLR gaming & podcast microphone",
        ),
        universal_spec(
            0x3142,
            0x0022,
            "fifine-k688",
            "Fifine K688 Dynamic USB/XLR Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Studio dynamic USB-C/XLR broadcast microphone",
        ),
        universal_spec(
            0x352F,
            0x0104,
            "maono-pd200x",
            "Maono PD200X USB/XLR Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Dynamic RGB USB-C/XLR podcast microphone",
        ),
        universal_spec(
            0x1235,
            0x8218,
            "focusrite-scarlett-2i2-4th",
            "Focusrite Scarlett 2i2 (4th Gen)",
            Microphone,
            false,
            UsbAudioHid,
            "4th Gen 2-in/2-out USB-C studio audio interface",
        ),
        universal_spec(
            0x1038,
            0x12E0,
            "steelseries-alias",
            "SteelSeries Alias USB Microphone",
            Microphone,
            false,
            SteelSeries,
            "Large-capsule RGB USB broadcast microphone",
        ),
        universal_spec(
            0x1395,
            0x0115,
            "sennheiser-profile-usb",
            "Sennheiser Profile USB Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Cardioid USB-C studio condenser microphone",
        ),
        universal_spec(
            0x33AE,
            0x0001,
            "beacn-mic",
            "BEACN Mic",
            Microphone,
            false,
            UsbAudioHid,
            "Dynamic USB-C broadcast microphone with onboard DSP",
        ),
        universal_spec(
            0x1E71,
            0x2015,
            "nzxt-capsule",
            "NZXT Capsule USB Microphone",
            Microphone,
            false,
            UsbAudioHid,
            "Cardioid USB-C streaming condenser microphone",
        ),
        universal_spec(
            0x2708,
            0x0009,
            "audient-id4-mkii",
            "Audient iD4 MKII",
            Microphone,
            false,
            UsbAudioHid,
            "Class-A console preamp USB-C audio interface",
        ),
        universal_spec(
            0x2B5A,
            0x0202,
            "ua-volt-2",
            "Universal Audio Volt 2",
            Microphone,
            false,
            UsbAudioHid,
            "Vintage preamp 2-in/2-out USB-C audio interface",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_catalog_has_over_100_devices_with_unique_slugs() {
        let reg = DeviceRegistry::builtin();
        assert!(
            reg.len() >= 100,
            "expected >=100 devices, got {}",
            reg.len()
        );

        let mut slugs = std::collections::HashSet::new();
        for spec in reg.all() {
            assert!(
                slugs.insert(spec.slug.as_str()),
                "duplicate device slug: {}",
                spec.slug
            );
        }
    }

    #[test]
    fn known_quirks_are_preserved() {
        let reg = DeviceRegistry::builtin();
        let basilisk = reg.get_by_pid(0x00AA).expect("Basilisk V3 Pro");
        assert!(basilisk.capabilities.scroll_wheel);
        assert_eq!(
            basilisk.tx_ids.for_group(crate::CommandGroup::Default),
            0x1F
        );
        assert_eq!(basilisk.tx_ids.for_group(crate::CommandGroup::Power), 0xFF);

        let leviathan = reg.get_by_pid(0x0532).expect("Leviathan V2");
        assert_eq!(leviathan.report_id, 0x07);

        let viper_v3 = reg.get_by_pid(0x00C1).expect("Viper V3 Pro Wireless");
        assert_eq!(viper_v3.capabilities.polling, PollingProtocol::HyperPolling);
        assert_eq!(viper_v3.capabilities.max_dpi, 35_000);
    }

    #[test]
    fn toml_overlay_overrides_existing_or_adds_new_device() {
        let dir = tempfile::tempdir().expect("tempdir");
        let toml_path = dir.path().join("custom-mouse.toml");
        fs::write(
            &toml_path,
            r#"
pid = 0x00FF
slug = "razer-custom-prototype"
name = "Razer Prototype Mouse"
category = "mouse"
wireless = true
report_id = 0
reply_wait_us = 15000

[tx_ids]
default = 0x1F

[capabilities]
dpi = true
dpi_stages = true
max_dpi = 40000
polling = "hyper_polling"
battery = true
"#,
        )
        .expect("write toml");

        let mut reg = DeviceRegistry::builtin();
        let count = reg.load_overlay_dir(dir.path()).expect("load overlay");
        assert_eq!(count, 1);
        let custom = reg.get_by_pid(0x00FF).expect("custom device");
        assert_eq!(custom.slug, "razer-custom-prototype");
        assert_eq!(custom.capabilities.max_dpi, 40_000);
    }
}
