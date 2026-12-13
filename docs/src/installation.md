# Installation & OS Permissions

## Building from Source

Fang requires Rust `1.88+` (Edition 2024) and compiles with zero system C development headers:

```bash
cargo build --release --bin fang
```

The stripped binary is produced at `target/release/fang` (~3.1 MB).

## Linux (`hidraw` udev Rules)

Fang uses pure-Rust Linux `hidraw` via `hidapi`'s `linux-native-basic-udev` backend — no kernel modules (`dkms`) and no `libudev-dev` headers required.

To grant non-root access to Razer USB HID interfaces, install the generated udev rule file:

```bash
fang udev | sudo tee /etc/udev/rules.d/70-fang.rules >/dev/null
sudo udevadm control --reload-rules
sudo udevadm trigger
```

Unplug and replug your Razer peripherals (or reboot), then verify with:

```bash
fang doctor
fang list
```

## Windows (`hid.dll`)

Fang talks to Razer peripherals through Windows' native `hid.dll` (`windows-native`). You do **not** need Zadig or WinUSB driver replacement, and Razer Synapse can be completely uninstalled.

## macOS (`IOHIDManager`)

Fang opens Razer control interfaces via `IOHIDManager` in shared mode (`macos-shared-device`). Grant **Input Monitoring** permission to your terminal app under *System Settings → Privacy & Security → Input Monitoring* if macOS prompts.
