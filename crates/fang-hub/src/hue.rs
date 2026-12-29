//! Zero-dependency local LAN Philips Hue Bridge integration.
//!
//! Communicates directly with a Philips Hue Bridge over local HTTP/1.1 (`http://<bridge_ip>/api`)
//! with no cloud account, no external HTTP crates, and no `unsafe` Rust.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::Duration;

use fang_presets::ProfileStore;
use fang_wire::{LightingEffect, Rgb};
use serde::{Deserialize, Serialize};

const HUE_TIMEOUT: Duration = Duration::from_millis(2500);

/// Persisted Philips Hue Bridge configuration stored in `%APPDATA%\fang\hue.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HueConfig {
    /// Local LAN IPv4 address of the Philips Hue Bridge (e.g., `"192.168.1.50"`).
    #[serde(default)]
    pub bridge_ip: String,
    /// Paired Hue Bridge local API username (generated after pressing the physical Link button).
    #[serde(default)]
    pub username: String,
    /// When `true`, changing any peripheral's RGB lighting in Fang also syncs selected Hue lights.
    #[serde(default)]
    pub sync_with_lighting: bool,
    /// Subset of Hue light IDs to sync (empty = sync all reachable lights).
    #[serde(default)]
    pub selected_light_ids: Vec<String>,
}

/// Live Philips Hue light state returned by `GET /api/v1/hue/status`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HueLight {
    /// Numeric Hue light ID (e.g. `"1"`, `"2"`).
    pub id: String,
    /// Friendly light name configured in the Hue app.
    pub name: String,
    /// Whether the light is currently powered on.
    pub on: bool,
    /// Current brightness (`0..=100`%).
    pub brightness_percent: u8,
    /// Whether the bridge reports the light as reachable.
    pub reachable: bool,
    /// Optional Hue product name (e.g. `"Hue play"`, `"Hue lightstrip plus"`).
    pub product_name: String,
}

/// Request payload for `POST /api/v1/hue/lights/{id}`.
#[derive(Debug, Clone, Deserialize)]
pub struct HueLightPatch {
    /// Optional power toggle (`true` = on, `false` = off).
    pub on: Option<bool>,
    /// Optional brightness (`0..=100`%).
    pub brightness_percent: Option<u8>,
    /// Optional sRGB color (converted to CIE 1931 `xy`).
    pub color: Option<Rgb>,
}

/// Combined Hue status returned to the Gear Deck UI.
#[derive(Debug, Clone, Serialize)]
pub struct HueStatus {
    /// Whether a bridge IP and paired username are configured.
    pub paired: bool,
    /// Saved bridge IP address.
    pub bridge_ip: String,
    /// Whether peripheral RGB changes automatically sync to Hue.
    pub sync_with_lighting: bool,
    /// Selected light IDs for sync.
    pub selected_light_ids: Vec<String>,
    /// Live lights reported by the bridge.
    pub lights: Vec<HueLight>,
    /// Optional diagnostic error if the bridge was unreachable.
    pub error: Option<String>,
}

fn hue_config_path() -> PathBuf {
    ProfileStore::default_dir()
        .parent()
        .map_or_else(|| PathBuf::from("."), PathBuf::from)
        .join("hue.json")
}

/// Load persisted Philips Hue configuration from disk.
#[must_use]
pub fn load_hue_config() -> HueConfig {
    std::fs::read_to_string(hue_config_path())
        .ok()
        .and_then(|raw| serde_json::from_str::<HueConfig>(&raw).ok())
        .unwrap_or_default()
}

/// Save Philips Hue configuration to disk.
pub fn save_hue_config(cfg: &HueConfig) -> Result<(), String> {
    let path = hue_config_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("failed to serialize Hue config: {e}"))?;
    std::fs::write(path, json).map_err(|e| format!("failed to write Hue config: {e}"))
}

/// Convert 24-bit sRGB into Philips Hue Wide-Gamut CIE 1931 `(x, y)` coordinates.
#[must_use]
pub fn srgb_to_hue_xy(rgb: Rgb) -> (f32, f32) {
    let linearize = |c: u8| -> f32 {
        let v = f32::from(c) / 255.0;
        if v > 0.04045 {
            ((v + 0.055) / 1.055).powf(2.4)
        } else {
            v / 12.92
        }
    };
    let red = linearize(rgb.r);
    let green = linearize(rgb.g);
    let blue = linearize(rgb.b);

    let x_big = red * 0.664_511 + green * 0.154_324 + blue * 0.162_028;
    let y_big = red * 0.283_881 + green * 0.668_433 + blue * 0.047_685;
    let z_big = red * 0.000_088 + green * 0.072_310 + blue * 0.986_039;
    let sum = x_big + y_big + z_big;
    if sum <= f32::EPSILON {
        return (0.3127, 0.3290); // D65 white
    }
    let cie_x = (x_big / sum).clamp(0.0, 1.0);
    let cie_y = (y_big / sum).clamp(0.0, 1.0);
    (
        (cie_x * 10_000.0).round() / 10_000.0,
        (cie_y * 10_000.0).round() / 10_000.0,
    )
}

/// Minimal local-LAN HTTP/1.1 JSON client for Philips Hue Bridge port 80.
fn hue_http_json(
    bridge_ip: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<serde_json::Value, String> {
    let host = bridge_ip.trim();
    if host.is_empty() {
        return Err("Philips Hue Bridge IP address is empty".to_owned());
    }
    let addr_str = if host.contains(':') {
        host.to_owned()
    } else {
        format!("{host}:80")
    };
    let addr: SocketAddr = addr_str
        .to_socket_addrs()
        .map_err(|e| format!("invalid Hue Bridge address `{host}`: {e}"))?
        .next()
        .ok_or_else(|| format!("could not resolve Hue Bridge `{host}`"))?;

    let mut stream = TcpStream::connect_timeout(&addr, HUE_TIMEOUT)
        .map_err(|e| format!("could not connect to Hue Bridge at {host}: {e}"))?;
    let _ = stream.set_read_timeout(Some(HUE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HUE_TIMEOUT));

    let payload = body.unwrap_or("");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
        payload.len()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("failed to send request to Hue Bridge: {e}"))?;

    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw);
    let (_, resp_body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response from Hue Bridge".to_owned())?;
    let trimmed = decode_possible_chunked(resp_body.trim());
    serde_json::from_str::<serde_json::Value>(&trimmed)
        .map_err(|e| format!("invalid JSON from Hue Bridge: {e}"))
}

fn decode_possible_chunked(body: &str) -> String {
    if body.starts_with('{') || body.starts_with('[') {
        return body.to_owned();
    }
    // Strip chunk-size lines if the bridge sent Transfer-Encoding: chunked.
    let mut out = String::new();
    let mut lines = body.lines();
    while let Some(size_line) = lines.next() {
        let Ok(len) = usize::from_str_radix(size_line.trim(), 16) else {
            break;
        };
        if len == 0 {
            break;
        }
        if let Some(chunk) = lines.next() {
            out.push_str(chunk);
        }
    }
    if out.is_empty() { body.to_owned() } else { out }
}

/// Pair with a Philips Hue Bridge after the user presses its physical Link button.
pub fn pair_bridge(bridge_ip: &str) -> Result<HueConfig, String> {
    let val = hue_http_json(
        bridge_ip,
        "POST",
        "/api",
        Some(r#"{"devicetype":"fang#geardeck"}"#),
    )?;
    if let Some(arr) = val.as_array()
        && let Some(first) = arr.first()
    {
        if let Some(user) = first
            .get("success")
            .and_then(|s| s.get("username"))
            .and_then(serde_json::Value::as_str)
        {
            let mut cfg = load_hue_config();
            bridge_ip.trim().clone_into(&mut cfg.bridge_ip);
            user.clone_into(&mut cfg.username);
            cfg.sync_with_lighting = true;
            save_hue_config(&cfg)?;
            return Ok(cfg);
        }
        if let Some(desc) = first
            .get("error")
            .and_then(|e| e.get("description"))
            .and_then(serde_json::Value::as_str)
        {
            if desc.to_ascii_lowercase().contains("link button") {
                return Err(
                    "Press the round Link button on top of your Philips Hue Bridge, then click Pair again."
                        .to_owned(),
                );
            }
            return Err(format!("Hue Bridge error: {desc}"));
        }
    }
    Err("Unexpected response from Philips Hue Bridge".to_owned())
}

/// Query all lights from a paired Philips Hue Bridge.
pub fn list_lights(cfg: &HueConfig) -> Result<Vec<HueLight>, String> {
    if cfg.bridge_ip.trim().is_empty() || cfg.username.trim().is_empty() {
        return Ok(Vec::new());
    }
    let path = format!("/api/{}/lights", cfg.username.trim());
    let val = hue_http_json(&cfg.bridge_ip, "GET", &path, None)?;
    let Some(map) = val.as_object() else {
        return Err("Hue Bridge returned unexpected lights payload (try re-pairing)".to_owned());
    };
    let mut sorted: BTreeMap<u32, HueLight> = BTreeMap::new();
    for (id, entry) in map {
        let state = entry.get("state");
        let on = state
            .and_then(|s| s.get("on"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let bri = state
            .and_then(|s| s.get("bri"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(254)
            .min(254);
        let reachable = state
            .and_then(|s| s.get("reachable"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let name = entry
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Hue Light")
            .to_owned();
        let product_name = entry
            .get("productname")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Philips Hue")
            .to_owned();
        let sort_key = id.parse::<u32>().unwrap_or(u32::MAX);
        sorted.insert(
            sort_key,
            HueLight {
                id: id.clone(),
                name,
                on,
                brightness_percent: ((bri * 100) / 254).min(100) as u8,
                reachable,
                product_name,
            },
        );
    }
    Ok(sorted.into_values().collect())
}

/// Read combined Hue status + live lights for the Gear Deck UI.
#[must_use]
pub fn get_hue_status() -> HueStatus {
    let cfg = load_hue_config();
    let paired = !cfg.bridge_ip.trim().is_empty() && !cfg.username.trim().is_empty();
    let (lights, error) = if paired {
        match list_lights(&cfg) {
            Ok(list) => (list, None),
            Err(e) => (Vec::new(), Some(e)),
        }
    } else {
        (Vec::new(), None)
    };
    HueStatus {
        paired,
        bridge_ip: cfg.bridge_ip,
        sync_with_lighting: cfg.sync_with_lighting,
        selected_light_ids: cfg.selected_light_ids,
        lights,
        error,
    }
}

/// Apply a power, brightness, or RGB color patch to a single Hue light (or `"all"`).
pub fn apply_light_patch(
    cfg: &HueConfig,
    light_id: &str,
    patch: &HueLightPatch,
) -> Result<(), String> {
    if cfg.bridge_ip.trim().is_empty() || cfg.username.trim().is_empty() {
        return Err("Philips Hue Bridge is not paired yet".to_owned());
    }
    let mut payload = serde_json::Map::new();
    if let Some(on) = patch.on {
        payload.insert("on".to_owned(), serde_json::Value::Bool(on));
    }
    if let Some(pct) = patch.brightness_percent {
        let bri = u8::try_from(((u16::from(pct.min(100)) * 254) / 100).max(1)).unwrap_or(254);
        payload.insert("bri".to_owned(), serde_json::Value::from(bri));
    }
    if let Some(rgb) = patch.color {
        let (x, y) = srgb_to_hue_xy(rgb);
        payload.insert("xy".to_owned(), serde_json::json!([x, y]));
        if patch.on.is_none() {
            payload.insert("on".to_owned(), serde_json::Value::Bool(true));
        }
    }
    let body = serde_json::Value::Object(payload).to_string();

    let target_ids: Vec<String> = if light_id == "all" {
        if cfg.selected_light_ids.is_empty() {
            list_lights(cfg)?.into_iter().map(|l| l.id).collect()
        } else {
            cfg.selected_light_ids.clone()
        }
    } else {
        vec![light_id.to_owned()]
    };

    for target_id in target_ids {
        let endpoint = format!("/api/{}/lights/{target_id}/state", cfg.username.trim());
        let _ = hue_http_json(&cfg.bridge_ip, "PUT", &endpoint, Some(&body))?;
    }
    Ok(())
}

/// Mirror a peripheral RGB lighting effect to Philips Hue when `sync_with_lighting` is enabled.
pub fn sync_effect_if_enabled(effect: &LightingEffect) {
    let cfg = load_hue_config();
    if !cfg.sync_with_lighting || cfg.bridge_ip.trim().is_empty() || cfg.username.trim().is_empty()
    {
        return;
    }
    let patch = match effect {
        LightingEffect::Off => HueLightPatch {
            on: Some(false),
            brightness_percent: None,
            color: None,
        },
        LightingEffect::Static { color }
        | LightingEffect::BreathingSingle { color }
        | LightingEffect::BreathingDual { primary: color, .. }
        | LightingEffect::Reactive { color, .. } => HueLightPatch {
            on: Some(true),
            brightness_percent: None,
            color: Some(*color),
        },
        _ => return,
    };
    let _ = apply_light_patch(&cfg, "all", &patch);
}
