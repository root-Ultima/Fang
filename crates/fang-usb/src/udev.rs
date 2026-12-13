//! Linux `udev` rule generator for rootless `hidraw` access to Razer peripherals.

use std::fmt::Write as _;

use fang_hw::DeviceRegistry;

/// Generate a complete `/etc/udev/rules.d/70-fang.rules` file granting active desktop users
/// unprivileged `hidraw` access to all Razer (`1532:*`) peripherals.
pub fn generate_udev_rules(registry: &DeviceRegistry) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("# Fang — Unprivileged Linux hidraw rules for Razer USB peripherals\n");
    out.push_str("# https://github.com/root-Ultima/Fang\n");
    out.push_str("#\n");
    out.push_str("# Install:\n");
    out.push_str("#   fang udev | sudo tee /etc/udev/rules.d/70-fang.rules > /dev/null\n");
    out.push_str("#   sudo udevadm control --reload-rules && sudo udevadm trigger\n");
    out.push_str("#\n");
    out.push_str("# Priority 70 ensures TAG+=\"uaccess\" runs before 73-seat-late.rules.\n");
    out.push_str("# For remote/SSH access without a local seat, append: , GROUP=\"plugdev\", MODE=\"0660\"\n\n");

    // Catch-all vendor rule so unlisted / newly released Razer devices work immediately.
    out.push_str(
        "# Universal Razer vendor rule (VID 1532 — covers all current and future peripherals)\n",
    );
    out.push_str("KERNEL==\"hidraw*\", SUBSYSTEM==\"hidraw\", ATTRS{idVendor}==\"1532\", TAG+=\"uaccess\"\n\n");

    out.push_str("# Explicit catalog entries (generated from Fang built-in device database)\n");
    for spec in registry.all() {
        let _ = writeln!(
            out,
            "# {} — {} ({})\nKERNEL==\"hidraw*\", ATTRS{{idVendor}}==\"{:04x}\", ATTRS{{idProduct}}==\"{:04x}\", TAG+=\"uaccess\"",
            spec.vendor, spec.name, spec.category, spec.vid, spec.pid
        );
    }

    out
}
