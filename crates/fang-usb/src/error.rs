//! Typed errors for the userspace HID transport and device session layer.

use fang_wire::{ProtocolError, ReportStatus};
use thiserror::Error;

/// Errors returned while discovering, opening, or communicating with Razer USB HID hardware.
#[derive(Debug, Error)]
pub enum HidError {
    /// Failed to initialize the OS HID transport layer.
    #[error("failed to initialize OS HID backend: {0}")]
    BackendInit(String),

    /// Failed to open a specific HID device path (often missing Linux udev rules or macOS Input Monitoring).
    #[error("failed to open HID device `{path}`: {reason}")]
    OpenFailed {
        /// OS HID path.
        path: String,
        /// Underlying OS error message.
        reason: String,
    },

    /// Low-level feature report write or read failed.
    #[error("HID I/O error: {0}")]
    Io(String),

    /// Requested device ID or slug was not found among connected peripherals.
    #[error("device `{0}` not found")]
    DeviceNotFound(String),

    /// Peripheral does not advertise the requested capability.
    #[error("device `{device}` does not support `{capability}`")]
    UnsupportedCapability {
        /// Device name.
        device: String,
        /// Unsupported feature name.
        capability: &'static str,
    },

    /// Device did not return a successful response after exhausting retries.
    #[error(
        "command 0x{command_class:02X}/0x{command_id:02X} failed after {attempts} attempts (last status: {last_status:?})"
    )]
    RetriesExhausted {
        /// Command class byte.
        command_class: u8,
        /// Command ID byte.
        command_id: u8,
        /// Attempts performed.
        attempts: u8,
        /// Last status reported by hardware.
        last_status: ReportStatus,
    },

    /// Wire protocol encoding or validation failure.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
}

/// Convenience result alias for `fang-usb`.
pub type Result<T> = std::result::Result<T, HidError>;
