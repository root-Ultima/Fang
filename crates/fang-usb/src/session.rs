//! High-level Razer peripheral driver session with retries, quirk handling, and packet tracing.

use std::collections::VecDeque;
use std::thread;
use std::time::{Duration, Instant};

use fang_hw::{CommandGroup, DeviceSpec, LightingProtocol, VendorProtocol};
use fang_wire::{
    BatteryStatus, DeviceMode, DongleLedMode, DpiStages, DpiValue, FirmwareVersion, HID_BUFFER_LEN,
    KeyLayer, KeyMapping, LedId, LightingEffect, PollingProtocol, PollingRate, RazerReport,
    ReportStatus, Rgb, ScrollMode, Storage, commands,
};
use serde::{Deserialize, Serialize};
use tracing::{debug, trace, warn};

use crate::error::{HidError, Result};
use crate::mic::{self, MicDspPatch, MicDspState};
use crate::multi_vendor;
use crate::transport::{DiscoveredDevice, HidDeviceHandle};

const MAX_RETRIES: u8 = 5;
const MAX_TRACE_ENTRIES: usize = 64;
const PROBE_TX_IDS: [u8; 4] = [0x1F, 0x3F, 0x9F, 0xFF];

/// Recorded HID packet exchange for diagnostics and the live Packet Inspector.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PacketTraceEntry {
    /// Device ID that executed the transaction.
    pub device_id: String,
    /// Human-readable command label (e.g., `SET DPI` or `GET BATTERY`).
    pub label: String,
    /// Compact wire summary of the request report.
    pub request_hex: String,
    /// Compact wire summary of the response report.
    pub response_hex: String,
    /// Status code returned by hardware (`0x02` = OK).
    pub status_byte: u8,
    /// Round-trip duration in microseconds.
    pub elapsed_us: u64,
}

/// Complete live telemetry snapshot of a connected USB HID peripheral.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSnapshot {
    /// Selector ID (e.g., `viper-v3-pro-wireless` or `elgato-stream-deck-mk2`).
    pub id: String,
    /// OS HID path.
    pub path: String,
    /// USB Vendor ID.
    pub vid: u16,
    /// USB Product ID.
    pub pid: u16,
    /// Catalog specification and capabilities.
    pub spec: DeviceSpec,
    /// Whether this peripheral is simulated via `--virtual`.
    pub is_virtual: bool,
    /// Firmware version (if readable).
    pub firmware: Option<FirmwareVersion>,
    /// Current operating mode (`normal` / `driver`).
    pub device_mode: Option<DeviceMode>,
    /// Current mouse DPI X/Y.
    pub dpi: Option<DpiValue>,
    /// Onboard DPI stages.
    pub dpi_stages: Option<DpiStages>,
    /// Current USB polling rate.
    pub polling_rate: Option<PollingRate>,
    /// Wireless battery telemetry.
    pub battery: Option<BatteryStatus>,
    /// Wireless idle sleep timer (seconds).
    pub idle_seconds: Option<u16>,
    /// Low-battery warning percentage.
    pub low_battery_percent: Option<u8>,
    /// Current LED brightness (`0..=255`).
    pub brightness: Option<u8>,
    /// Current Basilisk scroll wheel mode.
    pub scroll_mode: Option<ScrollMode>,
    /// Current scroll acceleration setting.
    pub scroll_acceleration: Option<bool>,
    /// Current Smart-Reel setting.
    pub smart_reel: Option<bool>,
    /// Live onboard microphone DSP state (Shure MV7 / MV7+ / MV6 MOTIV USB HID).
    #[serde(default)]
    pub mic_dsp: Option<MicDspState>,
}

impl DeviceSnapshot {
    /// Construct a descriptor-only snapshot when a peripheral uses a non-Razer protocol
    /// or its OS driver holds exclusive access to the HID interface.
    pub fn from_discovered(device: &DiscoveredDevice) -> Self {
        Self {
            id: device.id.clone(),
            path: device.path.clone(),
            vid: device.vid,
            pid: device.pid,
            spec: device.spec.clone(),
            is_virtual: device.is_virtual,
            firmware: None,
            device_mode: None,
            dpi: None,
            dpi_stages: None,
            polling_rate: None,
            battery: None,
            idle_seconds: None,
            low_battery_percent: None,
            brightness: None,
            scroll_mode: None,
            scroll_acceleration: None,
            smart_reel: None,
            mic_dsp: None,
        }
    }
}

/// High-level driver session bound to one open Razer HID peripheral.
pub struct DeviceSession {
    device: DiscoveredDevice,
    handle: Box<dyn HidDeviceHandle>,
    tx_override: Option<u8>,
    trace: VecDeque<PacketTraceEntry>,
}

impl std::fmt::Debug for DeviceSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceSession")
            .field("device", &self.device.id)
            .field("pid", &format!("0x{:04X}", self.device.pid))
            .field("tx_override", &self.tx_override)
            .finish_non_exhaustive()
    }
}

impl DeviceSession {
    /// Wrap a discovered peripheral and its open transport handle into a [`DeviceSession`].
    pub fn new(device: DiscoveredDevice, handle: Box<dyn HidDeviceHandle>) -> Self {
        Self {
            device,
            handle,
            tx_override: None,
            trace: VecDeque::with_capacity(MAX_TRACE_ENTRIES),
        }
    }

    /// Borrow the underlying discovered device descriptor.
    pub const fn device(&self) -> &DiscoveredDevice {
        &self.device
    }

    /// Borrow the matched device catalog specification.
    pub const fn spec(&self) -> &DeviceSpec {
        &self.device.spec
    }

    /// Return recent wire packet trace entries (newest last).
    pub fn packet_trace(&self) -> Vec<PacketTraceEntry> {
        self.trace.iter().cloned().collect()
    }

    /// Probe candidate transaction IDs (`0x1F`, `0x3F`, `0x9F`, `0xFF`) using read-only firmware query `00/81`.
    pub fn probe_transaction_id(&mut self) -> Result<u8> {
        for tx in PROBE_TX_IDS {
            let req = commands::get_firmware_version().with_transaction_id(tx);
            if self.exchange_raw("PROBE FW", req).is_ok() {
                self.tx_override = Some(tx);
                debug!(device = %self.device.id, tx = format!("0x{tx:02X}"), "probed Razer transaction ID");
                return Ok(tx);
            }
        }
        Ok(self.device.spec.tx_ids.default)
    }

    /// Execute a Razer request/response feature report transaction with retries and quirk timing.
    pub fn exchange(
        &mut self,
        group: CommandGroup,
        label: &str,
        mut request: RazerReport,
    ) -> Result<RazerReport> {
        let tx = self
            .tx_override
            .unwrap_or_else(|| self.device.spec.tx_ids.for_group(group));
        request.transaction_id = tx;
        self.exchange_raw(label, request)
    }

    fn exchange_raw(&mut self, label: &str, mut request: RazerReport) -> Result<RazerReport> {
        request.finalize();
        let report_id = self.device.spec.report_id;
        let out_buf = request.to_hid_buffer(report_id);
        let base_wait_us = if self.device.is_virtual {
            0
        } else {
            self.device.spec.reply_wait_us
        };

        let mut last_status = ReportStatus::Timeout;

        for attempt in 1..=MAX_RETRIES {
            let started = Instant::now();
            self.handle.send_feature_report(&out_buf)?;

            if base_wait_us > 0 {
                let wait = base_wait_us * u64::from(attempt);
                thread::sleep(Duration::from_micros(wait));
            }

            let mut in_buf = [0u8; HID_BUFFER_LEN];
            in_buf[0] = report_id;
            let read_len = self.handle.get_feature_report(&mut in_buf)?;
            let resp = RazerReport::from_hid_buffer(&in_buf[..read_len])?;
            let elapsed_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);

            trace!(
                device = %self.device.id,
                attempt,
                req = %request.summary_hex(),
                resp = %resp.summary_hex(),
                "HID exchange"
            );

            self.push_trace(PacketTraceEntry {
                device_id: self.device.id.clone(),
                label: label.to_owned(),
                request_hex: request.summary_hex(),
                response_hex: resp.summary_hex(),
                status_byte: resp.status.to_byte(),
                elapsed_us,
            });

            last_status = resp.status;

            if !resp.matches_request(&request) {
                warn!(
                    device = %self.device.id,
                    attempt,
                    "stale or mismatched HID reply; retrying"
                );
                continue;
            }

            if resp.status.is_ok() {
                return Ok(resp);
            }

            if !resp.status.is_retryable() {
                return Err(HidError::Protocol(fang_wire::ProtocolError::DeviceStatus {
                    status: resp.status,
                }));
            }
        }

        Err(HidError::RetriesExhausted {
            command_class: request.command_class,
            command_id: request.command_id,
            attempts: MAX_RETRIES,
            last_status,
        })
    }

    fn push_trace(&mut self, entry: PacketTraceEntry) {
        if self.trace.len() >= MAX_TRACE_ENTRIES {
            self.trace.pop_front();
        }
        self.trace.push_back(entry);
    }

    // ========================================================================
    // High-Level Typed Peripheral Controls
    // ========================================================================

    /// Read firmware version (`00/81`).
    pub fn firmware_version(&mut self) -> Result<FirmwareVersion> {
        let resp = self.exchange(
            CommandGroup::Default,
            "GET FW",
            commands::get_firmware_version(),
        )?;
        Ok(commands::decode_firmware_version(&resp))
    }

    /// Read operating mode (`00/84`).
    pub fn device_mode(&mut self) -> Result<DeviceMode> {
        let resp = self.exchange(
            CommandGroup::Default,
            "GET MODE",
            commands::get_device_mode(),
        )?;
        Ok(commands::decode_device_mode(&resp))
    }

    /// Set operating mode (`00/04` — Normal restores Fn/media keys if Synapse left Driver Mode stuck).
    pub fn set_device_mode(&mut self, mode: DeviceMode) -> Result<()> {
        let _ = self.exchange(
            CommandGroup::Default,
            "SET MODE",
            commands::set_device_mode(mode),
        )?;
        Ok(())
    }

    /// Restore Normal Mode (`0x00`) if the device is currently stranded in Synapse Driver Mode (`0x03`).
    pub fn ensure_normal_mode(&mut self) -> Result<bool> {
        if self.device_mode()? == DeviceMode::Driver {
            self.set_device_mode(DeviceMode::Normal)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Read current mouse DPI X/Y (`04/85` on Razer, `0x2201` on Logitech HID++ 2.0).
    pub fn dpi(&mut self) -> Result<DpiValue> {
        self.require_cap(self.device.spec.capabilities.dpi, "dpi")?;
        if self.device.spec.protocol == VendorProtocol::HidPlusPlus {
            return multi_vendor::hidpp_read_dpi(self.handle.as_ref());
        }
        let storage = self.device.spec.dpi_storage;
        let resp = self.exchange(CommandGroup::Dpi, "GET DPI", commands::get_dpi_xy(storage))?;
        Ok(commands::decode_dpi_xy(&resp))
    }

    /// Set mouse DPI X/Y (`04/05` on Razer, `0x2201` on Logitech HID++ 2.0), clamped to sensor limit.
    pub fn set_dpi(&mut self, dpi: DpiValue, persist: bool) -> Result<DpiValue> {
        self.require_cap(self.device.spec.capabilities.dpi, "dpi")?;
        let max_dpi = self.device.spec.capabilities.max_dpi.max(1600);
        let clamped = dpi.clamp(100, max_dpi);
        if self.device.spec.protocol == VendorProtocol::HidPlusPlus {
            return multi_vendor::hidpp_set_dpi(self.handle.as_ref(), clamped);
        }
        let storage = if persist {
            Storage::VarStore
        } else {
            self.device.spec.dpi_storage
        };
        let _ = self.exchange(
            CommandGroup::Dpi,
            "SET DPI",
            commands::set_dpi_xy(storage, clamped),
        )?;
        Ok(clamped)
    }

    /// Read onboard DPI stages (`04/86`).
    pub fn dpi_stages(&mut self) -> Result<DpiStages> {
        self.require_cap(self.device.spec.capabilities.dpi_stages, "dpi_stages")?;
        let resp = self.exchange(
            CommandGroup::Dpi,
            "GET DPI STAGES",
            commands::get_dpi_stages(Storage::VarStore),
        )?;
        Ok(commands::decode_dpi_stages(&resp))
    }

    /// Write 1–5 onboard DPI stages (`04/06`).
    pub fn set_dpi_stages(&mut self, stages: &DpiStages) -> Result<DpiStages> {
        self.require_cap(self.device.spec.capabilities.dpi_stages, "dpi_stages")?;
        let max_dpi = self.device.spec.capabilities.max_dpi.max(1600);
        let clamped = DpiStages {
            active_stage: stages.active_stage,
            stages: stages
                .stages
                .iter()
                .map(|d| d.clamp(100, max_dpi))
                .collect(),
        };
        let req = commands::set_dpi_stages(Storage::VarStore, &clamped)?;
        let _ = self.exchange(CommandGroup::Dpi, "SET DPI STAGES", req)?;
        Ok(clamped)
    }

    /// Read current USB polling rate (Razer `00/85`/`00/C0`, Logitech HID++ `0x8061`/`0x8060`, Corsair Bragi `0x01`).
    pub fn polling_rate(&mut self) -> Result<PollingRate> {
        match self.device.spec.protocol {
            VendorProtocol::HidPlusPlus => {
                return multi_vendor::hidpp_read_polling(self.handle.as_ref());
            }
            VendorProtocol::CorsairCue => {
                return multi_vendor::corsair_read_polling(&self.device, self.handle.as_ref());
            }
            _ => {}
        }
        match self.device.spec.capabilities.polling {
            PollingProtocol::None => Err(HidError::UnsupportedCapability {
                device: self.device.spec.name.clone(),
                capability: "polling_rate",
            }),
            PollingProtocol::Classic => {
                let resp = self.exchange(
                    CommandGroup::Polling,
                    "GET POLL",
                    commands::get_polling_rate_classic(),
                )?;
                Ok(commands::decode_polling_rate_classic(&resp)?)
            }
            PollingProtocol::HyperPolling | PollingProtocol::HyperPollingDualWrite => {
                let resp = self.exchange(
                    CommandGroup::Polling,
                    "GET POLL V2",
                    commands::get_polling_rate_v2(),
                )?;
                Ok(commands::decode_polling_rate_v2(&resp)?)
            }
        }
    }

    /// Set USB polling rate, supporting Razer Classic/HyperPolling v2, Logitech HID++ 2.0 (up to 8000 Hz), `SteelSeries` HID, and Corsair Bragi.
    pub fn set_polling_rate(&mut self, rate: PollingRate) -> Result<PollingRate> {
        match self.device.spec.protocol {
            VendorProtocol::HidPlusPlus => {
                return multi_vendor::hidpp_set_polling(self.handle.as_ref(), rate);
            }
            VendorProtocol::SteelSeries => {
                return multi_vendor::steelseries_set_polling(
                    &self.device,
                    self.handle.as_ref(),
                    rate,
                );
            }
            VendorProtocol::CorsairCue => {
                return multi_vendor::corsair_set_polling(&self.device, self.handle.as_ref(), rate);
            }
            _ => {}
        }
        match self.device.spec.capabilities.polling {
            PollingProtocol::None => Err(HidError::UnsupportedCapability {
                device: self.device.spec.name.clone(),
                capability: "polling_rate",
            }),
            PollingProtocol::Classic => {
                let req = commands::set_polling_rate_classic(rate)?;
                let _ = self.exchange(CommandGroup::Polling, "SET POLL", req)?;
                Ok(rate)
            }
            PollingProtocol::HyperPolling => {
                let req = commands::set_polling_rate_v2(rate, 0x00);
                let _ = self.exchange(CommandGroup::Polling, "SET POLL V2", req)?;
                Ok(rate)
            }
            PollingProtocol::HyperPollingDualWrite => {
                let req0 = commands::set_polling_rate_v2(rate, 0x00);
                let _ = self.exchange(CommandGroup::Polling, "SET POLL V2 (0)", req0)?;
                let req1 = commands::set_polling_rate_v2(rate, 0x01).with_transaction_id(0xFF);
                let _ = self.exchange_raw("SET POLL V2 (1)", req1)?;
                Ok(rate)
            }
        }
    }

    /// Read wireless battery level and charging status (Razer, Logitech HID++, `SteelSeries`, Corsair Bragi, Sony `DualSense`/`DualShock` 4).
    pub fn battery(&mut self) -> Result<BatteryStatus> {
        self.require_cap(self.device.spec.capabilities.battery, "battery")?;
        match self.device.spec.protocol {
            VendorProtocol::HidPlusPlus => {
                return multi_vendor::hidpp_read_battery(self.handle.as_ref());
            }
            VendorProtocol::SteelSeries => {
                return multi_vendor::steelseries_read_battery(&self.device, self.handle.as_ref());
            }
            VendorProtocol::CorsairCue => {
                return multi_vendor::corsair_read_battery(&self.device, self.handle.as_ref());
            }
            VendorProtocol::GamepadHid => {
                return multi_vendor::sony_gamepad_read_battery(&self.device, self.handle.as_ref());
            }
            _ => {}
        }
        let level = self.exchange(
            CommandGroup::Power,
            "GET BATTERY",
            commands::get_battery_level(),
        )?;
        let charge = self.exchange(
            CommandGroup::Power,
            "GET CHARGING",
            commands::get_charging_status(),
        )?;
        Ok(commands::decode_battery_status(&level, &charge))
    }

    /// Read wireless idle power-save sleep timer in seconds (`07/83`).
    pub fn idle_time(&mut self) -> Result<u16> {
        self.require_cap(self.device.spec.capabilities.idle_timer, "idle_timer")?;
        let resp = self.exchange(CommandGroup::Power, "GET IDLE", commands::get_idle_time())?;
        Ok(commands::decode_idle_time(&resp))
    }

    /// Set wireless idle power-save sleep timer (`60..=900` seconds, `07/03`).
    pub fn set_idle_time(&mut self, seconds: u16) -> Result<u16> {
        self.require_cap(self.device.spec.capabilities.idle_timer, "idle_timer")?;
        let clamped = seconds.clamp(commands::MIN_IDLE_SECONDS, commands::MAX_IDLE_SECONDS);
        let _ = self.exchange(
            CommandGroup::Power,
            "SET IDLE",
            commands::set_idle_time(clamped),
        )?;
        Ok(clamped)
    }

    /// Read low-battery warning threshold percentage (`07/81`).
    pub fn low_battery_percent(&mut self) -> Result<u8> {
        self.require_cap(
            self.device.spec.capabilities.low_battery_threshold,
            "low_battery_threshold",
        )?;
        let resp = self.exchange(
            CommandGroup::Power,
            "GET LOW BAT",
            commands::get_low_battery_threshold(),
        )?;
        let raw = resp.arguments[0];
        Ok(((u16::from(raw) * 100 + 127) / 255).min(100) as u8)
    }

    /// Set low-battery warning threshold (`5..=25%`, `07/01`).
    pub fn set_low_battery_percent(&mut self, percent: u8) -> Result<u8> {
        self.require_cap(
            self.device.spec.capabilities.low_battery_threshold,
            "low_battery_threshold",
        )?;
        let clamped = percent.clamp(5, 25);
        let raw = commands::low_battery_percent_to_raw(clamped);
        let _ = self.exchange(
            CommandGroup::Power,
            "SET LOW BAT",
            commands::set_low_battery_threshold(raw),
        )?;
        Ok(clamped)
    }

    /// Read LED brightness (`0..=255`) on Razer, QMK/VIA V3, Logitech HID++ (`0x8040`), or Corsair Bragi (`0x02`).
    pub fn brightness(&mut self, led: Option<LedId>) -> Result<u8> {
        match self.device.spec.protocol {
            VendorProtocol::QmkVia => {
                return multi_vendor::via_read_brightness(self.handle.as_ref());
            }
            VendorProtocol::HidPlusPlus => {
                return multi_vendor::hidpp_read_brightness(self.handle.as_ref());
            }
            VendorProtocol::CorsairCue => {
                return multi_vendor::corsair_read_brightness(&self.device, self.handle.as_ref());
            }
            _ => {}
        }
        let target_led = led.unwrap_or(self.device.spec.capabilities.default_led);
        let req = match self.device.spec.capabilities.lighting {
            LightingProtocol::None => {
                return Err(HidError::UnsupportedCapability {
                    device: self.device.spec.name.clone(),
                    capability: "lighting",
                });
            }
            LightingProtocol::ExtendedMatrix => {
                commands::extended_matrix_get_brightness(Storage::VarStore, target_led)
            }
            LightingProtocol::StandardMatrix
            | LightingProtocol::MouseExtendedMatrix
            | LightingProtocol::ClassicLed => {
                commands::classic_get_led_brightness(Storage::VarStore, target_led)
            }
        };
        let resp = self.exchange(CommandGroup::Lighting, "GET BRIGHTNESS", req)?;
        Ok(commands::decode_brightness(&resp))
    }

    /// Set LED / backlight brightness (`0..=255`) on Razer, QMK/VIA V3, Logitech HID++ (`0x8040`), Corsair Bragi (`0x02`), or Elgato Stream Deck.
    pub fn set_brightness(
        &mut self,
        brightness: u8,
        storage: Storage,
        led: Option<LedId>,
    ) -> Result<u8> {
        match self.device.spec.protocol {
            VendorProtocol::QmkVia => {
                return multi_vendor::via_set_brightness(self.handle.as_ref(), brightness);
            }
            VendorProtocol::HidPlusPlus => {
                return multi_vendor::hidpp_set_brightness(self.handle.as_ref(), brightness);
            }
            VendorProtocol::CorsairCue => {
                return multi_vendor::corsair_set_brightness(
                    &self.device,
                    self.handle.as_ref(),
                    brightness,
                );
            }
            VendorProtocol::Elgato => {
                return multi_vendor::elgato_set_brightness(
                    &self.device,
                    self.handle.as_ref(),
                    brightness,
                );
            }
            _ => {}
        }
        let target_led = led.unwrap_or(self.device.spec.capabilities.default_led);
        let req = match self.device.spec.capabilities.lighting {
            LightingProtocol::None => {
                return Err(HidError::UnsupportedCapability {
                    device: self.device.spec.name.clone(),
                    capability: "lighting",
                });
            }
            LightingProtocol::ExtendedMatrix => {
                commands::extended_matrix_set_brightness(storage, target_led, brightness)
            }
            LightingProtocol::StandardMatrix
            | LightingProtocol::MouseExtendedMatrix
            | LightingProtocol::ClassicLed => {
                commands::classic_set_led_brightness(storage, target_led, brightness)
            }
        };
        let _ = self.exchange(CommandGroup::Lighting, "SET BRIGHTNESS", req)?;
        Ok(brightness)
    }

    /// Apply a lighting effect using the device's native protocol (Razer Chroma, Logitech HID++, QMK/VIA V3, Elgato Stream Deck, or Sony `DualSense`/`DualShock` 4).
    pub fn set_effect(
        &mut self,
        effect: &LightingEffect,
        storage: Storage,
        led: Option<LedId>,
    ) -> Result<()> {
        match self.device.spec.protocol {
            VendorProtocol::QmkVia => {
                return multi_vendor::via_set_effect(self.handle.as_ref(), effect);
            }
            VendorProtocol::HidPlusPlus => {
                return multi_vendor::hidpp_set_effect(self.handle.as_ref(), effect);
            }
            VendorProtocol::Elgato => {
                return multi_vendor::elgato_set_effect(&self.device, self.handle.as_ref(), effect);
            }
            VendorProtocol::GamepadHid => {
                return multi_vendor::sony_gamepad_set_effect(
                    &self.device,
                    self.handle.as_ref(),
                    effect,
                );
            }
            VendorProtocol::HyperX if mic::is_hyperx_rgb_mic(self.device.vid, self.device.pid) => {
                return mic::hyperx_mic_set_effect(&self.device, self.handle.as_ref(), effect);
            }
            _ => {}
        }
        let target_led = led.unwrap_or(self.device.spec.capabilities.default_led);
        match self.device.spec.capabilities.lighting {
            LightingProtocol::None => Err(HidError::UnsupportedCapability {
                device: self.device.spec.name.clone(),
                capability: "lighting",
            }),
            LightingProtocol::ExtendedMatrix => {
                let req = commands::extended_matrix_effect(storage, target_led, effect);
                let _ = self.exchange(CommandGroup::Lighting, "SET EFFECT (EXT)", req)?;
                Ok(())
            }
            LightingProtocol::StandardMatrix => {
                let req = commands::standard_matrix_effect(effect);
                let _ = self.exchange(CommandGroup::Lighting, "SET EFFECT (STD)", req)?;
                Ok(())
            }
            LightingProtocol::MouseExtendedMatrix => {
                let req = commands::mouse_extended_matrix_effect(storage, target_led, effect);
                let _ = self.exchange(CommandGroup::Lighting, "SET EFFECT (MOUSE)", req)?;
                Ok(())
            }
            LightingProtocol::ClassicLed => {
                let on = !matches!(effect, LightingEffect::Off);
                let _ = self.exchange(
                    CommandGroup::Lighting,
                    "SET LED STATE",
                    commands::classic_set_led_state(storage, target_led, on),
                )?;
                if let LightingEffect::Static { color } = effect {
                    let _ = self.exchange(
                        CommandGroup::Lighting,
                        "SET LED RGB",
                        commands::classic_set_led_rgb(storage, target_led, *color),
                    )?;
                }
                Ok(())
            }
        }
    }

    /// Push a single row of per-LED RGB colors in Extended Matrix custom-frame mode (`0F/03`).
    pub fn set_custom_frame_row(&mut self, row: u8, start_col: u8, colors: &[Rgb]) -> Result<()> {
        let req = commands::extended_matrix_custom_frame_row(row, start_col, colors)?;
        let _ = self.exchange(CommandGroup::Lighting, "SET CUSTOM ROW", req)?;
        Ok(())
    }

    /// Write a complete static per-key RGB matrix frame (`0F/03` per row + `0F/02 CustomFrame`)
    /// directly into the keyboard's onboard LED controller with zero background CPU usage.
    pub fn set_custom_matrix_frame(&mut self, rows: &[Vec<Rgb>]) -> Result<()> {
        if self.device.spec.protocol != VendorProtocol::Razer90Byte
            || self.device.spec.capabilities.lighting != LightingProtocol::ExtendedMatrix
        {
            return Err(HidError::UnsupportedCapability {
                device: self.device.spec.name.clone(),
                capability: "extended_matrix_custom_frame",
            });
        }
        for (row_idx, row_colors) in rows.iter().enumerate() {
            if let Ok(r) = u8::try_from(row_idx)
                && !row_colors.is_empty()
            {
                self.set_custom_frame_row(r, 0, row_colors)?;
            }
        }
        self.set_effect(&LightingEffect::CustomFrame, Storage::NoStore, None)?;
        Ok(())
    }

    /// Read Basilisk scroll wheel mode (`02/94`).
    pub fn scroll_mode(&mut self) -> Result<ScrollMode> {
        self.require_cap(self.device.spec.capabilities.scroll_wheel, "scroll_wheel")?;
        let resp = self.exchange(
            CommandGroup::Scroll,
            "GET SCROLL MODE",
            commands::get_scroll_mode(),
        )?;
        Ok(commands::decode_scroll_mode(&resp))
    }

    /// Set Basilisk scroll wheel mode (`02/14`).
    pub fn set_scroll_mode(&mut self, mode: ScrollMode) -> Result<ScrollMode> {
        self.require_cap(self.device.spec.capabilities.scroll_wheel, "scroll_wheel")?;
        let _ = self.exchange(
            CommandGroup::Scroll,
            "SET SCROLL MODE",
            commands::set_scroll_mode(mode),
        )?;
        Ok(mode)
    }

    /// Read scroll wheel acceleration (`02/96`).
    pub fn scroll_acceleration(&mut self) -> Result<bool> {
        self.require_cap(self.device.spec.capabilities.scroll_wheel, "scroll_wheel")?;
        let resp = self.exchange(
            CommandGroup::Scroll,
            "GET SCROLL ACCEL",
            commands::get_scroll_acceleration(),
        )?;
        Ok(commands::decode_bool_arg1(&resp))
    }

    /// Set scroll wheel acceleration (`02/16`).
    pub fn set_scroll_acceleration(&mut self, enabled: bool) -> Result<bool> {
        self.require_cap(self.device.spec.capabilities.scroll_wheel, "scroll_wheel")?;
        let _ = self.exchange(
            CommandGroup::Scroll,
            "SET SCROLL ACCEL",
            commands::set_scroll_acceleration(enabled),
        )?;
        Ok(enabled)
    }

    /// Read Smart-Reel state (`02/97`).
    pub fn smart_reel(&mut self) -> Result<bool> {
        self.require_cap(self.device.spec.capabilities.scroll_wheel, "scroll_wheel")?;
        let resp = self.exchange(
            CommandGroup::Scroll,
            "GET SMART REEL",
            commands::get_scroll_smart_reel(),
        )?;
        Ok(commands::decode_bool_arg1(&resp))
    }

    /// Set Smart-Reel state (`02/17`).
    pub fn set_smart_reel(&mut self, enabled: bool) -> Result<bool> {
        self.require_cap(self.device.spec.capabilities.scroll_wheel, "scroll_wheel")?;
        let _ = self.exchange(
            CommandGroup::Scroll,
            "SET SMART REEL",
            commands::set_scroll_smart_reel(enabled),
        )?;
        Ok(enabled)
    }

    /// Toggle keyboard Fn-row primary mode (`02/06`).
    pub fn set_fn_key_toggle(&mut self, fn_primary: bool) -> Result<()> {
        let _ = self.exchange(
            CommandGroup::Keymap,
            "SET FN TOGGLE",
            commands::set_fn_key_toggle(fn_primary),
        )?;
        Ok(())
    }

    /// Set HyperPolling Wireless Dongle status LED mode (`07/10`).
    pub fn set_dongle_led_mode(&mut self, mode: DongleLedMode) -> Result<()> {
        self.require_cap(self.device.spec.capabilities.dongle_led, "dongle_led")?;
        let _ = self.exchange(
            CommandGroup::Power,
            "SET DONGLE LED",
            commands::set_dongle_led_mode(mode),
        )?;
        Ok(())
    }

    /// Read an onboard key or mouse button mapping (`02/8D` / `02/8C`).
    pub fn key_mapping(&mut self, profile: u8, key_id: u8, layer: KeyLayer) -> Result<KeyMapping> {
        self.require_cap(
            self.device.spec.capabilities.onboard_keymap,
            "onboard_keymap",
        )?;
        let is_mouse = self.device.spec.category == fang_hw::DeviceCategory::Mouse;
        let resp = self.exchange(
            CommandGroup::Keymap,
            "GET KEYMAP",
            commands::get_key_mapping(is_mouse, profile, key_id, layer),
        )?;
        Ok(commands::decode_key_mapping(&resp))
    }

    /// Write an onboard key or mouse button mapping (`02/0D` / `02/0C`).
    pub fn set_key_mapping(&mut self, mapping: &KeyMapping) -> Result<()> {
        self.require_cap(
            self.device.spec.capabilities.onboard_keymap,
            "onboard_keymap",
        )?;
        let is_mouse = self.device.spec.category == fang_hw::DeviceCategory::Mouse;
        let req = commands::set_key_mapping(is_mouse, mapping)?;
        let _ = self.exchange(CommandGroup::Keymap, "SET KEYMAP", req)?;
        Ok(())
    }

    /// Read onboard microphone DSP state (Shure MV7 / MV7+ / MV6 MOTIV USB HID).
    pub fn mic_dsp_state(&mut self) -> Result<MicDspState> {
        mic::shure_read_dsp_state(&self.device, self.handle.as_ref())
    }

    /// Write onboard microphone DSP settings (Shure MV7 / MV7+ / MV6 MOTIV USB HID).
    pub fn set_mic_dsp(&mut self, patch: &MicDspPatch) -> Result<MicDspState> {
        mic::shure_apply_dsp_patch(&self.device, self.handle.as_ref(), patch)
    }

    /// Gather a complete live telemetry snapshot across all capabilities supported by this device.
    pub fn read_snapshot(&mut self) -> DeviceSnapshot {
        if !multi_vendor::supports_live_protocol(self.device.spec.protocol) {
            return DeviceSnapshot::from_discovered(&self.device);
        }
        if self.device.spec.protocol != VendorProtocol::Razer90Byte {
            let mut snap = DeviceSnapshot::from_discovered(&self.device);
            if self.device.spec.capabilities.dpi {
                snap.dpi = self.dpi().ok();
            }
            if self.device.spec.capabilities.polling != PollingProtocol::None {
                snap.polling_rate = self.polling_rate().ok();
            }
            if self.device.spec.capabilities.battery {
                snap.battery = self.battery().ok();
            }
            if self.device.spec.capabilities.lighting != LightingProtocol::None {
                snap.brightness = self.brightness(None).ok();
            }
            if mic::is_shure_motiv_mic(self.device.vid, self.device.pid) {
                snap.mic_dsp = self.mic_dsp_state().ok();
            }
            return snap;
        }

        let firmware = self.firmware_version().ok();
        let device_mode = self.device_mode().ok();
        let dpi = if self.device.spec.capabilities.dpi {
            self.dpi().ok()
        } else {
            None
        };
        let dpi_stages = if self.device.spec.capabilities.dpi_stages {
            self.dpi_stages().ok()
        } else {
            None
        };
        let polling_rate = if self.device.spec.capabilities.polling == PollingProtocol::None {
            None
        } else {
            self.polling_rate().ok()
        };
        let battery = if self.device.spec.capabilities.battery {
            self.battery().ok()
        } else {
            None
        };
        let idle_seconds = if self.device.spec.capabilities.idle_timer {
            self.idle_time().ok()
        } else {
            None
        };
        let low_battery_percent = if self.device.spec.capabilities.low_battery_threshold {
            self.low_battery_percent().ok()
        } else {
            None
        };
        let brightness = if self.device.spec.capabilities.lighting == LightingProtocol::None {
            None
        } else {
            self.brightness(None).ok()
        };
        let (scroll_mode, scroll_acceleration, smart_reel) =
            if self.device.spec.capabilities.scroll_wheel {
                (
                    self.scroll_mode().ok(),
                    self.scroll_acceleration().ok(),
                    self.smart_reel().ok(),
                )
            } else {
                (None, None, None)
            };

        DeviceSnapshot {
            id: self.device.id.clone(),
            path: self.device.path.clone(),
            vid: self.device.vid,
            pid: self.device.pid,
            spec: self.device.spec.clone(),
            is_virtual: self.device.is_virtual,
            firmware,
            device_mode,
            dpi,
            dpi_stages,
            polling_rate,
            battery,
            idle_seconds,
            low_battery_percent,
            brightness,
            scroll_mode,
            scroll_acceleration,
            smart_reel,
            mic_dsp: None,
        }
    }

    fn require_cap(&self, supported: bool, capability: &'static str) -> Result<()> {
        if supported {
            Ok(())
        } else {
            Err(HidError::UnsupportedCapability {
                device: self.device.spec.name.clone(),
                capability,
            })
        }
    }
}
