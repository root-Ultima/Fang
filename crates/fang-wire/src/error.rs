//! Typed errors for the Razer 90-byte USB HID wire protocol.

use thiserror::Error;

use crate::report::ReportStatus;

/// Errors produced while encoding, validating, or decoding Razer HID reports.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    /// Raw buffer had an unexpected length (expected 90 bytes, or 91 with report ID).
    #[error("invalid report length: expected {expected} bytes, got {actual}")]
    InvalidReportLength {
        /// Expected byte length.
        expected: usize,
        /// Actual byte length received.
        actual: usize,
    },

    /// Payload argument count exceeded the 80-byte protocol limit.
    #[error("payload data size {actual} exceeds maximum of {max} bytes")]
    PayloadTooLarge {
        /// Maximum permitted payload length.
        max: usize,
        /// Supplied payload length.
        actual: usize,
    },

    /// XOR checksum at byte 88 did not match bytes `2..88`.
    #[error("CRC mismatch: expected 0x{expected:02X}, got 0x{actual:02X}")]
    CrcMismatch {
        /// Computed XOR checksum.
        expected: u8,
        /// Checksum byte present in packet.
        actual: u8,
    },

    /// Device returned a non-successful status byte in byte 0.
    #[error("device returned error status: {status:?}")]
    DeviceStatus {
        /// Status code reported by device firmware.
        status: ReportStatus,
    },

    /// Response echoed a different command class/ID or packet counter than requested.
    #[error(
        "response mismatch: expected class 0x{expected_class:02X}/cmd 0x{expected_cmd:02X}, got class 0x{actual_class:02X}/cmd 0x{actual_cmd:02X}"
    )]
    ResponseMismatch {
        /// Requested command class.
        expected_class: u8,
        /// Requested command ID.
        expected_cmd: u8,
        /// Echoed command class.
        actual_class: u8,
        /// Echoed command ID.
        actual_cmd: u8,
    },

    /// Invalid or unsupported value supplied for a protocol field.
    #[error("invalid parameter `{field}`: {reason}")]
    InvalidParameter {
        /// Parameter name.
        field: &'static str,
        /// Human-readable reason.
        reason: String,
    },

    /// Failed to parse a hexadecimal RGB color string.
    #[error("invalid hex color `{input}`: expected RRGGBB or #RRGGBB")]
    InvalidColor {
        /// Unparseable input string.
        input: String,
    },
}

/// Convenience result alias for `fang-wire`.
pub type Result<T> = std::result::Result<T, ProtocolError>;
