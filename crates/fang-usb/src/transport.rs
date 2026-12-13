//! Cross-platform HID transport traits and native `hidapi` hardware backend.

use std::collections::BTreeMap;
use std::ffi::CString;

use fang_hw::{DeviceRegistry, DeviceSpec, vendor_name_for_vid};
use hidapi::{DeviceInfo, HidApi, HidDevice};
use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::error::{HidError, Result};

/// A discovered Razer HID peripheral ready to open for control transactions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredDevice {
    /// Stable short selector ID (e.g., `viper-v3-pro-wireless` or `viper-v3-pro-wireless-2`).
    pub id: String,
    /// Platform-specific OS HID path.
    pub path: String,
    /// USB Vendor ID (`0x1532`).
    pub vid: u16,
    /// USB Product ID.
    pub pid: u16,
    /// Matched HID interface number.
    pub interface_number: i32,
    /// Matched HID usage page.
    pub usage_page: u16,
    /// Matched HID usage ID.
    pub usage: u16,
    /// Product string reported by USB descriptor.
    pub product_name: Option<String>,
    /// USB descriptor serial number (if exposed).
    pub serial_number: Option<String>,
    /// Matched catalog specification (or generic Razer fallback).
    pub spec: DeviceSpec,
    /// `true` when backed by [`crate::VirtualTransport`] rather than physical USB hardware.
    pub is_virtual: bool,
}

/// Minimal thread-safe handle for exchanging HID feature and interrupt reports.
pub trait HidDeviceHandle: Send + Sync {
    /// Write a feature report buffer (`[report_id, payload...]`).
    fn send_feature_report(&self, data: &[u8]) -> Result<()>;

    /// Read a feature report buffer (`buf[0]` holds `report_id`; returns bytes read).
    fn get_feature_report(&self, buf: &mut [u8]) -> Result<usize>;

    /// Write an HID Output / Interrupt report (`[report_id, payload...]`).
    fn write(&self, _data: &[u8]) -> Result<usize> {
        Err(HidError::Io(
            "HID interrupt write not supported by this handle".to_owned(),
        ))
    }

    /// Read an HID Input / Interrupt report with a bounded millisecond timeout.
    fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
        Err(HidError::Io(
            "HID interrupt read not supported by this handle".to_owned(),
        ))
    }
}

/// Transport abstraction for discovering and opening Razer HID devices.
pub trait HidTransport: Send + Sync {
    /// Enumerate all connected Razer peripherals, selecting the best control endpoint per device.
    fn enumerate(&self, registry: &DeviceRegistry) -> Result<Vec<DiscoveredDevice>>;

    /// Open a [`HidDeviceHandle`] for a previously discovered device.
    fn open(&self, device: &DiscoveredDevice) -> Result<Box<dyn HidDeviceHandle>>;
}

/// Native cross-platform USB HID transport powered by pure-Rust `hidapi`
/// (Linux `hidraw`, Windows `hid.dll` without WinUSB, macOS `IOHIDManager`).
#[derive(Debug, Default)]
pub struct HidApiTransport;

impl HidApiTransport {
    /// Create a new native OS HID transport.
    pub const fn new() -> Self {
        Self
    }
}

struct NativeHidHandle {
    device: std::sync::Mutex<HidDevice>,
}

impl HidDeviceHandle for NativeHidHandle {
    fn send_feature_report(&self, data: &[u8]) -> Result<()> {
        let guard = self
            .device
            .lock()
            .map_err(|_| HidError::Io("HID device lock poisoned".to_owned()))?;
        guard
            .send_feature_report(data)
            .map_err(|e| HidError::Io(format!("SET_FEATURE_REPORT failed: {e}")))
    }

    fn get_feature_report(&self, buf: &mut [u8]) -> Result<usize> {
        let guard = self
            .device
            .lock()
            .map_err(|_| HidError::Io("HID device lock poisoned".to_owned()))?;
        guard
            .get_feature_report(buf)
            .map_err(|e| HidError::Io(format!("GET_FEATURE_REPORT failed: {e}")))
    }

    fn write(&self, data: &[u8]) -> Result<usize> {
        let guard = self
            .device
            .lock()
            .map_err(|_| HidError::Io("HID device lock poisoned".to_owned()))?;
        guard
            .write(data)
            .map_err(|e| HidError::Io(format!("HID write failed: {e}")))
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize> {
        let guard = self
            .device
            .lock()
            .map_err(|_| HidError::Io("HID device lock poisoned".to_owned()))?;
        guard
            .read_timeout(buf, timeout_ms)
            .map_err(|e| HidError::Io(format!("HID read_timeout failed: {e}")))
    }
}

/// Score a HID interface collection to identify the Razer control channel on Windows, Linux, and macOS.
fn score_endpoint(info: &DeviceInfo, spec: &DeviceSpec) -> i32 {
    let iface = info.interface_number();
    let up = info.usage_page();
    let usage = info.usage();

    // Explicit per-device endpoint hints take top priority.
    for (idx, hint) in spec.endpoints.iter().enumerate() {
        let iface_ok = hint.interface.is_none_or(|i| i == iface);
        let up_ok = hint.usage_page.is_none_or(|p| p == up);
        let usage_ok = hint.usage.is_none_or(|u| u == usage);
        if iface_ok && up_ok && usage_ok {
            return 1000 - i32::try_from(idx).unwrap_or(0);
        }
    }

    let mut score = 0;

    // Protocol-specific vendor usage page scoring so multi-vendor control endpoints win cleanly.
    match spec.protocol {
        fang_hw::VendorProtocol::QmkVia if up == 0xFF60 && usage == 0x0061 => {
            score += 500;
        }
        fang_hw::VendorProtocol::HidPlusPlus if up == 0xFF00 => {
            score += if matches!(usage, 0x0001 | 0x0002) {
                450
            } else {
                350
            };
        }
        fang_hw::VendorProtocol::SteelSeries => {
            if up == 0xFFC0 {
                score += 450;
            } else if up == 0xFF00 {
                // Interface 2 (0xFF00) returns EPIPE on SteelSeries wireless dongles.
                score -= 200;
            }
        }
        _ => {}
    }

    // Vendor-defined or Consumer Control collections rarely conflict with OS keyboard/mouse drivers.
    if up >= 0xFF00 {
        score += 120;
    } else if up == 0x000C {
        score += 90;
    } else if up == 0x0001 && usage == 0x0002 {
        // Many Razer keyboards carry the control channel on the secondary mouse collection.
        score += 80;
    } else if up == 0x0001 && usage == 0x0000 {
        score += 75;
    }

    // Razer typically exposes control reports on interface 0 (mice/mats) or interface 2/3 (keyboards).
    match spec.category {
        fang_hw::DeviceCategory::Keyboard | fang_hw::DeviceCategory::Keypad => {
            if iface == 3 || iface == 2 {
                score += 60;
            } else if iface == 1 {
                score += 30;
            }
        }
        _ => {
            if iface == 0 {
                score += 60;
            } else if iface == 1 || iface == 2 {
                score += 35;
            }
        }
    }

    score
}

/// Returns `true` if a USB HID collection represents a user-facing peripheral worth surfacing.
fn is_supported_peripheral(info: &DeviceInfo, registry: &DeviceRegistry) -> bool {
    let vid = info.vendor_id();
    let pid = info.product_id();
    if registry.get_by_vid_pid(vid, pid).is_some() {
        return true;
    }
    let has_product_name = info.product_string().is_some_and(|s| !s.trim().is_empty());
    if vendor_name_for_vid(vid) != "USB HID" && has_product_name {
        return true;
    }
    if !has_product_name {
        return false;
    }
    let up = info.usage_page();
    let usage = info.usage();
    // Standard HID mouse (0x02), joystick (0x04), gamepad (0x05), keyboard (0x06),
    // telephony/headset/mic (0x0B), consumer audio control (0x0C:0x01), or QMK/VIA Raw HID (0xFF60:0x0061).
    (up == 0x0001 && matches!(usage, 0x0002 | 0x0004 | 0x0005 | 0x0006))
        || up == 0x000B
        || (up == 0x000C && usage == 0x0001)
        || (up == 0xFF60 && usage == 0x0061)
}

impl HidTransport for HidApiTransport {
    fn enumerate(&self, registry: &DeviceRegistry) -> Result<Vec<DiscoveredDevice>> {
        let api = HidApi::new().map_err(|e| HidError::BackendInit(e.to_string()))?;

        // Group candidate HID collections by (vid, pid, serial) so multi-interface devices appear once.
        let mut best_by_key: BTreeMap<(u16, u16, String), (i32, DiscoveredDevice)> =
            BTreeMap::new();

        for info in api.device_list() {
            if !is_supported_peripheral(info, registry) {
                continue;
            }

            let vid = info.vendor_id();
            let pid = info.product_id();
            let product_name = info.product_string().map(ToOwned::to_owned);
            let serial_number = info.serial_number().map(ToOwned::to_owned);
            let spec = registry
                .get_by_vid_pid(vid, pid)
                .cloned()
                .unwrap_or_else(|| {
                    DeviceRegistry::generic_hid_device(
                        vid,
                        pid,
                        product_name.as_deref(),
                        info.usage_page(),
                        info.usage(),
                    )
                });

            let score = score_endpoint(info, &spec);
            let path = info.path().to_string_lossy().into_owned();
            let group_key = (vid, pid, serial_number.clone().unwrap_or_default());

            debug!(
                vid = format!("0x{vid:04X}"),
                pid = format!("0x{pid:04X}"),
                vendor = %spec.vendor,
                iface = info.interface_number(),
                usage_page = format!("0x{:04X}", info.usage_page()),
                usage = format!("0x{:04X}", info.usage()),
                score,
                path = %path,
                "evaluated USB HID collection"
            );

            let candidate = DiscoveredDevice {
                id: spec.slug.clone(),
                path,
                vid,
                pid,
                interface_number: info.interface_number(),
                usage_page: info.usage_page(),
                usage: info.usage(),
                product_name,
                serial_number,
                spec,
                is_virtual: false,
            };

            let replace = best_by_key
                .get(&group_key)
                .is_none_or(|(existing_score, _)| score > *existing_score);
            if replace {
                best_by_key.insert(group_key, (score, candidate));
            }
        }

        // Disambiguate IDs if multiple identical PIDs are connected simultaneously.
        let mut slug_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut devices = Vec::with_capacity(best_by_key.len());
        for (_, (_, mut dev)) in best_by_key {
            let count = slug_counts.entry(dev.id.clone()).or_insert(0);
            *count += 1;
            if *count > 1 {
                dev.id = format!("{}-{}", dev.id, *count);
            }
            devices.push(dev);
        }

        Ok(devices)
    }

    fn open(&self, device: &DiscoveredDevice) -> Result<Box<dyn HidDeviceHandle>> {
        let api = HidApi::new().map_err(|e| HidError::BackendInit(e.to_string()))?;
        let c_path = CString::new(device.path.as_str()).map_err(|e| HidError::OpenFailed {
            path: device.path.clone(),
            reason: e.to_string(),
        })?;
        let handle = api
            .open_path(c_path.as_c_str())
            .map_err(|e| HidError::OpenFailed {
                path: device.path.clone(),
                reason: e.to_string(),
            })?;

        Ok(Box::new(NativeHidHandle {
            device: std::sync::Mutex::new(handle),
        }))
    }
}
