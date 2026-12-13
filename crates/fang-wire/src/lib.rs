//! # `fang-wire`
//!
//! Clean-room, pure-Rust implementation of the Razer 90-byte USB HID Feature Report wire protocol.
//! Zero OS dependencies, zero `unsafe` code, and deterministic byte-level encoding/decoding for
//! mice, keyboards, mousemats, wireless dongles, docks, and Chroma lighting peripherals.

pub mod commands;
pub mod error;
pub mod report;
pub mod types;

pub use error::{ProtocolError, Result};
pub use report::{
    DEFAULT_REPORT_ID, HID_BUFFER_LEN, MAX_ARGUMENTS, RAZER_VID, REPORT_LEN, RazerReport,
    ReportStatus,
};
pub use types::{
    BatteryStatus, DeviceMode, DongleLedMode, DpiStages, DpiValue, EditionColor, FirmwareVersion,
    KeyFunction, KeyLayer, KeyMapping, KeyboardLayout, KeyswitchMode, LedId, LightingEffect,
    LightingRegion, PollingProtocol, PollingRate, Rgb, ScrollMode, Storage, WaveDirection,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_open_wire_specification() {
        // Extended matrix static red: 00 3f 0000 00 09 0f 02 01 05 01 00 00 01 ff 00 00
        let report = commands::extended_matrix_effect(
            Storage::VarStore,
            LedId::Backlight,
            &LightingEffect::Static {
                color: Rgb::new(0xFF, 0x00, 0x00),
            },
        )
        .with_transaction_id(0x3F);

        let bytes = report.to_bytes();
        assert_eq!(bytes.len(), REPORT_LEN);
        assert_eq!(bytes[0], 0x00);
        assert_eq!(bytes[1], 0x3F);
        assert_eq!(bytes[5], 0x09);
        assert_eq!(bytes[6], 0x0F);
        assert_eq!(bytes[7], 0x02);
        assert_eq!(
            &bytes[8..17],
            &[0x01, 0x05, 0x01, 0x00, 0x00, 0x01, 0xFF, 0x00, 0x00]
        );

        let expected_crc = bytes[2..88].iter().fold(0u8, |acc, &b| acc ^ b);
        assert_eq!(bytes[88], expected_crc);
        assert_eq!(bytes[89], 0x00);

        let parsed = RazerReport::from_bytes(&bytes).expect("round-trip parse");
        parsed.verify_crc().expect("valid CRC");
        assert_eq!(parsed.command_class, 0x0F);
        assert_eq!(parsed.command_id, 0x02);
    }

    #[test]
    fn hid_buffer_prefixes_custom_report_id() {
        let report = commands::get_firmware_version().with_transaction_id(0x1F);
        let hid_buf = report.to_hid_buffer(0x07);
        assert_eq!(hid_buf.len(), HID_BUFFER_LEN);
        assert_eq!(hid_buf[0], 0x07);
        let decoded = RazerReport::from_hid_buffer(&hid_buf).expect("decode 91-byte buffer");
        assert_eq!(decoded.transaction_id, 0x1F);
        assert_eq!(decoded.command_class, 0x00);
        assert_eq!(decoded.command_id, 0x81);
        assert!(decoded.is_get());
    }

    #[test]
    fn dpi_xy_and_stages_round_trip() {
        let set_dpi = commands::set_dpi_xy(Storage::NoStore, DpiValue::xy(1600, 3200));
        assert_eq!(commands::decode_dpi_xy(&set_dpi), DpiValue::xy(1600, 3200));

        let stages = DpiStages {
            active_stage: 2,
            stages: vec![
                DpiValue::symmetric(800),
                DpiValue::symmetric(1600),
                DpiValue::xy(3200, 3600),
            ],
        };
        let req = commands::set_dpi_stages(Storage::VarStore, &stages).expect("encode stages");
        assert_eq!(req.command_class, 0x04);
        assert_eq!(req.command_id, 0x06);
        assert_eq!(req.data_size, 0x26);
        assert_eq!(commands::decode_dpi_stages(&req), stages);
    }

    #[test]
    fn polling_rates_encode_classic_and_hyperpolling() {
        let classic = commands::set_polling_rate_classic(PollingRate::Hz1000).expect("1000 Hz");
        assert_eq!(classic.arguments[0], 0x01);
        assert_eq!(
            commands::decode_polling_rate_classic(&classic).expect("decode"),
            PollingRate::Hz1000
        );
        assert!(commands::set_polling_rate_classic(PollingRate::Hz8000).is_err());

        let hyper = commands::set_polling_rate_v2(PollingRate::Hz8000, 0x00);
        assert_eq!(hyper.command_id, 0x40);
        assert_eq!(hyper.arguments[1], 0x01);
        assert_eq!(
            commands::decode_polling_rate_v2(&hyper).expect("decode v2"),
            PollingRate::Hz8000
        );
    }

    #[test]
    fn device_mode_blocks_factory_test_mode() {
        assert_eq!(DeviceMode::from_byte(0x02), DeviceMode::Normal);
        assert_eq!(DeviceMode::from_byte(0x03), DeviceMode::Driver);
        let req = commands::set_device_mode(DeviceMode::Normal);
        assert_eq!(req.arguments[0], 0x00);
        assert_eq!(req.arguments[1], 0x00);
    }

    #[test]
    fn onboard_key_mapping_round_trip_matches_hardware_capture() {
        // Verified BlackWidow V4 Pro 75% Fn+P -> Print Screen (02/0D [1, 26, 1, 2, 2, 0, 0x46])
        let mapping = KeyMapping {
            profile: 1,
            key_id: 26,
            layer: KeyLayer::Hypershift,
            function: KeyFunction::KeyCode {
                modifiers: 0,
                hid_usage: 0x46,
            },
        };
        let req = commands::set_key_mapping(false, &mapping).expect("encode keymap");
        assert_eq!(req.command_class, 0x02);
        assert_eq!(req.command_id, 0x0D);
        assert_eq!(req.data_size, 0x50);
        assert_eq!(&req.arguments[..7], &[1, 26, 1, 2, 2, 0, 0x46]);
        assert_eq!(commands::decode_key_mapping(&req), mapping);
    }

    #[test]
    fn rgb_parsing_supports_hex_and_names() {
        assert_eq!(Rgb::parse("#00ff66").unwrap(), Rgb::new(0x00, 0xFF, 0x66));
        assert_eq!(Rgb::parse("FF3300").unwrap(), Rgb::new(0xFF, 0x33, 0x00));
        assert_eq!(Rgb::parse("razer").unwrap(), Rgb::RAZER_GREEN);
        assert!(Rgb::parse("not-a-color").is_err());
    }

    #[test]
    fn battery_normalization_is_accurate() {
        assert_eq!(BatteryStatus::from_raw(0, false).percent, 0);
        assert_eq!(BatteryStatus::from_raw(128, false).percent, 50);
        assert_eq!(BatteryStatus::from_raw(255, true).percent, 100);
    }
}
