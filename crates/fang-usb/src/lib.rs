//! # `fang-usb`
//!
//! Cross-platform pure-Rust userspace USB HID driver for Razer peripherals.
//!
//! - [`HidApiTransport`]: Talks directly to OS HID APIs (Linux `hidraw`, Windows `hid.dll`
//!   without WinUSB, macOS `IOHIDManager`) with zero kernel modules.
//! - [`VirtualTransport`]: Wire-accurate in-memory Razer hardware simulator for deterministic
//!   integration tests and `--virtual` demo mode.
//! - [`DeviceSession`]: High-level ergonomic peripheral driver with retry logic, per-device
//!   quirk timing, transaction ID routing, and packet trace capture.

pub mod error;
pub mod mic;
pub mod multi_vendor;
pub mod session;
pub mod transport;
pub mod udev;
pub mod virtual_hw;

pub use error::{HidError, Result};
pub use mic::{MicDspPatch, MicDspState, is_hyperx_rgb_mic, is_shure_motiv_mic};
pub use multi_vendor::supports_live_protocol;
pub use session::{DeviceSession, DeviceSnapshot, PacketTraceEntry};
pub use transport::{DiscoveredDevice, HidApiTransport, HidDeviceHandle, HidTransport};
pub use udev::generate_udev_rules;
pub use virtual_hw::{VirtualFirmwareState, VirtualTransport};

#[cfg(test)]
mod tests {
    use fang_hw::DeviceRegistry;
    use fang_wire::{
        DeviceMode, DpiStages, DpiValue, KeyFunction, KeyLayer, KeyMapping, LightingEffect,
        PollingRate, Rgb, ScrollMode, Storage,
    };

    use super::*;

    #[test]
    fn virtual_desk_end_to_end_wire_protocol_controls() {
        let registry = DeviceRegistry::builtin();
        let transport = VirtualTransport::demo_desk(&registry);
        let devices = transport
            .enumerate(&registry)
            .expect("enumerate virtual desk");
        assert_eq!(devices.len(), 4);

        // Exercise Viper V3 Pro Wireless: DPI, DPI stages, 8000Hz HyperPolling, battery, idle timer
        let viper = devices
            .iter()
            .find(|d| d.id == "viper-v3-pro-wireless")
            .expect("viper");
        let handle = transport.open(viper).expect("open viper");
        let mut session = DeviceSession::new(viper.clone(), handle);

        assert_eq!(session.firmware_version().unwrap().to_string(), "v1.12");
        assert_eq!(session.device_mode().unwrap(), DeviceMode::Normal);

        session.set_dpi(DpiValue::xy(1800, 1800), false).unwrap();
        assert_eq!(session.dpi().unwrap(), DpiValue::symmetric(1800));

        let stages = DpiStages {
            active_stage: 3,
            stages: vec![
                DpiValue::symmetric(400),
                DpiValue::symmetric(800),
                DpiValue::symmetric(1600),
            ],
        };
        session.set_dpi_stages(&stages).unwrap();
        assert_eq!(session.dpi_stages().unwrap(), stages);
        assert_eq!(session.dpi().unwrap(), DpiValue::symmetric(1600));

        session.set_polling_rate(PollingRate::Hz8000).unwrap();
        assert_eq!(session.polling_rate().unwrap(), PollingRate::Hz8000);

        let bat = session.battery().unwrap();
        assert_eq!(bat.percent, 84);
        assert!(!bat.charging);

        session.set_idle_time(420).unwrap();
        assert_eq!(session.idle_time().unwrap(), 420);

        // Verify packet trace recorded every wire exchange
        assert!(!session.packet_trace().is_empty());

        // Exercise Basilisk V3 Pro Wireless: scroll wheel + Smart-Reel + Extended Matrix RGB
        let basilisk = devices
            .iter()
            .find(|d| d.id == "basilisk-v3-pro-wireless")
            .expect("basilisk");
        let b_handle = transport.open(basilisk).expect("open basilisk");
        let mut b_session = DeviceSession::new(basilisk.clone(), b_handle);

        b_session.set_scroll_mode(ScrollMode::FreeSpin).unwrap();
        assert_eq!(b_session.scroll_mode().unwrap(), ScrollMode::FreeSpin);
        b_session.set_smart_reel(false).unwrap();
        assert!(!b_session.smart_reel().unwrap());
        b_session
            .set_effect(
                &LightingEffect::Static {
                    color: Rgb::RAZER_GREEN,
                },
                Storage::NoStore,
                None,
            )
            .unwrap();
        b_session
            .set_brightness(255, Storage::NoStore, None)
            .unwrap();
        assert_eq!(b_session.brightness(None).unwrap(), 255);

        // Exercise BlackWidow V4 Pro 75%: onboard Fn key mapping round-trip
        let kbd = devices
            .iter()
            .find(|d| d.id == "blackwidow-v4-pro-75")
            .expect("keyboard");
        let k_handle = transport.open(kbd).expect("open keyboard");
        let mut k_session = DeviceSession::new(kbd.clone(), k_handle);
        let mapped = k_session.key_mapping(1, 26, KeyLayer::Hypershift).unwrap();
        assert_eq!(
            mapped.function,
            KeyFunction::KeyCode {
                modifiers: 0,
                hid_usage: 0x46
            }
        );

        let updated = KeyMapping {
            profile: 1,
            key_id: 26,
            layer: KeyLayer::Hypershift,
            function: KeyFunction::KeyCode {
                modifiers: 0x02, // LShift + PrintScreen
                hid_usage: 0x46,
            },
        };
        k_session.set_key_mapping(&updated).unwrap();
        assert_eq!(
            k_session.key_mapping(1, 26, KeyLayer::Hypershift).unwrap(),
            updated
        );
    }

    #[test]
    fn udev_rules_include_vendor_wildcard_and_known_pids() {
        let registry = DeviceRegistry::builtin();
        let rules = generate_udev_rules(&registry);
        assert!(rules.contains("ATTRS{idVendor}==\"1532\", TAG+=\"uaccess\""));
        assert!(rules.contains("ATTRS{idProduct}==\"00c1\""));
        assert!(rules.contains("root-Ultima/Fang"));
    }
}
