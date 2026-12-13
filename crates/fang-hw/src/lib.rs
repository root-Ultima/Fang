//! # `fang-hw`
//!
//! Built-in catalog of 100+ Razer USB peripherals, protocol quirks, capabilities,
//! and extensible user TOML overlay loader.

pub mod catalog;
pub mod model;

pub use catalog::{CatalogError, DeviceRegistry};
pub use model::{
    CommandGroup, DeviceCapabilities, DeviceCategory, DeviceSpec, HidEndpointHint,
    LightingProtocol, TransactionIds, VendorProtocol, vendor_name_for_vid, vendor_protocol_for_vid,
};
