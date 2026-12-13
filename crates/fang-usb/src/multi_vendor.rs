//! Zero-allocation live USB HID protocol drivers for non-Razer ecosystems:
//!
//! - **Logitech HID++ 2.0** (`0x046D`, usage page `0xFF00`): dynamic root-feature discovery
//!   (`0x0000`), Unified/Legacy Battery (`0x1004`/`0x1000`), Adjustable DPI (`0x2201`),
//!   Report Rate (`0x8060`), and RGB Effects (`0x8071`/`0x8070`).
//! - **QMK / VIA V3 Raw HID** (any VID/PID with usage page `0xFF60`, usage `0x0061`):
//!   protocol version probe (`0x01`), RGB Matrix (`0x03`) / `RGBLight` (`0x02`) brightness,
//!   effect, and 8-bit QMK HSV color control with EEPROM persistence (`0x09`).
//! - **`SteelSeries` 64-Byte HID** (`0x1038`, usage page `0xFFC0`): live wireless/wired battery
//!   telemetry and USB polling rate writes for Aerox and Rival wireless mice.

use fang_hw::VendorProtocol;
use fang_wire::{BatteryStatus, DpiValue, LightingEffect, PollingRate, Rgb};

use crate::error::{HidError, Result};
use crate::transport::{DiscoveredDevice, HidDeviceHandle};

const HIDPP_SHORT_REPORT: u8 = 0x10;
const HIDPP_LONG_REPORT: u8 = 0x11;
const HIDPP_SW_ID: u8 = 0x0A;
const HIDPP_TIMEOUT_MS: i32 = 120;

const HIDPP_FEAT_UNIFIED_BATTERY: u16 = 0x1004;
const HIDPP_FEAT_LEGACY_BATTERY: u16 = 0x1000;
const HIDPP_FEAT_ADJUSTABLE_DPI: u16 = 0x2201;
const HIDPP_FEAT_REPORT_RATE: u16 = 0x8060;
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

/// Returns `true` when Fang has a live wire-protocol read/write driver for `protocol`.
#[must_use]
pub const fn supports_live_protocol(protocol: VendorProtocol) -> bool {
    matches!(
        protocol,
        VendorProtocol::Razer90Byte
            | VendorProtocol::HidPlusPlus
            | VendorProtocol::QmkVia
            | VendorProtocol::SteelSeries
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
    for dev_idx in [0xFFu8, 0x01u8] {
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

/// Read USB polling rate via Logitech HID++ 2.0 (`0x8060`).
pub fn hidpp_read_polling(handle: &dyn HidDeviceHandle) -> Result<PollingRate> {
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

/// Write USB polling rate via Logitech HID++ 2.0 (`0x8060`).
pub fn hidpp_set_polling(handle: &dyn HidDeviceHandle, rate: PollingRate) -> Result<PollingRate> {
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
}
