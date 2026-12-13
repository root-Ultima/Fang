//! Command report builders and response decoders for the Razer 90-byte HID protocol.
//!
//! Every command class and byte layout here is verified against public Razer USB HID
//! protocol specifications and hardware captures:
//! - Class `0x00`: Device info, operating mode, polling rate (v1 & HyperPolling v2), dongle pairing
//! - Class `0x02`: Scroll wheel, Fn toggle, keyswitch optimization, onboard key/button maps
//! - Class `0x03`: Classic LED controls, Standard Matrix effects, Mouse Extended Matrix effects
//! - Class `0x04`: Mouse DPI X/Y and multi-stage DPI (`1..=5` stages)
//! - Class `0x05`: Onboard memory profile discovery
//! - Class `0x07`: Battery telemetry, charging status, idle sleep timer, low-battery threshold, dongle LED
//! - Class `0x0F`: Extended Matrix Chroma effects, custom per-LED rows, brightness, lighting regions

use crate::error::{ProtocolError, Result};
use crate::report::{MAX_ARGUMENTS, RazerReport};
use crate::types::{
    BatteryStatus, DeviceMode, DongleLedMode, DpiStages, DpiValue, EditionColor, FirmwareVersion,
    KeyFunction, KeyLayer, KeyMapping, KeyboardLayout, KeyswitchMode, LedId, LightingEffect,
    LightingRegion, PollingRate, Rgb, ScrollMode, Storage,
};

/// Minimum allowed wireless idle sleep timer in seconds.
pub const MIN_IDLE_SECONDS: u16 = 60;
/// Maximum allowed wireless idle sleep timer in seconds.
pub const MAX_IDLE_SECONDS: u16 = 900;

/// Minimum allowed raw low-battery warning threshold (~5%).
pub const MIN_LOW_BATTERY_RAW: u8 = 0x0C;
/// Maximum allowed raw low-battery warning threshold (~25%).
pub const MAX_LOW_BATTERY_RAW: u8 = 0x3F;

/// Maximum number of onboard DPI stages supported by Razer mouse firmware.
pub const MAX_DPI_STAGES: usize = 5;

// ============================================================================
// Class 0x00 — Standard Device, Mode, Info & Polling Rate
// ============================================================================

/// Build `00/81` — Get firmware version.
pub const fn get_firmware_version() -> RazerReport {
    RazerReport::new(0x00, 0x81, 0x02)
}

/// Decode `00/81` firmware version response.
pub const fn decode_firmware_version(report: &RazerReport) -> FirmwareVersion {
    FirmwareVersion {
        major: report.arguments[0],
        minor: report.arguments[1],
    }
}

/// Build `00/82` — Get 22-byte ASCII device serial number.
pub const fn get_serial() -> RazerReport {
    RazerReport::new(0x00, 0x82, 0x16)
}

/// Decode `00/82` ASCII serial number response.
pub fn decode_serial(report: &RazerReport) -> String {
    let raw = &report.arguments[..22];
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).trim().to_owned()
}

/// Build `00/84` — Get device mode (`0x00` Normal, `0x03` Driver).
pub const fn get_device_mode() -> RazerReport {
    RazerReport::new(0x00, 0x84, 0x02)
}

/// Build `00/04` — Set device mode (`0x00` Normal or `0x03` Driver; factory mode `0x02` is blocked).
pub fn set_device_mode(mode: DeviceMode) -> RazerReport {
    let mut report = RazerReport::new(0x00, 0x04, 0x02);
    report.arguments[0] = mode.to_byte();
    report.arguments[1] = 0x00;
    report
}

/// Decode `00/84` device mode response.
pub const fn decode_device_mode(report: &RazerReport) -> DeviceMode {
    DeviceMode::from_byte(report.arguments[0])
}

/// Build `00/86` — Get keyboard layout and edition colorway.
pub const fn get_keyboard_info() -> RazerReport {
    RazerReport::new(0x00, 0x86, 0x02)
}

/// Decode `00/86` keyboard layout and edition colorway.
pub const fn decode_keyboard_info(report: &RazerReport) -> (KeyboardLayout, EditionColor) {
    (
        KeyboardLayout::from_byte(report.arguments[0]),
        EditionColor::from_byte(report.arguments[1]),
    )
}

/// Build `00/85` — Get classic polling rate (125 / 500 / 1000 Hz).
pub const fn get_polling_rate_classic() -> RazerReport {
    RazerReport::new(0x00, 0x85, 0x01)
}

/// Build `00/05` — Set classic polling rate (125 / 500 / 1000 Hz).
pub fn set_polling_rate_classic(rate: PollingRate) -> Result<RazerReport> {
    let code = rate.to_classic_byte()?;
    let mut report = RazerReport::new(0x00, 0x05, 0x01);
    report.arguments[0] = code;
    Ok(report)
}

/// Decode `00/85` classic polling rate response.
pub fn decode_polling_rate_classic(report: &RazerReport) -> Result<PollingRate> {
    PollingRate::from_classic_byte(report.arguments[0])
}

/// Build `00/C0` — Get HyperPolling v2 rate (125–8000 Hz).
pub const fn get_polling_rate_v2() -> RazerReport {
    RazerReport::new(0x00, 0xC0, 0x01)
}

/// Build `00/40` — Set HyperPolling v2 rate (`storage_arg`: `0x00` or `0x01` for dual-write mice).
pub fn set_polling_rate_v2(rate: PollingRate, storage_arg: u8) -> RazerReport {
    let mut report = RazerReport::new(0x00, 0x40, 0x02);
    report.arguments[0] = storage_arg;
    report.arguments[1] = rate.to_hyperpolling_byte();
    report
}

/// Decode `00/C0` HyperPolling v2 rate response.
pub fn decode_polling_rate_v2(report: &RazerReport) -> Result<PollingRate> {
    PollingRate::from_hyperpolling_byte(report.arguments[1])
}

// ============================================================================
// Class 0x04 — Mouse DPI & Multi-Stage DPI
// ============================================================================

/// Build `04/85` — Get current mouse DPI X/Y.
pub fn get_dpi_xy(storage: Storage) -> RazerReport {
    let mut report = RazerReport::new(0x04, 0x85, 0x07);
    report.arguments[0] = storage.to_byte();
    report
}

/// Build `04/05` — Set mouse DPI X/Y, safely clamped to `100..=50_000`.
pub fn set_dpi_xy(storage: Storage, dpi: DpiValue) -> RazerReport {
    let clamped = dpi.clamp(100, 50_000);
    let xb = clamped.x.to_be_bytes();
    let yb = clamped.y.to_be_bytes();
    let mut report = RazerReport::new(0x04, 0x05, 0x07);
    report.arguments[0] = storage.to_byte();
    report.arguments[1] = xb[0];
    report.arguments[2] = xb[1];
    report.arguments[3] = yb[0];
    report.arguments[4] = yb[1];
    report.arguments[5] = 0x00;
    report.arguments[6] = 0x00;
    report
}

/// Decode `04/85` mouse DPI X/Y response.
pub const fn decode_dpi_xy(report: &RazerReport) -> DpiValue {
    DpiValue {
        x: u16::from_be_bytes([report.arguments[1], report.arguments[2]]),
        y: u16::from_be_bytes([report.arguments[3], report.arguments[4]]),
    }
}

/// Build `04/86` — Get onboard DPI stages (up to 5).
pub fn get_dpi_stages(storage: Storage) -> RazerReport {
    let mut report = RazerReport::new(0x04, 0x86, 0x26);
    report.arguments[0] = storage.to_byte();
    report
}

/// Build `04/06` — Set onboard DPI stages (`1..=5` stages, 1-based `active_stage`).
pub fn set_dpi_stages(storage: Storage, stages: &DpiStages) -> Result<RazerReport> {
    if stages.stages.is_empty() || stages.stages.len() > MAX_DPI_STAGES {
        return Err(ProtocolError::InvalidParameter {
            field: "dpi_stages",
            reason: format!(
                "stage count must be between 1 and {MAX_DPI_STAGES}, got {}",
                stages.stages.len()
            ),
        });
    }

    let count = u8::try_from(stages.stages.len()).unwrap_or(5);
    let active = stages.active_stage.clamp(1, count);

    let mut report = RazerReport::new(0x04, 0x06, 0x26);
    report.arguments[0] = storage.to_byte();
    report.arguments[1] = active;
    report.arguments[2] = count;

    for (idx, dpi) in stages.stages.iter().enumerate() {
        let clamped = dpi.clamp(100, 50_000);
        let xb = clamped.x.to_be_bytes();
        let yb = clamped.y.to_be_bytes();
        let offset = 3 + idx * 7;
        report.arguments[offset] = u8::try_from(idx).unwrap_or(0);
        report.arguments[offset + 1] = xb[0];
        report.arguments[offset + 2] = xb[1];
        report.arguments[offset + 3] = yb[0];
        report.arguments[offset + 4] = yb[1];
        report.arguments[offset + 5] = 0x00;
        report.arguments[offset + 6] = 0x00;
    }

    Ok(report)
}

/// Decode `04/86` onboard DPI stages response.
pub fn decode_dpi_stages(report: &RazerReport) -> DpiStages {
    let active_stage = report.arguments[1];
    let count = usize::from(report.arguments[2]).min(MAX_DPI_STAGES);
    let mut stages = Vec::with_capacity(count);
    for idx in 0..count {
        let offset = 3 + idx * 7;
        let x = u16::from_be_bytes([report.arguments[offset + 1], report.arguments[offset + 2]]);
        let y = u16::from_be_bytes([report.arguments[offset + 3], report.arguments[offset + 4]]);
        stages.push(DpiValue { x, y });
    }
    DpiStages {
        active_stage,
        stages,
    }
}

// ============================================================================
// Class 0x07 — Battery, Power Management & Wireless Dongle
// ============================================================================

/// Build `07/80` — Get battery level (`arg[1]` in `0..=255`).
pub const fn get_battery_level() -> RazerReport {
    RazerReport::new(0x07, 0x80, 0x02)
}

/// Build `07/84` — Get charging state (`arg[1]` = `0` discharging, `1` charging).
pub const fn get_charging_status() -> RazerReport {
    RazerReport::new(0x07, 0x84, 0x02)
}

/// Combine `07/80` and `07/84` responses into a [`BatteryStatus`].
pub fn decode_battery_status(level_resp: &RazerReport, charge_resp: &RazerReport) -> BatteryStatus {
    BatteryStatus::from_raw(level_resp.arguments[1], charge_resp.arguments[1] != 0)
}

/// Build `07/83` — Get idle power-save sleep timer in seconds.
pub const fn get_idle_time() -> RazerReport {
    RazerReport::new(0x07, 0x83, 0x02)
}

/// Build `07/03` — Set idle sleep timer in seconds (clamped to `60..=900`).
pub fn set_idle_time(seconds: u16) -> RazerReport {
    let clamped = seconds.clamp(MIN_IDLE_SECONDS, MAX_IDLE_SECONDS);
    let bytes = clamped.to_be_bytes();
    let mut report = RazerReport::new(0x07, 0x03, 0x02);
    report.arguments[0] = bytes[0];
    report.arguments[1] = bytes[1];
    report
}

/// Decode `07/83` idle sleep timer response in seconds.
pub const fn decode_idle_time(report: &RazerReport) -> u16 {
    u16::from_be_bytes([report.arguments[0], report.arguments[1]])
}

/// Build `07/81` — Get low-battery warning threshold byte (`0x0C..=0x3F`).
pub const fn get_low_battery_threshold() -> RazerReport {
    RazerReport::new(0x07, 0x81, 0x01)
}

/// Build `07/01` — Set low-battery warning threshold (clamped to `0x0C..=0x3F`, ~5%–25%).
pub fn set_low_battery_threshold(raw_threshold: u8) -> RazerReport {
    let mut report = RazerReport::new(0x07, 0x01, 0x01);
    report.arguments[0] = raw_threshold.clamp(MIN_LOW_BATTERY_RAW, MAX_LOW_BATTERY_RAW);
    report
}

/// Convert a low-battery percentage (`5..=25`) to its Razer wire byte (`0x0C..=0x3F`).
pub fn low_battery_percent_to_raw(percent: u8) -> u8 {
    let clamped = percent.clamp(5, 25);
    let raw = u8::try_from(u16::from(clamped) * 255 / 100).unwrap_or(MAX_LOW_BATTERY_RAW);
    raw.clamp(MIN_LOW_BATTERY_RAW, MAX_LOW_BATTERY_RAW)
}

/// Build `07/82` — Get charging dock brightness (`0..=255`).
pub const fn get_dock_brightness() -> RazerReport {
    RazerReport::new(0x07, 0x82, 0x01)
}

/// Build `07/02` — Set charging dock brightness (`0..=255`).
pub fn set_dock_brightness(brightness: u8) -> RazerReport {
    let mut report = RazerReport::new(0x07, 0x02, 0x01);
    report.arguments[0] = brightness;
    report
}

/// Build `07/90` — Get HyperPolling Wireless Dongle indicator LED mode.
pub const fn get_dongle_led_mode() -> RazerReport {
    RazerReport::new(0x07, 0x90, 0x01)
}

/// Build `07/10` — Set HyperPolling Wireless Dongle indicator LED mode.
pub fn set_dongle_led_mode(mode: DongleLedMode) -> RazerReport {
    let mut report = RazerReport::new(0x07, 0x10, 0x01);
    report.arguments[0] = mode.to_byte();
    report
}

// ============================================================================
// Class 0x0F — Extended Matrix Chroma Lighting (Modern Keyboards, Mice, Mats)
// ============================================================================

/// Build `0F/02` — Set Extended Matrix lighting effect.
#[allow(clippy::too_many_lines)]
pub fn extended_matrix_effect(
    storage: Storage,
    led: LedId,
    effect: &LightingEffect,
) -> RazerReport {
    let base = |arg_size: u8, effect_id: u8| {
        let mut r = RazerReport::new(0x0F, 0x02, arg_size);
        r.arguments[0] = storage.to_byte();
        r.arguments[1] = led.to_byte();
        r.arguments[2] = effect_id;
        r
    };

    match effect {
        LightingEffect::Off => base(0x06, 0x00),
        LightingEffect::Static { color } => {
            let mut r = base(0x09, 0x01);
            r.arguments[5] = 0x01;
            r.arguments[6] = color.r;
            r.arguments[7] = color.g;
            r.arguments[8] = color.b;
            r
        }
        LightingEffect::BreathingRandom => base(0x06, 0x02),
        LightingEffect::BreathingSingle { color } => {
            let mut r = base(0x09, 0x02);
            r.arguments[3] = 0x01;
            r.arguments[5] = 0x01;
            r.arguments[6] = color.r;
            r.arguments[7] = color.g;
            r.arguments[8] = color.b;
            r
        }
        LightingEffect::BreathingDual { primary, secondary } => {
            let mut r = base(0x0C, 0x02);
            r.arguments[3] = 0x02;
            r.arguments[5] = 0x02;
            r.arguments[6] = primary.r;
            r.arguments[7] = primary.g;
            r.arguments[8] = primary.b;
            r.arguments[9] = secondary.r;
            r.arguments[10] = secondary.g;
            r.arguments[11] = secondary.b;
            r
        }
        LightingEffect::Spectrum => base(0x06, 0x03),
        LightingEffect::Wave { direction, speed } => {
            let mut r = base(0x06, 0x04);
            r.arguments[3] = direction.to_byte();
            r.arguments[4] = (*speed).max(1);
            r
        }
        LightingEffect::Reactive { speed, color } => {
            let mut r = base(0x09, 0x05);
            r.arguments[4] = (*speed).clamp(1, 4);
            r.arguments[5] = 0x01;
            r.arguments[6] = color.r;
            r.arguments[7] = color.g;
            r.arguments[8] = color.b;
            r
        }
        LightingEffect::StarlightRandom { speed } => {
            let mut r = base(0x06, 0x07);
            r.arguments[4] = (*speed).clamp(1, 3);
            r
        }
        LightingEffect::StarlightSingle { speed, color } => {
            let mut r = base(0x09, 0x07);
            r.arguments[3] = 0x01;
            r.arguments[4] = (*speed).clamp(1, 3);
            r.arguments[5] = 0x01;
            r.arguments[6] = color.r;
            r.arguments[7] = color.g;
            r.arguments[8] = color.b;
            r
        }
        LightingEffect::StarlightDual {
            speed,
            primary,
            secondary,
        } => {
            let mut r = base(0x0C, 0x07);
            r.arguments[3] = 0x02;
            r.arguments[4] = (*speed).clamp(1, 3);
            r.arguments[5] = 0x02;
            r.arguments[6] = primary.r;
            r.arguments[7] = primary.g;
            r.arguments[8] = primary.b;
            r.arguments[9] = secondary.r;
            r.arguments[10] = secondary.g;
            r.arguments[11] = secondary.b;
            r
        }
        LightingEffect::CustomFrame => {
            let mut r = RazerReport::new(0x0F, 0x02, 0x0C);
            r.arguments[0] = 0x00;
            r.arguments[1] = 0x00;
            r.arguments[2] = 0x08;
            r
        }
        LightingEffect::Wheel { direction, speed } => {
            let mut r = base(0x06, 0x0A);
            r.arguments[3] = direction.to_byte();
            r.arguments[4] = (*speed).max(1);
            r
        }
    }
}

/// Build `0F/03` — Write one row of per-LED RGB colors into the Extended Matrix custom frame.
pub fn extended_matrix_custom_frame_row(
    row: u8,
    start_col: u8,
    colors: &[Rgb],
) -> Result<RazerReport> {
    if colors.is_empty() {
        return Err(ProtocolError::InvalidParameter {
            field: "colors",
            reason: "custom frame row must contain at least one RGB LED".to_owned(),
        });
    }
    let byte_len = colors.len() * 3;
    if 5 + byte_len > MAX_ARGUMENTS {
        return Err(ProtocolError::PayloadTooLarge {
            max: MAX_ARGUMENTS - 5,
            actual: byte_len,
        });
    }

    let stop_col = start_col.saturating_add(u8::try_from(colors.len() - 1).unwrap_or(0));
    let data_size = u8::try_from(5 + byte_len).unwrap_or(0x47);
    let mut r = RazerReport::new(0x0F, 0x03, data_size);
    r.arguments[2] = row;
    r.arguments[3] = start_col;
    r.arguments[4] = stop_col;
    for (idx, rgb) in colors.iter().enumerate() {
        let base = 5 + idx * 3;
        r.arguments[base] = rgb.r;
        r.arguments[base + 1] = rgb.g;
        r.arguments[base + 2] = rgb.b;
    }
    Ok(r)
}

/// Build `0F/04` — Set Extended Matrix brightness (`0..=255`).
pub fn extended_matrix_set_brightness(storage: Storage, led: LedId, brightness: u8) -> RazerReport {
    let mut r = RazerReport::new(0x0F, 0x04, 0x03);
    r.arguments[0] = storage.to_byte();
    r.arguments[1] = led.to_byte();
    r.arguments[2] = brightness;
    r
}

/// Build `0F/84` — Get Extended Matrix brightness (`0..=255` returned in `arg[2]`).
pub fn extended_matrix_get_brightness(storage: Storage, led: LedId) -> RazerReport {
    let mut r = RazerReport::new(0x0F, 0x84, 0x03);
    r.arguments[0] = storage.to_byte();
    r.arguments[1] = led.to_byte();
    r
}

/// Decode `0F/84` or `03/83` brightness response.
pub const fn decode_brightness(report: &RazerReport) -> u8 {
    report.arguments[2]
}

/// Build `0F/80` — Query onboard lighting regions (`[led, _, _, rows, cols]`).
pub const fn extended_matrix_get_regions() -> RazerReport {
    RazerReport::new(0x0F, 0x80, 0x50)
}

/// Decode `0F/80` lighting region list.
pub fn decode_lighting_regions(report: &RazerReport) -> Vec<LightingRegion> {
    let mut regions = Vec::new();
    let limit = usize::from(report.data_size).min(MAX_ARGUMENTS);
    let mut offset = 0;
    while offset + 5 <= limit {
        let led = report.arguments[offset];
        let rows = report.arguments[offset + 3];
        let cols = report.arguments[offset + 4];
        if led == 0 && rows == 0 && cols == 0 {
            break;
        }
        regions.push(LightingRegion {
            led_id: LedId::from_byte(led),
            rows,
            cols,
        });
        offset += 5;
    }
    regions
}

// ============================================================================
// Class 0x03 — Standard Matrix, Mouse Extended Matrix & Classic LED Commands
// ============================================================================

/// Build `03/0A` — Standard Matrix effect (older Chroma keyboards and Firefly mats).
pub fn standard_matrix_effect(effect: &LightingEffect) -> RazerReport {
    let base = |arg_size: u8, effect_id: u8| {
        let mut r = RazerReport::new(0x03, 0x0A, arg_size);
        r.arguments[0] = effect_id;
        r
    };

    match effect {
        LightingEffect::Off => base(0x01, 0x00),
        LightingEffect::Wave { direction, .. } | LightingEffect::Wheel { direction, .. } => {
            let mut r = base(0x02, 0x01);
            r.arguments[1] = direction.to_byte();
            r
        }
        LightingEffect::Reactive { speed, color } => {
            let mut r = base(0x05, 0x02);
            r.arguments[1] = (*speed).clamp(1, 4);
            r.arguments[2] = color.r;
            r.arguments[3] = color.g;
            r.arguments[4] = color.b;
            r
        }
        LightingEffect::BreathingRandom => {
            let mut r = base(0x08, 0x03);
            r.arguments[1] = 0x03;
            r
        }
        LightingEffect::BreathingSingle { color } => {
            let mut r = base(0x08, 0x03);
            r.arguments[1] = 0x01;
            r.arguments[2] = color.r;
            r.arguments[3] = color.g;
            r.arguments[4] = color.b;
            r
        }
        LightingEffect::BreathingDual { primary, secondary } => {
            let mut r = base(0x08, 0x03);
            r.arguments[1] = 0x02;
            r.arguments[2] = primary.r;
            r.arguments[3] = primary.g;
            r.arguments[4] = primary.b;
            r.arguments[5] = secondary.r;
            r.arguments[6] = secondary.g;
            r.arguments[7] = secondary.b;
            r
        }
        LightingEffect::Spectrum => base(0x01, 0x04),
        LightingEffect::CustomFrame => {
            let mut r = base(0x02, 0x05);
            r.arguments[1] = Storage::VarStore.to_byte();
            r
        }
        LightingEffect::Static { color } => {
            let mut r = base(0x04, 0x06);
            r.arguments[1] = color.r;
            r.arguments[2] = color.g;
            r.arguments[3] = color.b;
            r
        }
        LightingEffect::StarlightRandom { speed } => {
            let mut r = base(0x01, 0x19);
            r.arguments[1] = 0x03;
            r.arguments[2] = (*speed).clamp(1, 3);
            r
        }
        LightingEffect::StarlightSingle { speed, color } => {
            let mut r = base(0x01, 0x19);
            r.arguments[1] = 0x01;
            r.arguments[2] = (*speed).clamp(1, 3);
            r.arguments[3] = color.r;
            r.arguments[4] = color.g;
            r.arguments[5] = color.b;
            r
        }
        LightingEffect::StarlightDual {
            speed,
            primary,
            secondary,
        } => {
            let mut r = base(0x01, 0x19);
            r.arguments[1] = 0x02;
            r.arguments[2] = (*speed).clamp(1, 3);
            r.arguments[3] = primary.r;
            r.arguments[4] = primary.g;
            r.arguments[5] = primary.b;
            r.arguments[6] = secondary.r;
            r.arguments[7] = secondary.g;
            r.arguments[8] = secondary.b;
            r
        }
    }
}

/// Build `03/0D` — Mouse Extended Matrix lighting effect (DeathAdder Elite, Mamba, etc.).
pub fn mouse_extended_matrix_effect(
    storage: Storage,
    led: LedId,
    effect: &LightingEffect,
) -> RazerReport {
    let base = |arg_size: u8, effect_id: u8| {
        let mut r = RazerReport::new(0x03, 0x0D, arg_size);
        r.arguments[0] = storage.to_byte();
        r.arguments[1] = led.to_byte();
        r.arguments[2] = effect_id;
        r
    };

    match effect {
        LightingEffect::Off => base(0x03, 0x00),
        LightingEffect::Reactive { speed, color } => {
            let mut r = base(0x07, 0x02);
            r.arguments[3] = (*speed).clamp(1, 4);
            r.arguments[4] = color.r;
            r.arguments[5] = color.g;
            r.arguments[6] = color.b;
            r
        }
        LightingEffect::BreathingRandom => {
            let mut r = base(0x0A, 0x03);
            r.arguments[3] = 0x03;
            r
        }
        LightingEffect::BreathingSingle { color } => {
            let mut r = base(0x0A, 0x03);
            r.arguments[3] = 0x01;
            r.arguments[4] = color.r;
            r.arguments[5] = color.g;
            r.arguments[6] = color.b;
            r
        }
        LightingEffect::BreathingDual { primary, secondary } => {
            let mut r = base(0x0A, 0x03);
            r.arguments[3] = 0x02;
            r.arguments[4] = primary.r;
            r.arguments[5] = primary.g;
            r.arguments[6] = primary.b;
            r.arguments[7] = secondary.r;
            r.arguments[8] = secondary.g;
            r.arguments[9] = secondary.b;
            r
        }
        LightingEffect::Static { color } => {
            let mut r = base(0x06, 0x06);
            r.arguments[3] = color.r;
            r.arguments[4] = color.g;
            r.arguments[5] = color.b;
            r
        }
        _ => base(0x03, 0x04), // Spectrum fallback for effects unsupported on 03/0D mice
    }
}

/// Build `03/00` — Set Classic LED on/off state (e.g., Game Mode LED `0x08`).
pub fn classic_set_led_state(storage: Storage, led: LedId, on: bool) -> RazerReport {
    let mut r = RazerReport::new(0x03, 0x00, 0x03);
    r.arguments[0] = storage.to_byte();
    r.arguments[1] = led.to_byte();
    r.arguments[2] = u8::from(on);
    r
}

/// Build `03/80` — Get Classic LED on/off state.
pub fn classic_get_led_state(storage: Storage, led: LedId) -> RazerReport {
    let mut r = RazerReport::new(0x03, 0x80, 0x03);
    r.arguments[0] = storage.to_byte();
    r.arguments[1] = led.to_byte();
    r
}

/// Build `03/01` — Set Classic LED RGB color.
pub fn classic_set_led_rgb(storage: Storage, led: LedId, color: Rgb) -> RazerReport {
    let mut r = RazerReport::new(0x03, 0x01, 0x05);
    r.arguments[0] = storage.to_byte();
    r.arguments[1] = led.to_byte();
    r.arguments[2] = color.r;
    r.arguments[3] = color.g;
    r.arguments[4] = color.b;
    r
}

/// Build `03/03` — Set Classic LED brightness (`0..=255`).
pub fn classic_set_led_brightness(storage: Storage, led: LedId, brightness: u8) -> RazerReport {
    let mut r = RazerReport::new(0x03, 0x03, 0x03);
    r.arguments[0] = storage.to_byte();
    r.arguments[1] = led.to_byte();
    r.arguments[2] = brightness;
    r
}

/// Build `03/83` — Get Classic LED brightness (`0..=255`).
pub fn classic_get_led_brightness(storage: Storage, led: LedId) -> RazerReport {
    let mut r = RazerReport::new(0x03, 0x83, 0x03);
    r.arguments[0] = storage.to_byte();
    r.arguments[1] = led.to_byte();
    r
}

// ============================================================================
// Class 0x02 — Scroll Wheel, Keyboard Controls & Onboard Key/Button Mapping
// ============================================================================

/// Build `02/14` — Set Basilisk V3 scroll wheel mode (Tactile vs Free-Spin).
pub fn set_scroll_mode(mode: ScrollMode) -> RazerReport {
    let mut r = RazerReport::new(0x02, 0x14, 0x02);
    r.arguments[0] = Storage::VarStore.to_byte();
    r.arguments[1] = mode.to_byte();
    r
}

/// Build `02/94` — Get scroll wheel mode.
pub fn get_scroll_mode() -> RazerReport {
    let mut r = RazerReport::new(0x02, 0x94, 0x02);
    r.arguments[0] = Storage::VarStore.to_byte();
    r
}

/// Decode `02/94` scroll wheel mode response.
pub const fn decode_scroll_mode(report: &RazerReport) -> ScrollMode {
    ScrollMode::from_byte(report.arguments[1])
}

/// Build `02/16` — Enable or disable scroll wheel acceleration.
pub fn set_scroll_acceleration(enabled: bool) -> RazerReport {
    let mut r = RazerReport::new(0x02, 0x16, 0x02);
    r.arguments[0] = Storage::VarStore.to_byte();
    r.arguments[1] = u8::from(enabled);
    r
}

/// Build `02/96` — Get scroll wheel acceleration state.
pub fn get_scroll_acceleration() -> RazerReport {
    let mut r = RazerReport::new(0x02, 0x96, 0x02);
    r.arguments[0] = Storage::VarStore.to_byte();
    r
}

/// Build `02/17` — Enable or disable Smart-Reel automatic free-spin clutch.
pub fn set_scroll_smart_reel(enabled: bool) -> RazerReport {
    let mut r = RazerReport::new(0x02, 0x17, 0x02);
    r.arguments[0] = Storage::VarStore.to_byte();
    r.arguments[1] = u8::from(enabled);
    r
}

/// Build `02/97` — Get Smart-Reel state.
pub fn get_scroll_smart_reel() -> RazerReport {
    let mut r = RazerReport::new(0x02, 0x97, 0x02);
    r.arguments[0] = Storage::VarStore.to_byte();
    r
}

/// Decode boolean state from `02/96` or `02/97`.
pub const fn decode_bool_arg1(report: &RazerReport) -> bool {
    report.arguments[1] != 0
}

/// Build `02/06` — Toggle whether F1–F12 default to media/Fn actions.
pub fn set_fn_key_toggle(fn_primary: bool) -> RazerReport {
    let mut r = RazerReport::new(0x02, 0x06, 0x02);
    r.arguments[0] = 0x00;
    r.arguments[1] = u8::from(fn_primary);
    r
}

/// Build `02/02` & `02/15` pair — Set keyswitch debounce optimization (Typing vs Gaming).
pub fn set_keyswitch_optimization(mode: KeyswitchMode) -> (RazerReport, RazerReport) {
    let mut cmd1 = RazerReport::new(0x02, 0x02, 0x04);
    let mut cmd2 = RazerReport::new(0x02, 0x15, 0x05);
    cmd2.arguments[0] = Storage::VarStore.to_byte();

    if matches!(mode, KeyswitchMode::Typing) {
        cmd1.arguments[1] = 0x14;
        cmd1.arguments[3] = 0x28;
        cmd2.arguments[2] = 0x14;
        cmd2.arguments[4] = 0x28;
    }

    (cmd1, cmd2)
}

/// Build `02/8D` (keyboard) or `02/8C` (mouse) — Read an onboard key/button mapping.
pub fn get_key_mapping(is_mouse: bool, profile: u8, key_id: u8, layer: KeyLayer) -> RazerReport {
    let cmd = if is_mouse { 0x8C } else { 0x8D };
    let mut r = RazerReport::new(0x02, cmd, 0x0A);
    r.arguments[0] = profile;
    r.arguments[1] = key_id;
    r.arguments[2] = layer.to_byte();
    r
}

/// Build `02/0D` (keyboard) or `02/0C` (mouse) — Write an onboard key/button mapping.
pub fn set_key_mapping(is_mouse: bool, mapping: &KeyMapping) -> Result<RazerReport> {
    let (fn_id, data) = mapping.function.to_wire();
    if data.len() > 5 {
        return Err(ProtocolError::PayloadTooLarge {
            max: 5,
            actual: data.len(),
        });
    }
    let cmd = if is_mouse { 0x0C } else { 0x0D };
    let size = if is_mouse { 0x0A } else { 0x50 };
    let mut r = RazerReport::new(0x02, cmd, size);
    r.arguments[0] = mapping.profile;
    r.arguments[1] = mapping.key_id;
    r.arguments[2] = mapping.layer.to_byte();
    r.arguments[3] = fn_id;
    r.arguments[4] = u8::try_from(data.len()).unwrap_or(0);
    for (idx, &byte) in data.iter().enumerate() {
        r.arguments[5 + idx] = byte;
    }
    Ok(r)
}

/// Decode `02/8D` or `02/8C` key/button mapping response.
pub fn decode_key_mapping(report: &RazerReport) -> KeyMapping {
    let profile = report.arguments[0];
    let key_id = report.arguments[1];
    let layer = KeyLayer::from_byte(report.arguments[2]);
    let fn_id = report.arguments[3];
    let len = usize::from(report.arguments[4]).min(5);
    let function = KeyFunction::from_wire(fn_id, &report.arguments[5..5 + len]);
    KeyMapping {
        profile,
        key_id,
        layer,
        function,
    }
}

/// Build `02/84` — List onboard remappable mouse button IDs.
pub const fn list_mouse_buttons() -> RazerReport {
    RazerReport::new(0x02, 0x84, 0x50)
}

/// Decode `02/84` remappable mouse button ID list.
pub fn decode_mouse_buttons(report: &RazerReport) -> Vec<u8> {
    let count = usize::from(report.arguments[0]).min(MAX_ARGUMENTS - 1);
    report.arguments[1..=count].to_vec()
}

// ============================================================================
// Class 0x05 — Onboard Profile Discovery
// ============================================================================

/// Build `05/8A` — Query maximum number of onboard profiles.
pub const fn get_max_profiles() -> RazerReport {
    RazerReport::new(0x05, 0x8A, 0x01)
}

/// Build `05/80` — Query active onboard profile count.
pub const fn get_profile_count() -> RazerReport {
    RazerReport::new(0x05, 0x80, 0x01)
}

/// Build `05/84` — Query currently active onboard profile ID.
pub const fn get_active_profile() -> RazerReport {
    RazerReport::new(0x05, 0x84, 0x01)
}
