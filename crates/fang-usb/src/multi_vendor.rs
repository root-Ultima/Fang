//! Zero-allocation live USB HID protocol drivers for non-Razer ecosystems:
//!
//! - **Logitech HID++ 2.0** (`0x046D`, usage page `0xFF00`): multi-slot receiver discovery
//!   (`0xFF`, `0x01..=0x06`), Unified/Legacy Battery (`0x1004`/`0x1000`), Adjustable DPI (`0x2201`),
//!   Extended/Classic Report Rate (`0x8061` up to 8000 Hz / `0x8060`), Keyboard Brightness (`0x8040`),
//!   and RGB Effects (`0x8071`/`0x8070`).
//! - **QMK / VIA V3 Raw HID** (any VID/PID with usage page `0xFF60`, usage `0x0061`):
//!   protocol version probe (`0x01`), RGB Matrix (`0x03`) / `RGBLight` (`0x02`) brightness,
//!   effect, and 8-bit QMK HSV color control with EEPROM persistence (`0x09`).
//! - **`SteelSeries` 64-Byte HID** (`0x1038`, usage page `0xFFC0`): live wireless/wired battery
//!   telemetry and USB polling rate writes for Aerox and Rival wireless mice.
//! - **Corsair Bragi HID** (`0x1B1C`, usage page `0xFF42`): 64-byte direct (`0x08`) and SLIPSTREAM
//!   dongle (`0x09`) property reads/writes for battery (`0x0F`/`0x10`), brightness (`0x02`), and
//!   USB polling rate (`0x01`).
//! - **Elgato Stream Deck HID** (`0x0FD9`): Gen 2+ (`0x03/0x08` brightness, `0x03/0x05` LCD color fill)
//!   and Gen 1 legacy (`0x05/0x55/0xAA/0xD1/0x01`) backlight control.
//! - **Sony `DualSense` & `DualShock` 4 HID** (`0x054C`): live USB battery/charging telemetry (`0x01`)
//!   and Lightbar RGB control (`0x02` on `DualSense` / Edge, `0x05` on `DualShock` 4).

use fang_hw::VendorProtocol;
use fang_wire::{BatteryStatus, DpiValue, LightingEffect, PollingRate, Rgb};

use crate::error::{HidError, Result};
use crate::transport::{DiscoveredDevice, HidDeviceHandle};

const HIDPP_SHORT_REPORT: u8 = 0x10;
const HIDPP_LONG_REPORT: u8 = 0x11;
const HIDPP_SW_ID: u8 = 0x0A;
const HIDPP_TIMEOUT_MS: i32 = 120;
const HIDPP_DEV_INDICES: [u8; 7] = [0xFF, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06];

const HIDPP_FEAT_UNIFIED_BATTERY: u16 = 0x1004;
const HIDPP_FEAT_LEGACY_BATTERY: u16 = 0x1000;
const HIDPP_FEAT_ADJUSTABLE_DPI: u16 = 0x2201;
const HIDPP_FEAT_BRIGHTNESS_CONTROL: u16 = 0x8040;
const HIDPP_FEAT_REPORT_RATE: u16 = 0x8060;
const HIDPP_FEAT_EXTENDED_REPORT_RATE: u16 = 0x8061;
const HIDPP_FEAT_RGB_EFFECTS: u16 = 0x8071;
const HIDPP_FEAT_COLOR_LED_EFFECTS: u16 = 0x8070;

const VIA_CMD_PROTOCOL_VERSION: u8 = 0x01;
const VIA_CMD_CUSTOM_SET_VALUE: u8 = 0x07;
const VIA_CMD_CUSTOM_GET_VALUE: u8 = 0x08;
const VIA_CMD_CUSTOM_SAVE: u8 = 0x09;
const VIA_CH_RGBLIGHT: u8 = 0x02;
const VIA_CH_RGB_MATRIX: u8 = 0x03;
const VIA_VAL_BRIGHTNESS: u8 = 0x01;
const VIA_VAL_EFFECT: u8 = 0x02;
const VIA_VAL_COLOR: u8 = 0x04;
const VIA_TIMEOUT_MS: i32 = 120;

const SS_TIMEOUT_MS: i32 = 120;

const BRAGI_ROUTE_DIRECT: u8 = 0x08;
const BRAGI_ROUTE_CHILD_1: u8 = 0x09;
const BRAGI_CMD_SET: u8 = 0x01;
const BRAGI_CMD_GET: u8 = 0x02;
const BRAGI_PROP_POLLING_RATE: u8 = 0x01;
const BRAGI_PROP_BRIGHTNESS: u8 = 0x02;
const BRAGI_PROP_BATTERY_LEVEL: u8 = 0x0F;
const BRAGI_PROP_CHARGE_STATE: u8 = 0x10;
const BRAGI_TIMEOUT_MS: i32 = 120;

const SONY_VID: u16 = 0x054C;
const SONY_TIMEOUT_MS: i32 = 120;

/// Returns `true` when Fang has a live wire-protocol read/write driver for `protocol`.
#[must_use]
pub const fn supports_live_protocol(protocol: VendorProtocol) -> bool {
    matches!(
        protocol,
        VendorProtocol::Razer90Byte
            | VendorProtocol::HidPlusPlus
            | VendorProtocol::QmkVia
            | VendorProtocol::SteelSeries
            | VendorProtocol::CorsairCue
            | VendorProtocol::Elgato
            | VendorProtocol::GamepadHid
            | VendorProtocol::AsusRog
            | VendorProtocol::GigabyteRgbFusion
    )
}

/// Convert 24-bit sRGB into QMK's 8-bit `(hue, saturation)` space (`0..=255`).
#[must_use]
pub fn rgb_to_qmk_hs(rgb: Rgb) -> (u8, u8) {
    let r = u16::from(rgb.r);
    let g = u16::from(rgb.g);
    let b = u16::from(rgb.b);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    if max == 0 || delta == 0 {
        return (0, 0);
    }
    let sat = ((delta * 255) / max).min(255) as u8;
    // Map 0..360 deg onto 0..255 (each 60 deg sector spans 42.5 steps).
    let hue_i32 = if max == r {
        let diff = i32::from(g) - i32::from(b);
        ((diff * 43) / i32::from(delta)).rem_euclid(255)
    } else if max == g {
        let diff = i32::from(b) - i32::from(r);
        (85 + (diff * 43) / i32::from(delta)).rem_euclid(255)
    } else {
        let diff = i32::from(r) - i32::from(g);
        (170 + (diff * 43) / i32::from(delta)).rem_euclid(255)
    };
    (u8::try_from(hue_i32).unwrap_or(0), sat)
}

// ── Logitech HID++ 2.0 ──────────────────────────────────────────────────────────────

fn hidpp_exchange(
    handle: &dyn HidDeviceHandle,
    dev_idx: u8,
    feat_idx: u8,
    func_id: u8,
    params: &[u8],
) -> Result<[u8; 20]> {
    let mut out = [0u8; 20];
    let use_long = params.len() > 3;
    out[0] = if use_long {
        HIDPP_LONG_REPORT
    } else {
        HIDPP_SHORT_REPORT
    };
    out[1] = dev_idx;
    out[2] = feat_idx;
    out[3] = ((func_id & 0x0F) << 4) | (HIDPP_SW_ID & 0x0F);
    let copy_len = params.len().min(if use_long { 16 } else { 3 });
    out[4..4 + copy_len].copy_from_slice(&params[..copy_len]);

    let write_slice = if use_long { &out[..20] } else { &out[..7] };
    handle.write(write_slice)?;

    let mut resp = [0u8; 20];
    for _ in 0..6 {
        let n = handle.read_timeout(&mut resp, HIDPP_TIMEOUT_MS)?;
        if n < 7 {
            continue;
        }
        // HID++ 2.0 error frame has feature index 0xFF.
        if resp[1] == dev_idx && resp[2] == 0xFF && resp[3] == feat_idx {
            return Err(HidError::Io(format!(
                "HID++ 2.0 error status 0x{:02X} for feature 0x{feat_idx:02X}",
                resp[5]
            )));
        }
        if resp[1] == dev_idx && resp[2] == feat_idx && (resp[3] & 0x0F) == HIDPP_SW_ID {
            return Ok(resp);
        }
    }
    Err(HidError::Io("HID++ 2.0 exchange timed out".to_owned()))
}

fn hidpp_resolve_feature(handle: &dyn HidDeviceHandle, feature_id: u16) -> Option<(u8, u8)> {
    let [hi, lo] = feature_id.to_be_bytes();
    for dev_idx in HIDPP_DEV_INDICES {
        if let Ok(resp) = hidpp_exchange(handle, dev_idx, 0x00, 0x00, &[hi, lo, 0x00])
            && resp[4] != 0
        {
            return Some((dev_idx, resp[4]));
        }
    }
    None
}

/// Read live battery telemetry via Logitech HID++ 2.0 (`0x1004` or `0x1000`).
pub fn hidpp_read_battery(handle: &dyn HidDeviceHandle) -> Result<BatteryStatus> {
    if let Some((dev_idx, feat_idx)) = hidpp_resolve_feature(handle, HIDPP_FEAT_UNIFIED_BATTERY) {
        let resp = hidpp_exchange(handle, dev_idx, feat_idx, 0x01, &[])?;
        let percent = resp[4].min(100);
        let charging = matches!(resp[6], 1 | 2);
        return Ok(BatteryStatus {
            percent,
            charging,
            raw: u8::try_from((u16::from(percent) * 255) / 100).unwrap_or(255),
        });
    }
    if let Some((dev_idx, feat_idx)) = hidpp_resolve_feature(handle, HIDPP_FEAT_LEGACY_BATTERY) {
        let resp = hidpp_exchange(handle, dev_idx, feat_idx, 0x00, &[])?;
        let percent = resp[4].min(100);
        let charging = matches!(resp[6], 1..=3);
        return Ok(BatteryStatus {
            percent,
            charging,
            raw: u8::try_from((u16::from(percent) * 255) / 100).unwrap_or(255),
        });
    }
    Err(HidError::UnsupportedCapability {
        device: "Logitech HID++".to_owned(),
        capability: "battery",
    })
}

/// Read current sensor DPI via Logitech HID++ 2.0 (`0x2201`).
pub fn hidpp_read_dpi(handle: &dyn HidDeviceHandle) -> Result<DpiValue> {
    let (dev_idx, feat_idx) =
        hidpp_resolve_feature(handle, HIDPP_FEAT_ADJUSTABLE_DPI).ok_or_else(|| {
            HidError::UnsupportedCapability {
                device: "Logitech HID++".to_owned(),
                capability: "dpi",
            }
        })?;
    let resp = hidpp_exchange(handle, dev_idx, feat_idx, 0x01, &[0x00])?;
    let dpi = u16::from_be_bytes([resp[5], resp[6]]);
    if dpi == 0 {
        return Err(HidError::Io("HID++ getSensorDpi returned 0".to_owned()));
    }
    Ok(DpiValue::xy(dpi, dpi))
}

/// Write sensor DPI via Logitech HID++ 2.0 (`0x2201`).
pub fn hidpp_set_dpi(handle: &dyn HidDeviceHandle, dpi: DpiValue) -> Result<DpiValue> {
    let (dev_idx, feat_idx) =
        hidpp_resolve_feature(handle, HIDPP_FEAT_ADJUSTABLE_DPI).ok_or_else(|| {
            HidError::UnsupportedCapability {
                device: "Logitech HID++".to_owned(),
                capability: "dpi",
            }
        })?;
    let [hi, lo] = dpi.x.to_be_bytes();
    let _ = hidpp_exchange(handle, dev_idx, feat_idx, 0x02, &[0x00, hi, lo])?;
    Ok(DpiValue::xy(dpi.x, dpi.x))
}

/// Decode a Logitech HID++ `0x8061` extended report rate discriminant (`0..=6` -> `125..=8000 Hz`).
#[must_use]
pub const fn decode_hidpp_extended_polling(code: u8) -> PollingRate {
    match code {
        0 => PollingRate::Hz125,
        1 => PollingRate::Hz250,
        2 => PollingRate::Hz500,
        4 => PollingRate::Hz2000,
        5 => PollingRate::Hz4000,
        6 => PollingRate::Hz8000,
        _ => PollingRate::Hz1000,
    }
}

/// Encode a [`PollingRate`] into a Logitech HID++ `0x8061` extended report rate discriminant (`0..=6`).
#[must_use]
pub const fn encode_hidpp_extended_polling(rate: PollingRate) -> u8 {
    match rate {
        PollingRate::Hz125 => 0,
        PollingRate::Hz250 => 1,
        PollingRate::Hz500 => 2,
        PollingRate::Hz1000 => 3,
        PollingRate::Hz2000 => 4,
        PollingRate::Hz4000 => 5,
        PollingRate::Hz8000 => 6,
    }
}

/// Read USB polling rate via Logitech HID++ 2.0 (`0x8061` up to 8000 Hz, fallback `0x8060`).
pub fn hidpp_read_polling(handle: &dyn HidDeviceHandle) -> Result<PollingRate> {
    if let Some((dev_idx, feat_idx)) =
        hidpp_resolve_feature(handle, HIDPP_FEAT_EXTENDED_REPORT_RATE)
    {
        // Connection type 1 = gaming wireless, 0 = wired USB.
        for conn_type in [1u8, 0u8] {
            if let Ok(resp) = hidpp_exchange(handle, dev_idx, feat_idx, 0x02, &[conn_type]) {
                return Ok(decode_hidpp_extended_polling(resp[4]));
            }
        }
    }
    let (dev_idx, feat_idx) =
        hidpp_resolve_feature(handle, HIDPP_FEAT_REPORT_RATE).ok_or_else(|| {
            HidError::UnsupportedCapability {
                device: "Logitech HID++".to_owned(),
                capability: "polling_rate",
            }
        })?;
    let resp = hidpp_exchange(handle, dev_idx, feat_idx, 0x01, &[])?;
    let hz = match resp[4] {
        2 => 500,
        4 => 250,
        8 => 125,
        _ => 1000,
    };
    Ok(PollingRate::from_hz(hz).unwrap_or(PollingRate::Hz1000))
}

/// Write USB polling rate via Logitech HID++ 2.0 (`0x8061` up to 8000 Hz, fallback `0x8060`).
pub fn hidpp_set_polling(handle: &dyn HidDeviceHandle, rate: PollingRate) -> Result<PollingRate> {
    if let Some((dev_idx, feat_idx)) =
        hidpp_resolve_feature(handle, HIDPP_FEAT_EXTENDED_REPORT_RATE)
    {
        let code = encode_hidpp_extended_polling(rate);
        let _ = hidpp_exchange(handle, dev_idx, feat_idx, 0x03, &[code, 0x00, 0x00])?;
        return Ok(rate);
    }
    let (dev_idx, feat_idx) =
        hidpp_resolve_feature(handle, HIDPP_FEAT_REPORT_RATE).ok_or_else(|| {
            HidError::UnsupportedCapability {
                device: "Logitech HID++".to_owned(),
                capability: "polling_rate",
            }
        })?;
    let interval_ms: u8 = match rate.as_hz() {
        125 => 8,
        250 => 4,
        500 => 2,
        _ => 1,
    };
    let _ = hidpp_exchange(handle, dev_idx, feat_idx, 0x02, &[interval_ms])?;
    Ok(rate)
}

/// Read keyboard backlight brightness (`0..=255`) via Logitech HID++ 2.0 (`0x8040`).
pub fn hidpp_read_brightness(handle: &dyn HidDeviceHandle) -> Result<u8> {
    let (dev_idx, feat_idx) = hidpp_resolve_feature(handle, HIDPP_FEAT_BRIGHTNESS_CONTROL)
        .ok_or_else(|| HidError::UnsupportedCapability {
            device: "Logitech HID++".to_owned(),
            capability: "lighting",
        })?;
    let info = hidpp_exchange(handle, dev_idx, feat_idx, 0x00, &[])?;
    let max_val = u16::from_be_bytes([info[4], info[5]]).max(1);
    let cur = hidpp_exchange(handle, dev_idx, feat_idx, 0x01, &[])?;
    let cur_val = u16::from_be_bytes([cur[4], cur[5]]).min(max_val);
    let scaled = ((u32::from(cur_val) * 255) / u32::from(max_val)).min(255);
    Ok(u8::try_from(scaled).unwrap_or(255))
}

/// Write keyboard backlight brightness (`0..=255`) via Logitech HID++ 2.0 (`0x8040`).
pub fn hidpp_set_brightness(handle: &dyn HidDeviceHandle, brightness: u8) -> Result<u8> {
    let (dev_idx, feat_idx) = hidpp_resolve_feature(handle, HIDPP_FEAT_BRIGHTNESS_CONTROL)
        .ok_or_else(|| HidError::UnsupportedCapability {
            device: "Logitech HID++".to_owned(),
            capability: "lighting",
        })?;
    let info = hidpp_exchange(handle, dev_idx, feat_idx, 0x00, &[])?;
    let max_val = u16::from_be_bytes([info[4], info[5]]).max(1);
    let target =
        u16::try_from((u32::from(brightness) * u32::from(max_val) + 127) / 255).unwrap_or(max_val);
    let [hi, lo] = target.to_be_bytes();
    let _ = hidpp_exchange(handle, dev_idx, feat_idx, 0x02, &[hi, lo])?;
    Ok(brightness)
}

/// Apply an RGB lighting effect via Logitech HID++ 2.0 (`0x8071` / `0x8070`).
pub fn hidpp_set_effect(handle: &dyn HidDeviceHandle, effect: &LightingEffect) -> Result<()> {
    let (dev_idx, feat_idx) = hidpp_resolve_feature(handle, HIDPP_FEAT_RGB_EFFECTS)
        .or_else(|| hidpp_resolve_feature(handle, HIDPP_FEAT_COLOR_LED_EFFECTS))
        .ok_or_else(|| HidError::UnsupportedCapability {
            device: "Logitech HID++".to_owned(),
            capability: "lighting",
        })?;
    let params: [u8; 11] = match effect {
        LightingEffect::Off => [0x00; 11],
        LightingEffect::Static { color } => {
            [0x00, 0x01, color.r, color.g, color.b, 0, 0, 0, 0, 0, 0]
        }
        LightingEffect::BreathingSingle { color }
        | LightingEffect::BreathingDual { primary: color, .. }
        | LightingEffect::Reactive { color, .. }
        | LightingEffect::StarlightSingle { color, .. }
        | LightingEffect::StarlightDual { primary: color, .. } => [
            0x00, 0x02, color.r, color.g, color.b, 0x0B, 0xB8, 0, 0x64, 0, 0,
        ],
        _ => [0x00, 0x03, 0, 0, 0, 0, 0, 0x13, 0x88, 0x64, 0],
    };
    let _ = hidpp_exchange(handle, dev_idx, feat_idx, 0x01, &params)?;
    Ok(())
}

// ── QMK / VIA V3 Raw HID ────────────────────────────────────────────────────────────

fn via_exchange(handle: &dyn HidDeviceHandle, cmd: u8, payload: &[u8]) -> Result<[u8; 32]> {
    let mut out = [0u8; 33];
    out[0] = 0x00;
    out[1] = cmd;
    let copy_len = payload.len().min(31);
    out[2..2 + copy_len].copy_from_slice(&payload[..copy_len]);
    handle.write(&out)?;

    let mut resp = [0u8; 32];
    let n = handle.read_timeout(&mut resp, VIA_TIMEOUT_MS)?;
    if n == 0 {
        return Err(HidError::Io("QMK/VIA Raw HID timed out".to_owned()));
    }
    if resp[0] == 0xFF {
        return Err(HidError::Io("QMK/VIA unhandled command (0xFF)".to_owned()));
    }
    Ok(resp)
}

fn via_probe_lighting_channel(handle: &dyn HidDeviceHandle) -> Result<u8> {
    let ver = via_exchange(handle, VIA_CMD_PROTOCOL_VERSION, &[])?;
    let protocol_ver = u16::from_be_bytes([ver[1], ver[2]]);
    if protocol_ver < 0x000C {
        return Err(HidError::UnsupportedCapability {
            device: "QMK/VIA Keyboard".to_owned(),
            capability: "via_v3_lighting",
        });
    }
    for channel in [VIA_CH_RGB_MATRIX, VIA_CH_RGBLIGHT] {
        if via_exchange(
            handle,
            VIA_CMD_CUSTOM_GET_VALUE,
            &[channel, VIA_VAL_BRIGHTNESS],
        )
        .is_ok()
        {
            return Ok(channel);
        }
    }
    Err(HidError::UnsupportedCapability {
        device: "QMK/VIA Keyboard".to_owned(),
        capability: "lighting",
    })
}

/// Read live RGB brightness (`0..=255`) from a QMK/VIA V3 keyboard.
pub fn via_read_brightness(handle: &dyn HidDeviceHandle) -> Result<u8> {
    let channel = via_probe_lighting_channel(handle)?;
    let resp = via_exchange(
        handle,
        VIA_CMD_CUSTOM_GET_VALUE,
        &[channel, VIA_VAL_BRIGHTNESS],
    )?;
    Ok(resp[3])
}

/// Write live RGB brightness (`0..=255`) to a QMK/VIA V3 keyboard and persist to EEPROM.
pub fn via_set_brightness(handle: &dyn HidDeviceHandle, brightness: u8) -> Result<u8> {
    let channel = via_probe_lighting_channel(handle)?;
    let _ = via_exchange(
        handle,
        VIA_CMD_CUSTOM_SET_VALUE,
        &[channel, VIA_VAL_BRIGHTNESS, brightness],
    )?;
    let _ = via_exchange(handle, VIA_CMD_CUSTOM_SAVE, &[channel]);
    Ok(brightness)
}

/// Apply an RGB lighting effect and color on a QMK/VIA V3 keyboard.
pub fn via_set_effect(handle: &dyn HidDeviceHandle, effect: &LightingEffect) -> Result<()> {
    let channel = via_probe_lighting_channel(handle)?;
    let (effect_id, color_opt): (u8, Option<Rgb>) = match effect {
        LightingEffect::Off => (0, None),
        LightingEffect::Static { color } => (1, Some(*color)),
        LightingEffect::BreathingSingle { color }
        | LightingEffect::BreathingDual { primary: color, .. } => (4, Some(*color)),
        LightingEffect::BreathingRandom => (4, None),
        LightingEffect::Spectrum => (6, None),
        LightingEffect::Wave { .. } => (13, None),
        LightingEffect::Reactive { color, .. } => (26, Some(*color)),
        LightingEffect::StarlightSingle { color, .. }
        | LightingEffect::StarlightDual { primary: color, .. } => (19, Some(*color)),
        LightingEffect::StarlightRandom { .. } => (19, None),
        _ => (1, None),
    };
    let _ = via_exchange(
        handle,
        VIA_CMD_CUSTOM_SET_VALUE,
        &[channel, VIA_VAL_EFFECT, effect_id],
    )?;
    if let Some(rgb) = color_opt {
        let (h, s) = rgb_to_qmk_hs(rgb);
        let _ = via_exchange(
            handle,
            VIA_CMD_CUSTOM_SET_VALUE,
            &[channel, VIA_VAL_COLOR, h, s],
        )?;
    }
    let _ = via_exchange(handle, VIA_CMD_CUSTOM_SAVE, &[channel]);
    Ok(())
}

// ── SteelSeries 64-Byte HID ─────────────────────────────────────────────────────────

fn steelseries_exchange(
    handle: &dyn HidDeviceHandle,
    opcode: u8,
    payload: &[u8],
) -> Result<[u8; 64]> {
    let mut out = [0u8; 65];
    out[0] = 0x00;
    out[1] = opcode;
    let copy_len = payload.len().min(63);
    out[2..2 + copy_len].copy_from_slice(&payload[..copy_len]);
    handle.write(&out)?;

    let mut resp = [0u8; 64];
    let n = handle.read_timeout(&mut resp, SS_TIMEOUT_MS)?;
    if n < 2 {
        return Err(HidError::Io("SteelSeries HID timed out".to_owned()));
    }
    Ok(resp)
}

/// Decode a `SteelSeries` Aerox battery status byte (`bit 7 = charging`, `bits 0..6 = 1..21` in 5% steps).
#[must_use]
pub fn decode_steelseries_aerox_battery(raw_byte: u8) -> BatteryStatus {
    let charging = (raw_byte & 0x80) != 0;
    let level_steps = (raw_byte & 0x7F).saturating_sub(1);
    let percent = level_steps.saturating_mul(5).min(100);
    BatteryStatus {
        percent,
        charging,
        raw: u8::try_from((u16::from(percent) * 255) / 100).unwrap_or(255),
    }
}

/// Read live battery status from a `SteelSeries` Aerox / Rival wireless mouse (`0xFFC0`).
pub fn steelseries_read_battery(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
) -> Result<BatteryStatus> {
    // Rival 3 Wireless Gen 2 (1038:1872) uses opcode 0xAA 0x01.
    if device.pid == 0x1872 {
        let resp = steelseries_exchange(handle, 0xAA, &[0x01])?;
        let percent = resp[1].min(100);
        return Ok(BatteryStatus {
            percent,
            charging: false,
            raw: u8::try_from((u16::from(percent) * 255) / 100).unwrap_or(255),
        });
    }
    // Aerox 3/5/9 Wireless: dongle PIDs use wireless opcode 0xD2, USB-C wired uses 0x92.
    let op = if matches!(device.pid, 0x1838 | 0x1878 | 0x1854 | 0x1858) {
        0xD2
    } else {
        0x92
    };
    let resp = steelseries_exchange(handle, op, &[])?;
    Ok(decode_steelseries_aerox_battery(resp[1]))
}

/// Write USB polling rate to a `SteelSeries` Aerox / Rival wireless mouse (`0xFFC0`).
pub fn steelseries_set_polling(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
    rate: PollingRate,
) -> Result<PollingRate> {
    let code: u8 = match rate.as_hz() {
        125 => 0x03,
        250 => 0x02,
        500 => 0x01,
        _ => 0x00,
    };
    let op = if device.pid == 0x1872 {
        0x17
    } else if matches!(device.pid, 0x1838 | 0x1878 | 0x1854 | 0x1858) {
        0x6B
    } else {
        0x2B
    };
    let _ = steelseries_exchange(handle, op, &[code])?;
    Ok(rate)
}

// ── Corsair Bragi HID (`0x1B1C`, Usage Page `0xFF42`) ───────────────────────────────

fn bragi_exchange(
    handle: &dyn HidDeviceHandle,
    route: u8,
    cmd: u8,
    payload: &[u8],
) -> Result<[u8; 64]> {
    let mut out = [0u8; 65];
    out[0] = 0x00;
    out[1] = route;
    out[2] = cmd;
    let copy_len = payload.len().min(62);
    out[3..3 + copy_len].copy_from_slice(&payload[..copy_len]);
    handle.write(&out)?;

    let mut resp = [0u8; 64];
    for _ in 0..5 {
        let n = handle.read_timeout(&mut resp, BRAGI_TIMEOUT_MS)?;
        if n < 5 {
            continue;
        }
        if resp[1] == cmd {
            if resp[2] != 0x00 {
                return Err(HidError::Io(format!(
                    "Corsair Bragi error status 0x{:02X} for cmd 0x{cmd:02X}",
                    resp[2]
                )));
            }
            return Ok(resp);
        }
    }
    Err(HidError::Io("Corsair Bragi HID timed out".to_owned()))
}

fn bragi_get_property(handle: &dyn HidDeviceHandle, prop: u8, wireless: bool) -> Result<u16> {
    let routes = if wireless {
        [BRAGI_ROUTE_CHILD_1, BRAGI_ROUTE_DIRECT]
    } else {
        [BRAGI_ROUTE_DIRECT, BRAGI_ROUTE_CHILD_1]
    };
    let mut last_err = HidError::Io("Corsair Bragi property read failed".to_owned());
    for route in routes {
        match bragi_exchange(handle, route, BRAGI_CMD_GET, &[prop]) {
            Ok(resp) => return Ok(u16::from_le_bytes([resp[3], resp[4]])),
            Err(err) => last_err = err,
        }
    }
    Err(last_err)
}

fn bragi_set_property(
    handle: &dyn HidDeviceHandle,
    prop: u8,
    value: u16,
    wireless: bool,
) -> Result<()> {
    let [lo, hi] = value.to_le_bytes();
    let routes = if wireless {
        [BRAGI_ROUTE_CHILD_1, BRAGI_ROUTE_DIRECT]
    } else {
        [BRAGI_ROUTE_DIRECT, BRAGI_ROUTE_CHILD_1]
    };
    let mut last_err = HidError::Io("Corsair Bragi property write failed".to_owned());
    for route in routes {
        match bragi_exchange(handle, route, BRAGI_CMD_SET, &[prop, 0x00, lo, hi]) {
            Ok(_) => return Ok(()),
            Err(err) => last_err = err,
        }
    }
    Err(last_err)
}

/// Decode a Corsair Bragi battery tenths-of-a-percent value (`0..=1000`) and charge state (`1=charging`).
#[must_use]
pub fn decode_corsair_bragi_battery(
    tenths_percent: u16,
    charge_state: Option<u16>,
) -> BatteryStatus {
    let percent = u8::try_from((tenths_percent.min(1000) + 5) / 10).unwrap_or(100);
    let charging = charge_state == Some(1);
    BatteryStatus {
        percent,
        charging,
        raw: u8::try_from((u16::from(percent) * 255) / 100).unwrap_or(255),
    }
}

/// Read live battery telemetry via Corsair Bragi HID (`prop 0x0F`, optional `0x10`).
pub fn corsair_read_battery(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
) -> Result<BatteryStatus> {
    let level = bragi_get_property(handle, BRAGI_PROP_BATTERY_LEVEL, device.spec.wireless)?;
    if level > 1000 {
        return Err(HidError::Io(format!(
            "Corsair Bragi returned out-of-range battery value {level}"
        )));
    }
    let charge = bragi_get_property(handle, BRAGI_PROP_CHARGE_STATE, device.spec.wireless).ok();
    Ok(decode_corsair_bragi_battery(level, charge))
}

/// Read LED brightness (`0..=255`) via Corsair Bragi HID (`prop 0x02`, `0..=1000`).
pub fn corsair_read_brightness(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
) -> Result<u8> {
    let val = bragi_get_property(handle, BRAGI_PROP_BRIGHTNESS, device.spec.wireless)?;
    let scaled = ((u32::from(val.min(1000)) * 255) / 1000).min(255);
    Ok(u8::try_from(scaled).unwrap_or(255))
}

/// Write LED brightness (`0..=255`) via Corsair Bragi HID (`prop 0x02`, `0..=1000`).
pub fn corsair_set_brightness(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
    brightness: u8,
) -> Result<u8> {
    let scaled = u16::try_from((u32::from(brightness) * 1000 + 127) / 255).unwrap_or(1000);
    bragi_set_property(handle, BRAGI_PROP_BRIGHTNESS, scaled, device.spec.wireless)?;
    Ok(brightness)
}

/// Read USB polling rate via Corsair Bragi HID (`prop 0x01`: `1=125..4=1000 Hz`).
pub fn corsair_read_polling(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
) -> Result<PollingRate> {
    let code = bragi_get_property(handle, BRAGI_PROP_POLLING_RATE, device.spec.wireless)?;
    Ok(match code {
        1 => PollingRate::Hz125,
        2 => PollingRate::Hz250,
        3 => PollingRate::Hz500,
        _ => PollingRate::Hz1000,
    })
}

/// Write USB polling rate via Corsair Bragi HID (`prop 0x01`: `1=125..4=1000 Hz`).
pub fn corsair_set_polling(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
    rate: PollingRate,
) -> Result<PollingRate> {
    let code: u16 = match rate.as_hz() {
        125 => 1,
        250 => 2,
        500 => 3,
        _ => 4,
    };
    bragi_set_property(handle, BRAGI_PROP_POLLING_RATE, code, device.spec.wireless)?;
    Ok(rate)
}

// ── Elgato Stream Deck HID (`0x0FD9`) ───────────────────────────────────────────────

/// Convert an 8-bit brightness (`0..=255`) into Elgato's `0..=100` percent range.
#[must_use]
pub fn brightness_u8_to_percent(brightness: u8) -> u8 {
    u8::try_from((u16::from(brightness) * 100 + 127) / 255)
        .unwrap_or(100)
        .min(100)
}

/// Returns `true` for 2017 Gen 1 Stream Deck Original (`0060`) and Original Mini (`0063`).
#[must_use]
const fn is_elgato_legacy_gen1(pid: u16) -> bool {
    matches!(pid, 0x0060 | 0x0063)
}

/// Set LCD backlight brightness (`0..=255` -> `0..=100%`) on an Elgato Stream Deck.
pub fn elgato_set_brightness(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
    brightness: u8,
) -> Result<u8> {
    let pct = brightness_u8_to_percent(brightness);
    if is_elgato_legacy_gen1(device.pid) {
        let mut buf = [0u8; 17];
        buf[0..6].copy_from_slice(&[0x05, 0x55, 0xAA, 0xD1, 0x01, pct]);
        handle.send_feature_report(&buf)?;
    } else {
        let mut buf = [0u8; 32];
        buf[0..3].copy_from_slice(&[0x03, 0x08, pct]);
        handle.send_feature_report(&buf)?;
    }
    Ok(brightness)
}

/// Fill LCD / backlight color on modern Gen 2+ Elgato Stream Decks (`0x03 0x05 R G B`).
pub fn elgato_set_effect(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
    effect: &LightingEffect,
) -> Result<()> {
    if is_elgato_legacy_gen1(device.pid) {
        return match effect {
            LightingEffect::Off => elgato_set_brightness(device, handle, 0).map(|_| ()),
            _ => elgato_set_brightness(device, handle, 204).map(|_| ()),
        };
    }
    match effect {
        LightingEffect::Off => {
            let _ = elgato_set_brightness(device, handle, 0)?;
        }
        LightingEffect::Static { color } => {
            let mut buf = [0u8; 32];
            buf[0..5].copy_from_slice(&[0x03, 0x05, color.r, color.g, color.b]);
            handle.send_feature_report(&buf)?;
        }
        _ => {
            let mut buf = [0u8; 32];
            buf[0..2].copy_from_slice(&[0x03, 0x02]); // Show boot logo / reset LCD
            handle.send_feature_report(&buf)?;
        }
    }
    Ok(())
}

// ── Sony DualSense & DualShock 4 HID (`0x054C`) ─────────────────────────────────────

/// Decode Sony `DualSense` USB input report `0x01` status byte (`offset 53`).
#[must_use]
pub fn decode_dualsense_battery(status_byte: u8) -> BatteryStatus {
    let level_nibble = status_byte & 0x0F;
    let state_nibble = (status_byte >> 4) & 0x0F;
    let (percent, charging) = match state_nibble {
        0x0 => (
            (level_nibble.saturating_mul(10).saturating_add(5)).min(100),
            false,
        ),
        0x1 => (
            (level_nibble.saturating_mul(10).saturating_add(5)).min(100),
            true,
        ),
        0x2 => (100, true),
        _ => (0, false),
    };
    BatteryStatus {
        percent,
        charging,
        raw: u8::try_from((u16::from(percent) * 255) / 100).unwrap_or(255),
    }
}

/// Decode Sony `DualShock` 4 USB input report `0x01` battery byte (`offset 30`).
#[must_use]
pub fn decode_dualshock4_battery(status_byte: u8) -> BatteryStatus {
    let cable = (status_byte & 0x10) != 0;
    let level = status_byte & 0x0F;
    let percent = if cable {
        level.saturating_mul(10).min(100)
    } else {
        level.saturating_mul(10).saturating_add(5).min(100)
    };
    BatteryStatus {
        percent,
        charging: cable && percent < 100,
        raw: u8::try_from((u16::from(percent) * 255) / 100).unwrap_or(255),
    }
}

const fn is_dualsense_pid(pid: u16) -> bool {
    matches!(pid, 0x0CE6 | 0x0DF2)
}

const fn is_dualshock4_pid(pid: u16) -> bool {
    matches!(pid, 0x05C4 | 0x09CC)
}

/// Read live battery status from a USB-connected Sony `DualSense` or `DualShock` 4 controller.
pub fn sony_gamepad_read_battery(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
) -> Result<BatteryStatus> {
    if device.vid != SONY_VID || (!is_dualsense_pid(device.pid) && !is_dualshock4_pid(device.pid)) {
        return Err(HidError::UnsupportedCapability {
            device: device.spec.name.clone(),
            capability: "battery",
        });
    }
    let mut buf = [0u8; 64];
    for _ in 0..4 {
        let n = handle.read_timeout(&mut buf, SONY_TIMEOUT_MS)?;
        if is_dualsense_pid(device.pid) && n >= 54 && buf[0] == 0x01 {
            return Ok(decode_dualsense_battery(buf[53]));
        }
        if is_dualshock4_pid(device.pid) && n >= 31 && buf[0] == 0x01 {
            return Ok(decode_dualshock4_battery(buf[30]));
        }
    }
    Err(HidError::Io(
        "Sony gamepad USB input report 0x01 timed out".to_owned(),
    ))
}

/// Set Touchpad Lightbar RGB color on a USB-connected Sony `DualSense` (`0x02`) or `DualShock` 4 (`0x05`).
pub fn sony_gamepad_set_effect(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
    effect: &LightingEffect,
) -> Result<()> {
    if device.vid != SONY_VID || (!is_dualsense_pid(device.pid) && !is_dualshock4_pid(device.pid)) {
        return Err(HidError::UnsupportedCapability {
            device: device.spec.name.clone(),
            capability: "lighting",
        });
    }
    let color = match effect {
        LightingEffect::Off => Rgb::new(0, 0, 0),
        LightingEffect::Static { color }
        | LightingEffect::BreathingSingle { color }
        | LightingEffect::Reactive { color, .. }
        | LightingEffect::StarlightSingle { color, .. } => *color,
        LightingEffect::BreathingDual { primary, .. }
        | LightingEffect::StarlightDual { primary, .. } => *primary,
        _ => Rgb::new(0x00, 0xA8, 0xFF),
    };

    if is_dualsense_pid(device.pid) {
        let mut out = [0u8; 63];
        out[0] = 0x02; // USB output report ID
        out[2] = 0x04; // valid_flag1: BIT(2) = LIGHTBAR_CONTROL_ENABLE
        out[45] = color.r;
        out[46] = color.g;
        out[47] = color.b;
        handle.write(&out)?;
        return Ok(());
    }

    let mut out = [0u8; 32];
    out[0] = 0x05; // DualShock 4 USB output report ID
    out[1] = 0x04; // LED color enable bit
    out[6] = color.r;
    out[7] = color.g;
    out[8] = color.b;
    handle.write(&out)?;
    Ok(())
}

// ============================================================================
// ASUS Aura Sync USB HID Motherboard Controller (VID 0x0B05, Report ID 0xEC)
// ============================================================================

/// Build the 65-byte ASUS Aura USB effect-mode packet (`0xEC 0x35`).
#[must_use]
pub fn build_asus_aura_mode_packet(channel: u8, mode: u8) -> [u8; 65] {
    let mut pkt = [0u8; 65];
    pkt[0] = 0xEC;
    pkt[1] = 0x35;
    pkt[2] = channel;
    pkt[5] = mode;
    pkt
}

/// Build the 65-byte ASUS Aura USB color packet (`0xEC 0x36`), filling all 19 RGB slots.
#[must_use]
pub fn build_asus_aura_color_packet(channel: u8, color: Rgb) -> [u8; 65] {
    let mut pkt = [0u8; 65];
    pkt[0] = 0xEC;
    pkt[1] = 0x36;
    pkt[2] = channel;
    pkt[3] = 0x00;
    pkt[4] = 0xFF;
    let mut idx = 5;
    while idx + 2 < pkt.len() {
        pkt[idx] = color.r;
        pkt[idx + 1] = color.g;
        pkt[idx + 2] = color.b;
        idx += 3;
    }
    pkt
}

/// Apply a lighting effect to an ASUS Aura USB motherboard & ARGB header controller.
pub fn asus_aura_set_effect(handle: &dyn HidDeviceHandle, effect: &LightingEffect) -> Result<()> {
    let (mode, color) = match effect {
        LightingEffect::Off => (0x00u8, Some(Rgb::new(0, 0, 0))),
        LightingEffect::Static { color } => (0x01u8, Some(*color)),
        LightingEffect::BreathingSingle { color }
        | LightingEffect::BreathingDual { primary: color, .. }
        | LightingEffect::Reactive { color, .. } => (0x02u8, Some(*color)),
        LightingEffect::BreathingRandom => (0x02u8, None),
        LightingEffect::Spectrum => (0x04u8, None),
        _ => (0x06u8, None),
    };

    // Update mainboard onboard zone (0x00) and addressable ARGB headers (0x01).
    for channel in [0x00u8, 0x01u8] {
        let mode_pkt = build_asus_aura_mode_packet(channel, mode);
        handle.write(&mode_pkt)?;
        if let Some(rgb) = color {
            let color_pkt = build_asus_aura_color_packet(channel, rgb);
            handle.write(&color_pkt)?;
        }
    }

    // Commit / apply to controller.
    let mut commit = [0u8; 65];
    commit[0] = 0xEC;
    commit[1] = 0x3F;
    commit[2] = 0x55;
    let _ = handle.write(&commit);
    Ok(())
}

// ============================================================================
// Gigabyte RGB Fusion 2.0 USB HID (VID 0x048D ITE IT8297/IT5702, Report 0xCC)
// ============================================================================

/// Build a 64-byte Gigabyte RGB Fusion 2.0 zone feature report (`0xCC`).
///
/// Color order in ITE IT8297/IT5702 is BGR (`[14]=B`, `[15]=G`, `[16]=R`).
#[must_use]
pub fn build_gigabyte_zone_packet(zone: u8, zone_mask: u8, mode: u8, color: Rgb) -> [u8; 64] {
    let mut pkt = [0u8; 64];
    pkt[0] = 0xCC;
    pkt[1] = zone;
    pkt[2] = zone_mask;
    pkt[11] = mode;
    pkt[12] = if mode == 0x00 { 0x00 } else { 0x64 }; // max brightness (100)
    pkt[13] = 0x00; // min brightness
    pkt[14] = color.b;
    pkt[15] = color.g;
    pkt[16] = color.r;
    pkt[24] = 0x01; // speed
    pkt
}

/// Apply a lighting effect across all onboard & ARGB zones on a Gigabyte RGB Fusion 2.0 board.
pub fn gigabyte_fusion_set_effect(
    handle: &dyn HidDeviceHandle,
    effect: &LightingEffect,
) -> Result<()> {
    let (mode, color) = match effect {
        LightingEffect::Off => (0x00u8, Rgb::new(0, 0, 0)),
        LightingEffect::Static { color } => (0x01u8, *color),
        LightingEffect::BreathingSingle { color }
        | LightingEffect::BreathingDual { primary: color, .. }
        | LightingEffect::Reactive { color, .. } => (0x02u8, *color),
        LightingEffect::BreathingRandom => (0x02u8, Rgb::new(0, 255, 160)),
        _ => (0x04u8, Rgb::new(255, 255, 255)),
    };

    // Zones 0x20..=0x27 cover onboard VRM/chipset/IO shroud LEDs and 12V/5V ARGB headers.
    for bit in 0u8..8 {
        let pkt = build_gigabyte_zone_packet(0x20 + bit, 1u8 << bit, mode, color);
        handle.send_feature_report(&pkt)?;
    }

    // Execute / apply pending zone configuration (`0xCC 0x28 0xFF`).
    let mut apply = [0u8; 64];
    apply[0] = 0xCC;
    apply[1] = 0x28;
    apply[2] = 0xFF;
    handle.send_feature_report(&apply)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_to_qmk_hs_maps_primaries_cleanly() {
        let (h_red, s_red) = rgb_to_qmk_hs(Rgb::new(255, 0, 0));
        assert_eq!(h_red, 0);
        assert_eq!(s_red, 255);

        let (h_green, s_green) = rgb_to_qmk_hs(Rgb::new(0, 255, 0));
        assert_eq!(h_green, 85);
        assert_eq!(s_green, 255);

        let (h_blue, s_blue) = rgb_to_qmk_hs(Rgb::new(0, 0, 255));
        assert_eq!(h_blue, 170);
        assert_eq!(s_blue, 255);

        let (_, s_white) = rgb_to_qmk_hs(Rgb::new(255, 255, 255));
        assert_eq!(s_white, 0);
    }

    #[test]
    fn steelseries_aerox_battery_decodes_steps_and_charging_bit() {
        let full_charging = decode_steelseries_aerox_battery(0x80 | 0x15);
        assert_eq!(full_charging.percent, 100);
        assert!(full_charging.charging);

        let half_discharging = decode_steelseries_aerox_battery(11);
        assert_eq!(half_discharging.percent, 50);
        assert!(!half_discharging.charging);
    }

    #[test]
    fn corsair_bragi_battery_decodes_tenths_percent() {
        let charging = decode_corsair_bragi_battery(765, Some(1));
        assert_eq!(charging.percent, 77);
        assert!(charging.charging);

        let discharging = decode_corsair_bragi_battery(420, Some(2));
        assert_eq!(discharging.percent, 42);
        assert!(!discharging.charging);
    }

    #[test]
    fn sony_dualsense_and_dualshock4_battery_decoders_work() {
        let ds_charging = decode_dualsense_battery(0x16); // state=1 charging, level=6 -> 65%
        assert_eq!(ds_charging.percent, 65);
        assert!(ds_charging.charging);

        let ds_full = decode_dualsense_battery(0x2A); // state=2 full -> 100%
        assert_eq!(ds_full.percent, 100);
        assert!(ds_full.charging);

        let ds4_wired = decode_dualshock4_battery(0x18); // cable=1, level=8 -> 80% charging
        assert_eq!(ds4_wired.percent, 80);
        assert!(ds4_wired.charging);
    }

    #[test]
    fn hidpp_extended_polling_round_trips_all_rates() {
        for rate in [
            PollingRate::Hz125,
            PollingRate::Hz250,
            PollingRate::Hz500,
            PollingRate::Hz1000,
            PollingRate::Hz2000,
            PollingRate::Hz4000,
            PollingRate::Hz8000,
        ] {
            let code = encode_hidpp_extended_polling(rate);
            assert_eq!(decode_hidpp_extended_polling(code), rate);
        }
    }

    #[test]
    fn elgato_brightness_percent_scales_cleanly() {
        assert_eq!(brightness_u8_to_percent(0), 0);
        assert_eq!(brightness_u8_to_percent(128), 50);
        assert_eq!(brightness_u8_to_percent(255), 100);
    }
}
