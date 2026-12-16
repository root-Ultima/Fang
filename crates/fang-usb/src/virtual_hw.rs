//! Wire-accurate in-memory virtual Razer HID bus for testing and `--virtual` demo mode.
//!
//! Each virtual peripheral validates incoming 90-byte [`RazerReport`] frames and XOR CRCs,
//! mutates simulated firmware state, and returns authentic 90-byte replies with status `0x02`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fang_hw::{DeviceRegistry, DeviceSpec};
use fang_wire::{
    DeviceMode, DongleLedMode, DpiStages, DpiValue, FirmwareVersion, HID_BUFFER_LEN, KeyFunction,
    KeyLayer, KeyMapping, LightingEffect, PollingRate, RAZER_VID, RazerReport, ReportStatus, Rgb,
    ScrollMode, Storage, commands,
};

use crate::error::{HidError, Result};
use crate::transport::{DiscoveredDevice, HidDeviceHandle, HidTransport};

/// Mutable simulated firmware state for one virtual Razer peripheral.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct VirtualFirmwareState {
    /// Device catalog specification.
    pub spec: DeviceSpec,
    /// Simulated firmware version.
    pub firmware: FirmwareVersion,
    /// Simulated 22-char serial number.
    pub serial: String,
    /// Active operating mode (`Normal` / `Driver`).
    pub device_mode: DeviceMode,
    /// Active DPI X/Y.
    pub dpi: DpiValue,
    /// Onboard DPI stages.
    pub dpi_stages: DpiStages,
    /// Active USB polling rate.
    pub polling_rate: PollingRate,
    /// Raw battery level (`0..=255`).
    pub battery_raw: u8,
    /// Charging state.
    pub charging: bool,
    /// Idle power-save timer in seconds (`60..=900`).
    pub idle_seconds: u16,
    /// Low-battery warning threshold (`0x0C..=0x3F`).
    pub low_battery_raw: u8,
    /// Global lighting brightness (`0..=255`).
    pub brightness: u8,
    /// Last applied lighting effect.
    pub effect: LightingEffect,
    /// Basilisk scroll wheel mode.
    pub scroll_mode: ScrollMode,
    /// Scroll acceleration enabled.
    pub scroll_acceleration: bool,
    /// Smart-Reel auto-clutch enabled.
    pub smart_reel: bool,
    /// Fn primary toggle.
    pub fn_toggle: bool,
    /// Dongle LED indicator mode.
    pub dongle_led_mode: DongleLedMode,
    /// Onboard key/button mappings keyed by `(profile, key_id, layer_byte)`.
    pub keymaps: BTreeMap<(u8, u8, u8), KeyMapping>,
    /// Queued 90-byte response ready for the next `GET_FEATURE_REPORT`.
    pub last_response: Option<[u8; 90]>,
}

impl VirtualFirmwareState {
    /// Process a host `SET_FEATURE_REPORT` 90-byte payload and stage the firmware reply.
    #[allow(clippy::too_many_lines)]
    fn handle_request(&mut self, req: &RazerReport) -> RazerReport {
        let mut resp = req.clone();
        resp.status = ReportStatus::Successful;

        match (req.command_class, req.command_id) {
            // 00/81 Get firmware version
            (0x00, 0x81) => {
                resp.arguments[0] = self.firmware.major;
                resp.arguments[1] = self.firmware.minor;
            }
            // 00/82 Get serial
            (0x00, 0x82) => {
                let bytes = self.serial.as_bytes();
                let len = bytes.len().min(22);
                resp.arguments[..len].copy_from_slice(&bytes[..len]);
            }
            // 00/84 Get device mode
            (0x00, 0x84) => {
                resp.arguments[0] = self.device_mode.to_byte();
                resp.arguments[1] = 0x00;
            }
            // 00/04 Set device mode
            (0x00, 0x04) => {
                self.device_mode = DeviceMode::from_byte(req.arguments[0]);
            }
            // 00/86 Get keyboard info (US ANSI, Black)
            (0x00, 0x86) => {
                resp.arguments[0] = 0x01;
                resp.arguments[1] = 0x00;
            }
            // 00/85 Get classic polling rate
            (0x00, 0x85) => {
                resp.arguments[0] = self.polling_rate.to_classic_byte().unwrap_or(0x01);
            }
            // 00/05 Set classic polling rate
            (0x00, 0x05) => {
                if let Ok(rate) = PollingRate::from_classic_byte(req.arguments[0]) {
                    self.polling_rate = rate;
                } else {
                    resp.status = ReportStatus::Failure;
                }
            }
            // 00/C0 Get HyperPolling v2 rate
            (0x00, 0xC0) => {
                resp.arguments[1] = self.polling_rate.to_hyperpolling_byte();
            }
            // 00/40 Set HyperPolling v2 rate
            (0x00, 0x40) => {
                if let Ok(rate) = PollingRate::from_hyperpolling_byte(req.arguments[1]) {
                    self.polling_rate = rate;
                } else {
                    resp.status = ReportStatus::Failure;
                }
            }
            // 04/85 Get DPI X/Y
            (0x04, 0x85) => {
                let xb = self.dpi.x.to_be_bytes();
                let yb = self.dpi.y.to_be_bytes();
                resp.arguments[1] = xb[0];
                resp.arguments[2] = xb[1];
                resp.arguments[3] = yb[0];
                resp.arguments[4] = yb[1];
            }
            // 04/05 Set DPI X/Y
            (0x04, 0x05) => {
                let dpi = commands::decode_dpi_xy(req);
                let max = self.spec.capabilities.max_dpi.max(1600);
                self.dpi = dpi.clamp(100, max);
            }
            // 04/86 Get DPI stages
            (0x04, 0x86) => {
                if let Ok(encoded) = commands::set_dpi_stages(Storage::VarStore, &self.dpi_stages) {
                    resp.arguments = encoded.arguments;
                }
            }
            // 04/06 Set DPI stages
            (0x04, 0x06) => {
                let parsed = commands::decode_dpi_stages(req);
                if parsed.stages.is_empty() {
                    resp.status = ReportStatus::Failure;
                } else {
                    let active_idx = usize::from(parsed.active_stage.saturating_sub(1))
                        .min(parsed.stages.len() - 1);
                    self.dpi = parsed.stages[active_idx];
                    self.dpi_stages = parsed;
                }
            }
            // 07/80 Get battery level
            (0x07, 0x80) => {
                resp.arguments[1] = self.battery_raw;
            }
            // 07/84 Get charging status
            (0x07, 0x84) => {
                resp.arguments[1] = u8::from(self.charging);
            }
            // 07/83 Get idle timer
            (0x07, 0x83) => {
                let b = self.idle_seconds.to_be_bytes();
                resp.arguments[0] = b[0];
                resp.arguments[1] = b[1];
            }
            // 07/03 Set idle timer
            (0x07, 0x03) => {
                self.idle_seconds = commands::decode_idle_time(req).clamp(60, 900);
            }
            // 07/81 Get low-battery threshold
            (0x07, 0x81) => {
                resp.arguments[0] = self.low_battery_raw;
            }
            // 07/01 Set low-battery threshold
            (0x07, 0x01) => {
                self.low_battery_raw = req.arguments[0].clamp(0x0C, 0x3F);
            }
            // 07/90 Get dongle LED mode
            (0x07, 0x90) => {
                resp.arguments[0] = self.dongle_led_mode.to_byte();
            }
            // 07/10 Set dongle LED mode
            (0x07, 0x10) => {
                self.dongle_led_mode = DongleLedMode::from_byte(req.arguments[0]);
            }
            // 0F/84 or 03/83 Get brightness
            (0x0F, 0x84) | (0x03, 0x83) => {
                resp.arguments[2] = self.brightness;
            }
            // 0F/04 or 03/03 Set brightness
            (0x0F, 0x04) | (0x03, 0x03) => {
                self.brightness = req.arguments[2];
            }
            // 0F/02 Extended matrix effect
            (0x0F, 0x02) => {
                self.effect = match req.arguments[2] {
                    0x00 => LightingEffect::Off,
                    0x01 => LightingEffect::Static {
                        color: Rgb::new(req.arguments[6], req.arguments[7], req.arguments[8]),
                    },
                    0x02 => match req.arguments[3] {
                        0x01 => LightingEffect::BreathingSingle {
                            color: Rgb::new(req.arguments[6], req.arguments[7], req.arguments[8]),
                        },
                        0x02 => LightingEffect::BreathingDual {
                            primary: Rgb::new(req.arguments[6], req.arguments[7], req.arguments[8]),
                            secondary: Rgb::new(
                                req.arguments[9],
                                req.arguments[10],
                                req.arguments[11],
                            ),
                        },
                        _ => LightingEffect::BreathingRandom,
                    },
                    0x03 => LightingEffect::Spectrum,
                    0x04 => LightingEffect::Wave {
                        direction: if req.arguments[3] == 0x02 {
                            fang_wire::WaveDirection::Left
                        } else {
                            fang_wire::WaveDirection::Right
                        },
                        speed: req.arguments[4].max(1),
                    },
                    0x05 => LightingEffect::Reactive {
                        speed: req.arguments[4].clamp(1, 4),
                        color: Rgb::new(req.arguments[6], req.arguments[7], req.arguments[8]),
                    },
                    0x07 => LightingEffect::StarlightRandom {
                        speed: req.arguments[4].clamp(1, 3),
                    },
                    0x08 => LightingEffect::CustomFrame,
                    0x0A => LightingEffect::Wheel {
                        direction: if req.arguments[3] == 0x02 {
                            fang_wire::WaveDirection::Left
                        } else {
                            fang_wire::WaveDirection::Right
                        },
                        speed: req.arguments[4].max(1),
                    },
                    _ => self.effect.clone(),
                };
            }
            // 0F/03 Custom frame row, 03/0A, 03/0D, 03/00, 03/01
            (0x0F, 0x03) | (0x03, 0x0A | 0x0D | 0x00 | 0x01) => {}
            // 02/94 Get scroll mode
            (0x02, 0x94) => {
                resp.arguments[1] = self.scroll_mode.to_byte();
            }
            // 02/14 Set scroll mode
            (0x02, 0x14) => {
                self.scroll_mode = ScrollMode::from_byte(req.arguments[1]);
            }
            // 02/96 Get scroll accel
            (0x02, 0x96) => {
                resp.arguments[1] = u8::from(self.scroll_acceleration);
            }
            // 02/16 Set scroll accel
            (0x02, 0x16) => {
                self.scroll_acceleration = req.arguments[1] != 0;
            }
            // 02/97 Get smart reel
            (0x02, 0x97) => {
                resp.arguments[1] = u8::from(self.smart_reel);
            }
            // 02/17 Set smart reel
            (0x02, 0x17) => {
                self.smart_reel = req.arguments[1] != 0;
            }
            // 02/06 Fn toggle
            (0x02, 0x06) => {
                self.fn_toggle = req.arguments[1] != 0;
            }
            // 02/8D or 02/8C Get key mapping
            (0x02, 0x8D | 0x8C) => {
                let key = (req.arguments[0], req.arguments[1], req.arguments[2]);
                if let Some(mapping) = self.keymaps.get(&key) {
                    let (fn_id, data) = mapping.function.to_wire();
                    resp.arguments[3] = fn_id;
                    resp.arguments[4] = u8::try_from(data.len()).unwrap_or(0);
                    for (i, &b) in data.iter().enumerate() {
                        resp.arguments[5 + i] = b;
                    }
                } else {
                    resp.arguments[3] = 0;
                    resp.arguments[4] = 0;
                }
            }
            // 02/0D or 02/0C Set key mapping
            (0x02, 0x0D | 0x0C) => {
                let mapping = commands::decode_key_mapping(req);
                let key = (mapping.profile, mapping.key_id, mapping.layer.to_byte());
                self.keymaps.insert(key, mapping);
            }
            _ => {
                resp.status = ReportStatus::NotSupported;
            }
        }

        resp.finalize();
        resp
    }
}

struct VirtualHandle {
    state: Arc<Mutex<VirtualFirmwareState>>,
}

impl HidDeviceHandle for VirtualHandle {
    fn send_feature_report(&self, data: &[u8]) -> Result<()> {
        let req = RazerReport::from_hid_buffer(data)?;
        req.verify_crc()?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| HidError::Io("virtual device lock poisoned".to_owned()))?;
        let resp = guard.handle_request(&req);
        guard.last_response = Some(resp.to_bytes());
        Ok(())
    }

    fn get_feature_report(&self, buf: &mut [u8]) -> Result<usize> {
        let guard = self
            .state
            .lock()
            .map_err(|_| HidError::Io("virtual device lock poisoned".to_owned()))?;
        let resp = guard
            .last_response
            .ok_or_else(|| HidError::Io("no pending virtual response".to_owned()))?;
        if buf.len() >= HID_BUFFER_LEN {
            buf[1..HID_BUFFER_LEN].copy_from_slice(&resp);
            Ok(HID_BUFFER_LEN)
        } else if buf.len() >= 90 {
            buf[..90].copy_from_slice(&resp);
            Ok(90)
        } else {
            Err(HidError::Io(format!(
                "receive buffer too small: {}",
                buf.len()
            )))
        }
    }
}

/// Simulated desktop desk of 4 Razer peripherals for deterministic tests and `--virtual` demo mode.
#[derive(Debug, Clone)]
pub struct VirtualTransport {
    devices: Arc<Mutex<BTreeMap<String, Arc<Mutex<VirtualFirmwareState>>>>>,
}

impl VirtualTransport {
    /// Construct a default virtual Razer desk (Viper V3 Pro, BlackWidow V4 Pro 75%, Basilisk V3 Pro, Firefly V2 Pro).
    #[allow(clippy::too_many_lines)]
    pub fn demo_desk(registry: &DeviceRegistry) -> Self {
        let mut map = BTreeMap::new();

        // 1. Razer Viper V3 Pro Wireless (8KHz HyperPolling esports flagship)
        if let Some(spec) = registry.get_by_pid(0x00C1).cloned() {
            let state = VirtualFirmwareState {
                spec,
                firmware: FirmwareVersion {
                    major: 1,
                    minor: 12,
                },
                serial: "PM2619H08401192".to_owned(),
                device_mode: DeviceMode::Normal,
                dpi: DpiValue::symmetric(1600),
                dpi_stages: DpiStages {
                    active_stage: 2,
                    stages: vec![
                        DpiValue::symmetric(800),
                        DpiValue::symmetric(1600),
                        DpiValue::symmetric(3200),
                        DpiValue::symmetric(6400),
                    ],
                },
                polling_rate: PollingRate::Hz4000,
                battery_raw: 214, // ~84%
                charging: false,
                idle_seconds: 300,
                low_battery_raw: 0x26, // ~15%
                brightness: 0,
                effect: LightingEffect::Off,
                scroll_mode: ScrollMode::Tactile,
                scroll_acceleration: false,
                smart_reel: false,
                fn_toggle: false,
                dongle_led_mode: DongleLedMode::BatteryStatus,
                keymaps: BTreeMap::new(),
                last_response: None,
            };
            map.insert(
                "virtual://viper-v3-pro-wireless".to_owned(),
                Arc::new(Mutex::new(state)),
            );
        }

        // 2. Razer BlackWidow V4 Pro 75% (Extended Matrix RGB + 4KHz + Onboard Fn Keymap)
        if let Some(spec) = registry.get_by_pid(0x02B3).cloned() {
            let mut keymaps = BTreeMap::new();
            keymaps.insert(
                (1, 26, KeyLayer::Hypershift.to_byte()),
                KeyMapping {
                    profile: 1,
                    key_id: 26,
                    layer: KeyLayer::Hypershift,
                    function: KeyFunction::KeyCode {
                        modifiers: 0,
                        hid_usage: 0x46, // Print Screen on Fn+P
                    },
                },
            );
            let state = VirtualFirmwareState {
                spec,
                firmware: FirmwareVersion { major: 2, minor: 4 },
                serial: "IO2641K22100409".to_owned(),
                device_mode: DeviceMode::Normal,
                dpi: DpiValue::symmetric(800),
                dpi_stages: DpiStages {
                    active_stage: 1,
                    stages: vec![DpiValue::symmetric(800)],
                },
                polling_rate: PollingRate::Hz4000,
                battery_raw: 255,
                charging: false,
                idle_seconds: 300,
                low_battery_raw: 0x26,
                brightness: 204, // 80%
                effect: LightingEffect::Static {
                    color: Rgb::RAZER_GREEN,
                },
                scroll_mode: ScrollMode::Tactile,
                scroll_acceleration: false,
                smart_reel: false,
                fn_toggle: false,
                dongle_led_mode: DongleLedMode::ConnectionStatus,
                keymaps,
                last_response: None,
            };
            map.insert(
                "virtual://blackwidow-v4-pro-75".to_owned(),
                Arc::new(Mutex::new(state)),
            );
        }

        // 3. Razer Basilisk V3 Pro Wireless (Smart-Reel + Extended Matrix RGB)
        if let Some(spec) = registry.get_by_pid(0x00AB).cloned() {
            let state = VirtualFirmwareState {
                spec,
                firmware: FirmwareVersion { major: 2, minor: 1 },
                serial: "PM2548B11904412".to_owned(),
                device_mode: DeviceMode::Normal,
                dpi: DpiValue::symmetric(1200),
                dpi_stages: DpiStages {
                    active_stage: 2,
                    stages: vec![
                        DpiValue::symmetric(800),
                        DpiValue::symmetric(1200),
                        DpiValue::symmetric(2400),
                        DpiValue::symmetric(4800),
                    ],
                },
                polling_rate: PollingRate::Hz1000,
                battery_raw: 171, // ~67%
                charging: true,
                idle_seconds: 600,
                low_battery_raw: 0x26,
                brightness: 178,
                effect: LightingEffect::BreathingSingle { color: Rgb::CYAN },
                scroll_mode: ScrollMode::Tactile,
                scroll_acceleration: false,
                smart_reel: true,
                fn_toggle: false,
                dongle_led_mode: DongleLedMode::ConnectionStatus,
                keymaps: BTreeMap::new(),
                last_response: None,
            };
            map.insert(
                "virtual://basilisk-v3-pro-wireless".to_owned(),
                Arc::new(Mutex::new(state)),
            );
        }

        // 4. Razer Firefly V2 Pro (15-zone Illuminated Deskmat)
        if let Some(spec) = registry.get_by_pid(0x0C08).cloned() {
            let state = VirtualFirmwareState {
                spec,
                firmware: FirmwareVersion { major: 1, minor: 3 },
                serial: "PM2602F00391201".to_owned(),
                device_mode: DeviceMode::Normal,
                dpi: DpiValue::symmetric(800),
                dpi_stages: DpiStages {
                    active_stage: 1,
                    stages: vec![DpiValue::symmetric(800)],
                },
                polling_rate: PollingRate::Hz1000,
                battery_raw: 255,
                charging: false,
                idle_seconds: 300,
                low_battery_raw: 0x26,
                brightness: 230,
                effect: LightingEffect::Spectrum,
                scroll_mode: ScrollMode::Tactile,
                scroll_acceleration: false,
                smart_reel: false,
                fn_toggle: false,
                dongle_led_mode: DongleLedMode::ConnectionStatus,
                keymaps: BTreeMap::new(),
                last_response: None,
            };
            map.insert(
                "virtual://firefly-v2-pro".to_owned(),
                Arc::new(Mutex::new(state)),
            );
        }

        Self {
            devices: Arc::new(Mutex::new(map)),
        }
    }

    /// Snapshot the current simulated lighting effect for a virtual device path (useful for UI display).
    pub fn current_effect(&self, path: &str) -> Option<LightingEffect> {
        let map = self.devices.lock().ok()?;
        let dev = map.get(path)?;
        let state = dev.lock().ok()?;
        Some(state.effect.clone())
    }
}

impl HidTransport for VirtualTransport {
    fn enumerate(&self, _registry: &DeviceRegistry) -> Result<Vec<DiscoveredDevice>> {
        let map = self
            .devices
            .lock()
            .map_err(|_| HidError::Io("virtual transport lock poisoned".to_owned()))?;
        let mut out = Vec::with_capacity(map.len());
        for (path, state_arc) in map.iter() {
            let state = state_arc
                .lock()
                .map_err(|_| HidError::Io("virtual device lock poisoned".to_owned()))?;
            let spec = state.spec.clone();
            out.push(DiscoveredDevice {
                id: spec.slug.clone(),
                path: path.clone(),
                fallback_paths: Vec::new(),
                vid: RAZER_VID,
                pid: spec.pid,
                interface_number: 0,
                usage_page: 0xFF00,
                usage: 0x0001,
                product_name: Some(spec.name.clone()),
                serial_number: Some(state.serial.clone()),
                spec,
                is_virtual: true,
            });
        }
        Ok(out)
    }

    fn open(&self, device: &DiscoveredDevice) -> Result<Box<dyn HidDeviceHandle>> {
        let map = self
            .devices
            .lock()
            .map_err(|_| HidError::Io("virtual transport lock poisoned".to_owned()))?;
        let state = map
            .get(&device.path)
            .cloned()
            .ok_or_else(|| HidError::DeviceNotFound(device.id.clone()))?;
        Ok(Box::new(VirtualHandle { state }))
    }
}
