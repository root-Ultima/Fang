//! Pure-Rust USB HID drivers for broadcast microphones:
//!
//! - **Shure MV7 (`14ED:1012`)**: 64-byte NUL-terminated ASCII command console over vendor HID
//!   interface 3 (`Usage Page 0xFF00`) with automatic lock-safe transactions.
//! - **Shure MV7+ / MV6 / MOTIV Binary (`14ED:1019`, `14ED:101A`, `14ED:1016`, `14ED:1011`)**:
//!   64-byte binary framing (`0x01 <len> 0x11 0x22 <seq> ... <crc16-ansi-be>`) controlling onboard
//!   DSP gain, mute, auto-level, high-pass filter, limiter, compressor, denoiser, popper stopper,
//!   tone, and headphone monitor mix.
//! - **`HyperX` `QuadCast` S / `DuoCast` / `QuadCast` 2 S** (`0951:171F`, `03F0:0F8B`, `03F0:028C`,
//!   `03F0:048C`, `03F0:068C`, `03F0:098C`, `Usage Page 0xFF90`): 65-byte RGB HID feature reports.

use fang_wire::{LightingEffect, Rgb};
use serde::{Deserialize, Serialize};

use crate::error::{HidError, Result};
use crate::transport::{DiscoveredDevice, HidDeviceHandle};

/// Shure USB Vendor ID.
pub const SHURE_VID: u16 = 0x14ED;
/// Shure MV7 (original USB + XLR) Product ID (ASCII HID console).
pub const SHURE_MV7_PID: u16 = 0x1012;
/// Shure MV7+ Product ID (binary MOTIV HID DSP protocol).
pub const SHURE_MV7_PLUS_PID: u16 = 0x1019;

const MV7_TIMEOUT_MS: i32 = 80;
const MV7P_TIMEOUT_MS: i32 = 120;

const CMD_GET_FEAT: [u8; 3] = [0x01, 0x02, 0x02];
const CMD_SET_FEAT: [u8; 3] = [0x02, 0x02, 0x02];
const CMD_GET_LOCK: [u8; 3] = [0x01, 0x02, 0x01];
const CMD_SET_LOCK: [u8; 3] = [0x02, 0x02, 0x01];
const CMD_CONFIRM: [u8; 3] = [0x01, 0x00, 0x00];
const RES_GET_FEAT: [u8; 3] = [0x03, 0x02, 0x02];
const RES_GET_LOCK: [u8; 3] = [0x03, 0x02, 0x01];

const LED_PAGE: u8 = 0x0C;
const LED_SUB_BRIGHTNESS: u8 = 0x42;
const LED_SUB_LIVE_THEME: u8 = 0x96;
const LED_SUB_SOLID_COLOR: u8 = 0xA2;
const LED_SUB_PULSING_COLOR: u8 = 0xA3;
const LED_SUB_BEHAVIOR: u8 = 0xA4;
const LED_SUB_SOLID_THEME: u8 = 0xA5;
const LED_SUB_PULSING_THEME: u8 = 0xA6; // Write-only (GET aliases FEAT_LOCK)

/// Complete onboard DSP telemetry and control snapshot for a hardware-controllable USB microphone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MicDspState {
    /// Wire protocol variant (`"shure_mv7_ascii"` or `"shure_motiv_binary"`).
    pub protocol_variant: String,
    /// Hardware microphone mute state.
    pub muted: Option<bool>,
    /// Onboard preamp input gain in dB (`0.0..=36.0`).
    pub gain_db: Option<f32>,
    /// Headphone monitor volume in dB (`-24..=0` on MV7).
    pub headphone_volume_db: Option<i16>,
    /// Auto-Level Mode (`true` = Auto, `false` = Manual).
    pub auto_level: Option<bool>,
    /// High-pass filter frequency (`0` = Off, `75` = 75 Hz, `150` = 150 Hz).
    pub hpf_hz: Option<u16>,
    /// Hardware limiter enabled.
    pub limiter: Option<bool>,
    /// Compressor strength (`0` = Off, `1` = Light, `2` = Medium, `3` = Heavy).
    pub compressor: Option<u8>,
    /// Real-time background denoiser enabled (MV7+ / MV6).
    pub denoiser: Option<bool>,
    /// Digital Popper Stopper enabled (MV7+ / MV6).
    pub popper_stopper: Option<bool>,
    /// Tone balance (`-100` = Dark, `0` = Natural, `+100` = Bright).
    pub tone_pct: Option<i16>,
    /// Headphone direct-monitor microphone level (`0..=100%`).
    pub monitor_mic_pct: Option<u8>,
    /// Headphone direct-monitor PC playback level (`0..=100%`).
    pub monitor_playback_pct: Option<u8>,
    /// Front touch-panel lock state (MV7).
    pub locked: Option<bool>,
    /// Firmware version string reported by the microphone.
    pub firmware: Option<String>,
    /// MV7+ LED touch-bar mode (`0` = Live Meter, `1` = Pulsing, `2` = Solid, `3` = Off/Blackout).
    #[serde(default)]
    pub led_behavior: Option<u8>,
    /// MV7+ LED touch-bar brightness (`3` = Low, `4` = Med, `5` = High, `6` = Max).
    #[serde(default)]
    pub led_brightness: Option<u8>,
    /// MV7+ Live Meter palette (`0` = Default, `1` = Seaside, `2` = Space, `3` = Fruity).
    #[serde(default)]
    pub led_live_theme: Option<u8>,
    /// MV7+ Solid / Pulsing custom RGB color (`"#RRGGBB"`).
    #[serde(default)]
    pub led_color: Option<String>,
}

/// Partial update payload for writing onboard microphone DSP controls.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MicDspPatch {
    /// Set hardware microphone mute (`true` = muted, `false` = live).
    pub muted: Option<bool>,
    /// Set preamp input gain in dB (`0.0..=36.0`, snapped to 0.5 dB on MV7+ or 1 dB on MV7).
    pub gain_db: Option<f32>,
    /// Set headphone monitor volume in dB (`-24..=0` on MV7).
    pub headphone_volume_db: Option<i16>,
    /// Toggle Auto-Level Mode (`true` = Auto, `false` = Manual).
    pub auto_level: Option<bool>,
    /// Set High-Pass Filter (`0`, `75`, or `150` Hz).
    pub hpf_hz: Option<u16>,
    /// Toggle hardware limiter.
    pub limiter: Option<bool>,
    /// Set compressor (`0` = Off, `1` = Light, `2` = Medium, `3` = Heavy).
    pub compressor: Option<u8>,
    /// Toggle real-time denoiser (MV7+ / MV6).
    pub denoiser: Option<bool>,
    /// Toggle Digital Popper Stopper (MV7+ / MV6).
    pub popper_stopper: Option<bool>,
    /// Set tone slider (`-100..=100`).
    pub tone_pct: Option<i16>,
    /// Set headphone monitor mic level (`0..=100%`).
    pub monitor_mic_pct: Option<u8>,
    /// Set headphone monitor playback level (`0..=100%`).
    pub monitor_playback_pct: Option<u8>,
    /// Set touch-panel lock (MV7).
    pub locked: Option<bool>,
    /// Set MV7+ LED touch-bar mode (`0` = Live, `1` = Pulsing, `2` = Solid, `3` = Off/Blackout).
    #[serde(default)]
    pub led_behavior: Option<u8>,
    /// Set MV7+ LED touch-bar brightness (`3` = Low, `4` = Med, `5` = High, `6` = Max).
    #[serde(default)]
    pub led_brightness: Option<u8>,
    /// Set MV7+ Live Meter palette (`0` = Default, `1` = Seaside, `2` = Space, `3` = Fruity).
    #[serde(default)]
    pub led_live_theme: Option<u8>,
    /// Set MV7+ Solid / Pulsing custom RGB color (`"#RRGGBB"`).
    #[serde(default)]
    pub led_color: Option<String>,
}

/// Returns `true` if the device is a Shure MOTIV USB microphone with live HID DSP support.
#[must_use]
pub const fn is_shure_motiv_mic(vid: u16, pid: u16) -> bool {
    vid == SHURE_VID
        && matches!(
            pid,
            SHURE_MV7_PID | SHURE_MV7_PLUS_PID | 0x101A | 0x1016 | 0x1011 | 0x1009 | 0x1014
        )
}

/// Returns `true` if the device is a `HyperX` `QuadCast` S / `DuoCast` / `QuadCast` 2 S RGB microphone.
#[must_use]
pub const fn is_hyperx_rgb_mic(vid: u16, pid: u16) -> bool {
    (vid == 0x0951 && pid == 0x171F)
        || (vid == 0x03F0 && matches!(pid, 0x0F8B | 0x028C | 0x048C | 0x068C | 0x098C))
}

// ── Shure MV7+ / MOTIV Binary Protocol (CRC-16/ANSI) ────────────────────────────────

/// Compute CRC-16/ANSI (IBM/ARC, polynomial `0xA001`, init `0x0000`) used by Shure MOTIV binary HID.
#[must_use]
pub fn crc16_ansi(data: &[u8]) -> u16 {
    let mut crc: u16 = 0x0000;
    for &byte in data {
        let mut b = byte;
        for _ in 0..8 {
            if ((crc ^ u16::from(b)) & 1) != 0 {
                crc = (crc >> 1) ^ 0xA001;
            } else {
                crc >>= 1;
            }
            b >>= 1;
        }
    }
    crc
}

/// Build a 64-byte Shure MOTIV binary HID packet with Report ID `0x01` and big-endian CRC-16/ANSI.
#[must_use]
pub fn build_motiv_packet(seq: u8, hdr: u8, cmd: [u8; 3], payload: &[u8]) -> [u8; 64] {
    let data_len = u8::try_from(3 + payload.len() + 2).unwrap_or(5);
    let mut inner = [0u8; 60];
    inner[0] = 0x11;
    inner[1] = 0x22;
    inner[2] = seq;
    inner[3] = hdr;
    inner[4] = 0x08;
    inner[5] = data_len;
    inner[6] = 0x70;
    inner[7] = data_len;
    inner[8..11].copy_from_slice(&cmd);
    let copy_len = payload.len().min(inner.len() - 11);
    inner[11..11 + copy_len].copy_from_slice(&payload[..copy_len]);
    let inner_len = 11 + copy_len;
    let total_len = u8::try_from(inner_len + 2).unwrap_or(62);
    let crc = crc16_ansi(&inner[..inner_len]);

    let mut pkt = [0u8; 64];
    pkt[0] = 0x01;
    pkt[1] = total_len;
    pkt[2..2 + inner_len].copy_from_slice(&inner[..inner_len]);
    let [crc_hi, crc_lo] = crc.to_be_bytes();
    if 2 + inner_len + 1 < pkt.len() {
        pkt[2 + inner_len] = crc_hi;
        pkt[2 + inner_len + 1] = crc_lo;
    }
    pkt
}

/// Parse a 64-byte Shure MOTIV response packet for `expected_res`, verifying `0x11 0x22` magic and CRC-16.
#[must_use]
pub fn parse_motiv_response(buf: &[u8], expected_res: [u8; 3]) -> Option<(u8, (u8, u8), Vec<u8>)> {
    if buf.len() < 18 || buf[2] != 0x11 || buf[3] != 0x22 {
        return None;
    }
    let total_len = usize::from(buf[1]);
    if total_len < 16 || total_len + 2 > buf.len() {
        return None;
    }
    let inner = &buf[2..total_len];
    let crc_got = u16::from_be_bytes([buf[total_len], buf[total_len + 1]]);
    if crc_got != crc16_ansi(inner) {
        return None;
    }
    if buf[10..13] != expected_res {
        return None;
    }
    Some((buf[13], (buf[14], buf[15]), buf[16..total_len].to_vec()))
}

/// Parse a 64-byte Shure MOTIV `RES_GET_FEAT` response packet, verifying `0x11 0x22` magic and CRC-16.
#[must_use]
pub fn parse_motiv_get_response(buf: &[u8]) -> Option<(u8, (u8, u8), Vec<u8>)> {
    parse_motiv_response(buf, RES_GET_FEAT)
}

fn motiv_get_led(handle: &dyn HidDeviceHandle, seq: &mut u8, sub: u8) -> Option<Vec<u8>> {
    motiv_drain(handle);
    *seq = seq.wrapping_add(1).max(1);
    let pkt = build_motiv_packet(*seq, 0x03, CMD_GET_LOCK, &[LED_PAGE, 0x00, sub]);
    handle.write(&pkt).ok()?;

    let mut buf = [0u8; 64];
    for _ in 0..6 {
        let n = handle.read_timeout(&mut buf, MV7P_TIMEOUT_MS).unwrap_or(0);
        if n < 18 {
            continue;
        }
        if let Some((rpfx, rfeat, val)) = parse_motiv_response(&buf[..n], RES_GET_LOCK)
            && rpfx == LED_PAGE
            && rfeat == (0x00, sub)
        {
            return Some(val);
        }
    }
    None
}

fn motiv_set_led(handle: &dyn HidDeviceHandle, seq: &mut u8, sub: u8, val: &[u8]) -> Result<()> {
    motiv_drain(handle);
    *seq = seq.wrapping_add(1).max(1);
    let mut payload = Vec::with_capacity(3 + val.len());
    payload.push(LED_PAGE);
    payload.push(0x00);
    payload.push(sub);
    payload.extend_from_slice(val);
    let pkt = build_motiv_packet(*seq, 0x00, CMD_SET_LOCK, &payload);
    handle.write(&pkt)?;

    *seq = seq.wrapping_add(1).max(1);
    let confirm = build_motiv_packet(*seq, 0x03, CMD_CONFIRM, &[]);
    handle.write(&confirm)?;
    motiv_drain(handle);
    Ok(())
}

fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let s = hex.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

fn motiv_drain(handle: &dyn HidDeviceHandle) {
    let mut junk = [0u8; 64];
    for _ in 0..4 {
        if handle.read_timeout(&mut junk, 8).unwrap_or(0) == 0 {
            break;
        }
    }
}

fn motiv_get_feat(
    handle: &dyn HidDeviceHandle,
    seq: &mut u8,
    pfx: u8,
    feat: (u8, u8),
) -> Option<Vec<u8>> {
    motiv_drain(handle);
    *seq = seq.wrapping_add(1).max(1);
    let pkt = build_motiv_packet(*seq, 0x03, CMD_GET_FEAT, &[pfx, feat.0, feat.1]);
    handle.write(&pkt).ok()?;

    let mut buf = [0u8; 64];
    for _ in 0..6 {
        let n = handle.read_timeout(&mut buf, MV7P_TIMEOUT_MS).unwrap_or(0);
        if n < 18 {
            continue;
        }
        if let Some((rpfx, rfeat, val)) = parse_motiv_get_response(&buf[..n])
            && rpfx == pfx
            && rfeat == feat
        {
            return Some(val);
        }
    }
    None
}

fn motiv_set_feat(
    handle: &dyn HidDeviceHandle,
    seq: &mut u8,
    pfx: u8,
    feat: (u8, u8),
    val: &[u8],
) -> Result<()> {
    motiv_drain(handle);
    *seq = seq.wrapping_add(1).max(1);
    let mut payload = Vec::with_capacity(3 + val.len());
    payload.push(pfx);
    payload.push(feat.0);
    payload.push(feat.1);
    payload.extend_from_slice(val);
    let pkt = build_motiv_packet(*seq, 0x00, CMD_SET_FEAT, &payload);
    handle.write(&pkt)?;

    *seq = seq.wrapping_add(1).max(1);
    let confirm = build_motiv_packet(*seq, 0x03, CMD_CONFIRM, &[]);
    handle.write(&confirm)?;
    motiv_drain(handle);
    Ok(())
}

fn read_motiv_binary_state(handle: &dyn HidDeviceHandle) -> MicDspState {
    let mut seq = 1u8;
    let mut state = MicDspState {
        protocol_variant: "shure_motiv_binary".to_owned(),
        ..MicDspState::default()
    };

    if let Some(v) = motiv_get_feat(handle, &mut seq, 0x00, (0x01, 0x04))
        && let Some(&b) = v.first()
    {
        state.muted = Some(b != 0);
    }
    if let Some(v) = motiv_get_feat(handle, &mut seq, 0x00, (0x01, 0x02))
        && v.len() >= 2
    {
        let raw = u16::from_be_bytes([v[0], v[1]]);
        state.gain_db = Some((f32::from(raw) / 100.0).clamp(0.0, 36.0));
    }
    if let Some(v) = motiv_get_feat(handle, &mut seq, 0x00, (0x01, 0x85))
        && let Some(&b) = v.first()
    {
        state.auto_level = Some(b != 0);
    }
    if let Some(v) = motiv_get_feat(handle, &mut seq, 0x00, (0x01, 0x06))
        && let Some(&b) = v.first()
    {
        state.hpf_hz = Some(match b {
            1 => 75,
            2 => 150,
            _ => 0,
        });
    }
    if let Some(v) = motiv_get_feat(handle, &mut seq, 0x00, (0x01, 0x51))
        && let Some(&b) = v.first()
    {
        state.limiter = Some(b != 0);
    }
    if let Some(v) = motiv_get_feat(handle, &mut seq, 0x00, (0x01, 0x5C))
        && let Some(&b) = v.first()
    {
        state.compressor = Some(b.min(3));
    }
    if let Some(v) = motiv_get_feat(handle, &mut seq, 0x00, (0x01, 0x58))
        && let Some(&b) = v.first()
    {
        state.denoiser = Some(b != 0);
    }
    if let Some(v) = motiv_get_feat(handle, &mut seq, 0x00, (0x03, 0x81))
        && let Some(&b) = v.first()
    {
        state.popper_stopper = Some(b != 0);
    }
    if let Some(v) = motiv_get_feat(handle, &mut seq, 0x00, (0x02, 0x04))
        && v.len() >= 2
    {
        state.tone_pct = Some(i16::from_be_bytes([v[0], v[1]]).clamp(-100, 100));
    }
    if let Some(v) = motiv_get_feat(handle, &mut seq, 0x00, (0x01, 0x86))
        && let Some(&b) = v.first()
    {
        state.monitor_mic_pct = Some(b.min(100));
    }
    if let Some(v) = motiv_get_feat(handle, &mut seq, 0x03, (0x01, 0x86))
        && let Some(&b) = v.first()
    {
        state.monitor_playback_pct = Some(b.min(100));
    }

    // MV7+ Page 0x0C LED touch-bar registers (tolerates missing replies on MV6 / MVX2U).
    let mut raw_behavior: Option<u8> = None;
    if let Some(v) = motiv_get_led(handle, &mut seq, LED_SUB_BEHAVIOR)
        && let Some(&b) = v.first()
    {
        raw_behavior = Some(b.min(2));
    }
    if let Some(v) = motiv_get_led(handle, &mut seq, LED_SUB_BRIGHTNESS)
        && let Some(&b) = v.first()
    {
        state.led_brightness = Some(b.clamp(3, 6));
    }
    if let Some(v) = motiv_get_led(handle, &mut seq, LED_SUB_LIVE_THEME)
        && let Some(&b) = v.first()
    {
        state.led_live_theme = Some(b.min(4));
    }
    let color_sub = if raw_behavior == Some(1) {
        LED_SUB_PULSING_COLOR
    } else {
        LED_SUB_SOLID_COLOR
    };
    let mut is_blackout = false;
    if let Some(v) = motiv_get_led(handle, &mut seq, color_sub)
        && v.len() >= 3
    {
        is_blackout = raw_behavior == Some(2) && v[0] == 0 && v[1] == 0 && v[2] == 0;
        state.led_color = Some(format!("#{:02x}{:02x}{:02x}", v[0], v[1], v[2]));
    }
    state.led_behavior = if is_blackout { Some(3) } else { raw_behavior };
    state
}

fn apply_motiv_binary_patch(handle: &dyn HidDeviceHandle, patch: &MicDspPatch) -> Result<()> {
    let mut seq = 1u8;
    if let Some(auto) = patch.auto_level {
        motiv_set_feat(handle, &mut seq, 0x00, (0x01, 0x85), &[u8::from(auto)])?;
    }
    if let Some(muted) = patch.muted {
        motiv_set_feat(handle, &mut seq, 0x00, (0x01, 0x04), &[u8::from(muted)])?;
    }
    if let Some(gain) = patch.gain_db {
        if patch.auto_level.is_none() {
            let _ = motiv_set_feat(handle, &mut seq, 0x00, (0x01, 0x85), &[0]);
        }
        let clamped = gain.clamp(0.0, 36.0);
        // Snap to 0.5 dB hardware step.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let half_steps = (clamped * 2.0).round() as u16;
        let encoded = half_steps * 50;
        motiv_set_feat(handle, &mut seq, 0x00, (0x01, 0x02), &encoded.to_be_bytes())?;
    }
    if let Some(hpf) = patch.hpf_hz {
        let code = match hpf {
            1..=100 => 1u8,
            101.. => 2u8,
            0 => 0u8,
        };
        motiv_set_feat(handle, &mut seq, 0x00, (0x01, 0x06), &[code])?;
    }
    if let Some(limiter) = patch.limiter {
        motiv_set_feat(handle, &mut seq, 0x00, (0x01, 0x51), &[u8::from(limiter)])?;
    }
    if let Some(comp) = patch.compressor {
        motiv_set_feat(handle, &mut seq, 0x00, (0x01, 0x5C), &[comp.min(3)])?;
    }
    if let Some(denoiser) = patch.denoiser {
        motiv_set_feat(handle, &mut seq, 0x00, (0x01, 0x58), &[u8::from(denoiser)])?;
    }
    if let Some(popper) = patch.popper_stopper {
        motiv_set_feat(handle, &mut seq, 0x00, (0x03, 0x81), &[u8::from(popper)])?;
    }
    if let Some(tone) = patch.tone_pct {
        let clamped = tone.clamp(-100, 100);
        motiv_set_feat(handle, &mut seq, 0x00, (0x02, 0x04), &clamped.to_be_bytes())?;
    }
    if let Some(mic_pct) = patch.monitor_mic_pct {
        motiv_set_feat(handle, &mut seq, 0x00, (0x01, 0x86), &[mic_pct.min(100)])?;
    }
    if let Some(pb_pct) = patch.monitor_playback_pct {
        motiv_set_feat(handle, &mut seq, 0x03, (0x01, 0x86), &[pb_pct.min(100)])?;
    }

    // MV7+ Page 0x0C LED touch-bar writes.
    if let Some(behavior) = patch.led_behavior {
        if behavior >= 3 {
            // Blackout / Off: Solid + custom #000000 + minimum firmware floor Low (0x03).
            motiv_set_led(handle, &mut seq, LED_SUB_BEHAVIOR, &[2])?;
            motiv_set_led(handle, &mut seq, LED_SUB_SOLID_THEME, &[1])?;
            motiv_set_led(handle, &mut seq, LED_SUB_SOLID_COLOR, &[0, 0, 0])?;
            motiv_set_led(handle, &mut seq, LED_SUB_BRIGHTNESS, &[3])?;
        } else {
            motiv_set_led(handle, &mut seq, LED_SUB_BEHAVIOR, &[behavior])?;
            if behavior == 2 && patch.led_color.is_none() {
                // Ensure Solid mode isn't stuck on black if coming from Off.
                if let Some(cur) = motiv_get_led(handle, &mut seq, LED_SUB_SOLID_COLOR)
                    && cur.len() >= 3
                    && cur[0] == 0
                    && cur[1] == 0
                    && cur[2] == 0
                {
                    let _ = motiv_set_led(handle, &mut seq, LED_SUB_SOLID_THEME, &[1]);
                    let _ =
                        motiv_set_led(handle, &mut seq, LED_SUB_SOLID_COLOR, &[0xB2, 0xFF, 0x33]);
                }
            }
        }
    }
    if let Some(brightness) = patch.led_brightness {
        motiv_set_led(
            handle,
            &mut seq,
            LED_SUB_BRIGHTNESS,
            &[brightness.clamp(3, 6)],
        )?;
    }
    if let Some(theme) = patch.led_live_theme {
        motiv_set_led(handle, &mut seq, LED_SUB_LIVE_THEME, &[theme.min(4)])?;
    }
    if let Some(hex) = &patch.led_color
        && let Some(rgb) = parse_hex_rgb(hex)
    {
        let _ = motiv_set_led(handle, &mut seq, LED_SUB_SOLID_THEME, &[1]);
        let _ = motiv_set_led(handle, &mut seq, LED_SUB_SOLID_COLOR, &rgb);
        let _ = motiv_set_led(handle, &mut seq, LED_SUB_PULSING_THEME, &[1]);
        let _ = motiv_set_led(handle, &mut seq, LED_SUB_PULSING_COLOR, &rgb);
    }
    Ok(())
}

// ── Shure MV7 (`14ED:1012`) ASCII HID Console ───────────────────────────────────────

fn mv7_ascii_command(handle: &dyn HidDeviceHandle, cmd: &str) -> Result<String> {
    let mut out = [0u8; 65];
    out[0] = 0x00; // Report ID 0 for hidapi on descriptor without report IDs
    let bytes = cmd.as_bytes();
    let copy_len = bytes.len().min(63);
    out[1..=copy_len].copy_from_slice(&bytes[..copy_len]);
    out[1 + copy_len] = 0x00; // NUL-terminated command line
    handle.write(&out)?;

    let mut reply = String::new();
    let mut in_buf = [0u8; 64];
    for _ in 0..4 {
        let n = handle
            .read_timeout(&mut in_buf, MV7_TIMEOUT_MS)
            .unwrap_or(0);
        if n == 0 {
            break;
        }
        let end = in_buf[..n].iter().position(|&b| b == 0).unwrap_or(n);
        reply.push_str(&String::from_utf8_lossy(&in_buf[..end]));
    }
    Ok(reply.trim().to_owned())
}

/// Extract the value part of a Shure MV7 `key=value` ASCII reply line.
#[must_use]
pub fn parse_mv7_kv<'a>(reply: &'a str, key: &str) -> Option<&'a str> {
    for line in reply.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim().eq_ignore_ascii_case(key)
        {
            return Some(v.trim());
        }
    }
    None
}

fn read_mv7_ascii_state(handle: &dyn HidDeviceHandle) -> MicDspState {
    let _ = mv7_ascii_command(handle, "su adm");
    let mut state = MicDspState {
        protocol_variant: "shure_mv7_ascii".to_owned(),
        ..MicDspState::default()
    };

    if let Ok(r) = mv7_ascii_command(handle, "micMute")
        && let Some(v) = parse_mv7_kv(&r, "micMute")
    {
        state.muted = Some(v.eq_ignore_ascii_case("on") || v == "1");
    }
    if let Ok(r) = mv7_ascii_command(handle, "inputGain")
        && let Some(v) = parse_mv7_kv(&r, "inputGain")
        && let Ok(db) = v.trim_end_matches("dB").trim().parse::<f32>()
    {
        state.gain_db = Some(db.clamp(0.0, 36.0));
    }
    if let Ok(r) = mv7_ascii_command(handle, "volume")
        && let Some(v) = parse_mv7_kv(&r, "volume")
        && let Ok(db) = v.trim_end_matches("dB").trim().parse::<i16>()
    {
        state.headphone_volume_db = Some(db.clamp(-24, 0));
    }
    if let Ok(r) = mv7_ascii_command(handle, "lock")
        && let Some(v) = parse_mv7_kv(&r, "lock")
    {
        state.locked = Some(v.eq_ignore_ascii_case("on") || v == "1");
    }
    if let Ok(r) = mv7_ascii_command(handle, "fwVersion")
        && let Some(v) = parse_mv7_kv(&r, "fwVersion")
    {
        state.firmware = Some(v.to_owned());
    }
    state
}

fn apply_mv7_ascii_patch(handle: &dyn HidDeviceHandle, patch: &MicDspPatch) -> Result<()> {
    let _ = mv7_ascii_command(handle, "su adm");
    let was_locked = mv7_ascii_command(handle, "lock")
        .ok()
        .and_then(|r| parse_mv7_kv(&r, "lock").map(|v| v.eq_ignore_ascii_case("on") || v == "1"))
        .unwrap_or(false);

    if was_locked {
        let _ = mv7_ascii_command(handle, "lock off");
    }

    if let Some(muted) = patch.muted {
        let _ = mv7_ascii_command(handle, if muted { "micMute on" } else { "micMute off" })?;
    }
    if let Some(gain) = patch.gain_db {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let db = gain.clamp(0.0, 36.0).round() as u8;
        let _ = mv7_ascii_command(handle, &format!("inputGain +{db}"))?;
    }
    if let Some(vol) = patch.headphone_volume_db {
        let db = vol.clamp(-24, 0);
        let _ = mv7_ascii_command(handle, &format!("volume {db}"))?;
    }

    let final_lock = patch.locked.unwrap_or(was_locked);
    if final_lock {
        let _ = mv7_ascii_command(handle, "lock on");
    } else if patch.locked == Some(false) {
        let _ = mv7_ascii_command(handle, "lock off");
    }
    Ok(())
}

// ── Public Shure MOTIV Entrypoints ──────────────────────────────────────────────────

/// Read full onboard DSP state from a Shure MV7 / MV7+ / MV6 USB microphone.
pub fn shure_read_dsp_state(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
) -> Result<MicDspState> {
    if !is_shure_motiv_mic(device.vid, device.pid) {
        return Err(HidError::UnsupportedCapability {
            device: device.spec.name.clone(),
            capability: "mic_dsp",
        });
    }
    if device.pid == SHURE_MV7_PID {
        Ok(read_mv7_ascii_state(handle))
    } else {
        Ok(read_motiv_binary_state(handle))
    }
}

/// Apply onboard DSP settings to a Shure MV7 / MV7+ / MV6 USB microphone and return the updated state.
pub fn shure_apply_dsp_patch(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
    patch: &MicDspPatch,
) -> Result<MicDspState> {
    if !is_shure_motiv_mic(device.vid, device.pid) {
        return Err(HidError::UnsupportedCapability {
            device: device.spec.name.clone(),
            capability: "mic_dsp",
        });
    }
    if device.pid == SHURE_MV7_PID {
        apply_mv7_ascii_patch(handle, patch)?;
        Ok(read_mv7_ascii_state(handle))
    } else {
        apply_motiv_binary_patch(handle, patch)?;
        Ok(read_motiv_binary_state(handle))
    }
}

// ── HyperX QuadCast S / DuoCast RGB HID (`0xFF90`) ──────────────────────────────────

/// Apply RGB lighting to a `HyperX` `QuadCast` S / `DuoCast` / `QuadCast` 2 S microphone.
pub fn hyperx_mic_set_effect(
    device: &DiscoveredDevice,
    handle: &dyn HidDeviceHandle,
    effect: &LightingEffect,
) -> Result<()> {
    if !is_hyperx_rgb_mic(device.vid, device.pid) {
        return Err(HidError::UnsupportedCapability {
            device: device.spec.name.clone(),
            capability: "lighting",
        });
    }
    let (upper, lower) = match effect {
        LightingEffect::Off => (Rgb::new(0, 0, 0), Rgb::new(0, 0, 0)),
        LightingEffect::Static { color }
        | LightingEffect::BreathingSingle { color }
        | LightingEffect::Reactive { color, .. }
        | LightingEffect::StarlightSingle { color, .. } => (*color, *color),
        LightingEffect::BreathingDual { primary, secondary }
        | LightingEffect::StarlightDual {
            primary, secondary, ..
        } => (*primary, *secondary),
        _ => (Rgb::new(0x00, 0xFF, 0x66), Rgb::new(0x38, 0xBD, 0xF8)),
    };

    // 65-byte HID feature report: Report ID 0x00 + 0x81 color payload (upper & lower zones)
    let mut color_pkt = [0u8; 65];
    color_pkt[0] = 0x00;
    color_pkt[1] = 0x81;
    color_pkt[2] = upper.r;
    color_pkt[3] = upper.g;
    color_pkt[4] = upper.b;
    color_pkt[5] = lower.r;
    color_pkt[6] = lower.g;
    color_pkt[7] = lower.b;
    handle.send_feature_report(&color_pkt)?;

    // Commit / apply packet: 0x04 0xF2
    let mut apply_pkt = [0u8; 65];
    apply_pkt[0] = 0x00;
    apply_pkt[1] = 0x04;
    apply_pkt[2] = 0xF2;
    handle.send_feature_report(&apply_pkt)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc16_ansi_matches_standard_test_vector() {
        // Standard CRC-16/ARC ("123456789") = 0xBB3D
        assert_eq!(crc16_ansi(b"123456789"), 0xBB3D);
    }

    #[test]
    fn motiv_binary_packet_builds_and_verifies_crc() {
        // Build a synthetic RES_GET_FEAT response for gain_db = 18.5 dB (1850 = 0x073A)
        let pkt = build_motiv_packet(7, 0x03, RES_GET_FEAT, &[0x00, 0x01, 0x02, 0x07, 0x3A]);
        let (pfx, feat, val) = parse_motiv_get_response(&pkt).expect("valid MOTIV packet");
        assert_eq!(pfx, 0x00);
        assert_eq!(feat, (0x01, 0x02));
        assert_eq!(val, vec![0x07, 0x3A]);
    }

    #[test]
    fn mv7_ascii_kv_parser_handles_multiline_replies() {
        let reply = "su=adm\r\nmicMute=on\ninputGain=+18\nvolume=-6\n";
        assert_eq!(parse_mv7_kv(reply, "micMute"), Some("on"));
        assert_eq!(parse_mv7_kv(reply, "inputGain"), Some("+18"));
        assert_eq!(parse_mv7_kv(reply, "volume"), Some("-6"));
        assert_eq!(parse_mv7_kv(reply, "missing"), None);
    }
}
