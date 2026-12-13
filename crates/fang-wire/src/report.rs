//! 90-byte Razer USB HID Feature Report wire representation and CRC calculation.

use crate::error::{ProtocolError, Result};

/// Official USB Vendor ID assigned to Razer USA, Ltd.
pub const RAZER_VID: u16 = 0x1532;

/// Fixed wire size of a Razer HID feature report (excluding the leading HID report ID byte).
pub const REPORT_LEN: usize = 90;

/// Fixed wire size of a HIDAPI feature report buffer (`report_id` + 90-byte report).
pub const HID_BUFFER_LEN: usize = REPORT_LEN + 1;

/// Maximum number of argument bytes carried inside a single Razer report.
pub const MAX_ARGUMENTS: usize = 80;

/// Default HID feature report ID used by nearly all Razer devices.
pub const DEFAULT_REPORT_ID: u8 = 0x00;

/// Status byte at offset 0 of a 90-byte Razer report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReportStatus {
    /// `0x00` — Fresh command sent from host to device.
    New,
    /// `0x01` — Device firmware is busy processing a prior request.
    Busy,
    /// `0x02` — Command completed successfully.
    Successful,
    /// `0x03` — Command failed on the device.
    Failure,
    /// `0x04` — Command timed out / wireless receiver received no answer from peripheral.
    Timeout,
    /// `0x05` — Command is not supported by this device's firmware.
    NotSupported,
    /// Any undocumented status byte returned by firmware.
    Unknown(u8),
}

impl ReportStatus {
    /// Convert a raw wire byte into a [`ReportStatus`].
    pub const fn from_byte(byte: u8) -> Self {
        match byte {
            0x00 => Self::New,
            0x01 => Self::Busy,
            0x02 => Self::Successful,
            0x03 => Self::Failure,
            0x04 => Self::Timeout,
            0x05 => Self::NotSupported,
            other => Self::Unknown(other),
        }
    }

    /// Encode this status back to its raw wire byte.
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::New => 0x00,
            Self::Busy => 0x01,
            Self::Successful => 0x02,
            Self::Failure => 0x03,
            Self::Timeout => 0x04,
            Self::NotSupported => 0x05,
            Self::Unknown(b) => b,
        }
    }

    /// Returns `true` if the firmware reported command success (`0x02`).
    pub const fn is_ok(self) -> bool {
        matches!(self, Self::Successful)
    }

    /// Returns `true` if the caller should retry reading or re-sending.
    pub const fn is_retryable(self) -> bool {
        matches!(self, Self::New | Self::Busy | Self::Timeout)
    }
}

/// A 90-byte Razer USB HID Feature Report.
///
/// Wire layout (bytes `0..90`):
/// - `0`: `status` (`0x00` new, `0x01` busy, `0x02` ok, `0x03` fail, `0x04` timeout, `0x05` unsupported)
/// - `1`: `transaction_id` (device/command-group specific: `0x1F`, `0x3F`, `0x9F`, `0xFF`)
/// - `2..4`: `remaining_packets` (big-endian `u16`)
/// - `4`: `protocol_type` (`0x00`)
/// - `5`: `data_size` (number of valid argument bytes, `0..=80`)
/// - `6`: `command_class`
/// - `7`: `command_id` (bit 7 `0x80` set for GET/read commands)
/// - `8..88`: `arguments` (`[u8; 80]`)
/// - `88`: `crc` (XOR of bytes `2..88`)
/// - `89`: `reserved` (`0x00`)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RazerReport {
    /// Status byte (offset 0).
    pub status: ReportStatus,
    /// Transaction identifier (offset 1). Must be non-zero on wire (`0xFF` fallback).
    pub transaction_id: u8,
    /// Remaining packets in a multi-packet sequence (offsets 2..4, big-endian).
    pub remaining_packets: u16,
    /// Protocol type (offset 4, always `0x00`).
    pub protocol_type: u8,
    /// Active payload length in `arguments` (offset 5, `0..=80`).
    pub data_size: u8,
    /// Command class (offset 6).
    pub command_class: u8,
    /// Command ID (offset 7, high bit = GET).
    pub command_id: u8,
    /// Command argument buffer (offsets 8..88).
    pub arguments: [u8; MAX_ARGUMENTS],
    /// XOR checksum over bytes `2..88` (offset 88).
    pub crc: u8,
    /// Reserved trailing byte (offset 89, always `0x00`).
    pub reserved: u8,
}

impl RazerReport {
    /// Construct a new host-to-device request report with zeroed arguments.
    pub const fn new(command_class: u8, command_id: u8, data_size: u8) -> Self {
        Self {
            status: ReportStatus::New,
            transaction_id: 0xFF,
            remaining_packets: 0,
            protocol_type: 0x00,
            data_size,
            command_class,
            command_id,
            arguments: [0u8; MAX_ARGUMENTS],
            crc: 0x00,
            reserved: 0x00,
        }
    }

    /// Return a copy of this report with a specific non-zero transaction ID.
    #[must_use]
    pub const fn with_transaction_id(mut self, transaction_id: u8) -> Self {
        self.transaction_id = if transaction_id == 0x00 {
            0xFF
        } else {
            transaction_id
        };
        self
    }

    /// Returns `true` if the command ID has the GET/read-only direction bit (`0x80`) set.
    pub const fn is_get(&self) -> bool {
        (self.command_id & 0x80) != 0
    }

    /// Compute the XOR checksum across bytes `2..88` of the wire encoding.
    pub fn calculate_crc(&self) -> u8 {
        let rem = self.remaining_packets.to_be_bytes();
        let mut crc = rem[0]
            ^ rem[1]
            ^ self.protocol_type
            ^ self.data_size
            ^ self.command_class
            ^ self.command_id;
        for &byte in &self.arguments {
            crc ^= byte;
        }
        crc
    }

    /// Ensure `transaction_id` is non-zero and update `self.crc` to the computed checksum.
    pub fn finalize(&mut self) {
        if self.transaction_id == 0x00 {
            self.transaction_id = 0xFF;
        }
        self.crc = self.calculate_crc();
    }

    /// Verify that the stored `crc` matches the XOR checksum of bytes `2..88`.
    pub fn verify_crc(&self) -> Result<()> {
        let expected = self.calculate_crc();
        if self.crc == expected {
            Ok(())
        } else {
            Err(ProtocolError::CrcMismatch {
                expected,
                actual: self.crc,
            })
        }
    }

    /// Serialize this report into its exact 90-byte wire form (recomputing CRC).
    pub fn to_bytes(&self) -> [u8; REPORT_LEN] {
        let mut buf = [0u8; REPORT_LEN];
        let rem = self.remaining_packets.to_be_bytes();
        let tx = if self.transaction_id == 0x00 {
            0xFF
        } else {
            self.transaction_id
        };

        buf[0] = self.status.to_byte();
        buf[1] = tx;
        buf[2] = rem[0];
        buf[3] = rem[1];
        buf[4] = self.protocol_type;
        buf[5] = self.data_size;
        buf[6] = self.command_class;
        buf[7] = self.command_id;
        buf[8..88].copy_from_slice(&self.arguments);
        buf[88] = self.calculate_crc();
        buf[89] = self.reserved;
        buf
    }

    /// Serialize into a 91-byte HIDAPI buffer prefixed with `report_id`.
    pub fn to_hid_buffer(&self, report_id: u8) -> [u8; HID_BUFFER_LEN] {
        let mut buf = [0u8; HID_BUFFER_LEN];
        buf[0] = report_id;
        buf[1..].copy_from_slice(&self.to_bytes());
        buf
    }

    /// Parse a 90-byte raw feature report slice into a [`RazerReport`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != REPORT_LEN {
            return Err(ProtocolError::InvalidReportLength {
                expected: REPORT_LEN,
                actual: bytes.len(),
            });
        }

        let data_size = bytes[5];
        if usize::from(data_size) > MAX_ARGUMENTS {
            return Err(ProtocolError::PayloadTooLarge {
                max: MAX_ARGUMENTS,
                actual: usize::from(data_size),
            });
        }

        let mut arguments = [0u8; MAX_ARGUMENTS];
        arguments.copy_from_slice(&bytes[8..88]);

        Ok(Self {
            status: ReportStatus::from_byte(bytes[0]),
            transaction_id: bytes[1],
            remaining_packets: u16::from_be_bytes([bytes[2], bytes[3]]),
            protocol_type: bytes[4],
            data_size,
            command_class: bytes[6],
            command_id: bytes[7],
            arguments,
            crc: bytes[88],
            reserved: bytes[89],
        })
    }

    /// Parse a HIDAPI receive buffer (either 90 bytes without report ID or 91 bytes with leading report ID).
    pub fn from_hid_buffer(bytes: &[u8]) -> Result<Self> {
        match bytes.len() {
            REPORT_LEN => Self::from_bytes(bytes),
            HID_BUFFER_LEN => Self::from_bytes(&bytes[1..]),
            actual => Err(ProtocolError::InvalidReportLength {
                expected: HID_BUFFER_LEN,
                actual,
            }),
        }
    }

    /// Check whether this response matches the request's `remaining_packets`, `command_class`, and `command_id`.
    pub const fn matches_request(&self, request: &Self) -> bool {
        self.remaining_packets == request.remaining_packets
            && self.command_class == request.command_class
            && self.command_id == request.command_id
    }

    /// Format a compact hex representation of the header and active arguments for packet inspection.
    pub fn summary_hex(&self) -> String {
        let len = usize::from(self.data_size).min(16);
        let args: Vec<String> = self.arguments[..len]
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        let suffix = if usize::from(self.data_size) > len {
            "…"
        } else {
            ""
        };
        format!(
            "st={:02X} tx={:02X} cls={:02X} cmd={:02X} len={} args=[{}{}] crc={:02X}",
            self.status.to_byte(),
            self.transaction_id,
            self.command_class,
            self.command_id,
            self.data_size,
            args.join(" "),
            suffix,
            self.calculate_crc(),
        )
    }
}
