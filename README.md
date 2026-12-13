<p align="center">
  <img src=".github/assets/fang-banner.svg" alt="Fang. Replaces Synapse, G HUB, iCUE, GG, Armoury Crate, and other heavy apps." width="100%" />
</p>

<h1 align="center">Fang</h1>

<p align="center">
  <a href="https://github.com/root-Ultima/Fang/actions/workflows/ci.yml"><img src="https://github.com/root-Ultima/Fang/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/root-Ultima/Fang/releases/latest"><img src="https://img.shields.io/github/v/release/root-Ultima/Fang?color=00ff66&label=release" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/Rust-100%25%20Memory%20Safe-44d62c?logo=rust" alt="100% Memory-Safe Rust" />
  <img src="https://img.shields.io/badge/footprint-3.3%20MB-22e3a1" alt="3.3 MB Binary" />
  <img src="https://img.shields.io/badge/RAM-%3C10%20MB-38bdf8" alt="Under 10 MB RAM" />
  <img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue" alt="MIT OR Apache-2.0" />
</p>

<p align="center">
  <strong>Stop running 500 MB+ peripheral software just to change your DPI or keyboard lighting.</strong><br/>
  Fang is a single-binary, ultra-low-memory control suite for <strong>mice, keyboards, headsets, microphones, webcams, stream decks, and gamepads</strong>. It stands in for the heavy companion apps people already know: <strong>Razer Synapse</strong>, <strong>Logitech G HUB</strong> and <strong>Options+</strong>, <strong>Corsair iCUE</strong>, <strong>SteelSeries GG</strong>, <strong>ASUS Armoury Crate</strong>, <strong>HyperX NGENUITY</strong>, <strong>Turtle Beach Swarm</strong>, and similar software on <strong>Windows, Linux, and macOS</strong>.
</p>

<p align="center">
  <a href="https://github.com/root-Ultima/Fang/releases/latest"><strong>Download Latest Installer (.exe)</strong></a> ·
  <a href="#installation">Installation</a> ·
  <a href="#feature-access">Feature Access</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

---

## Why Fang?

Vendor companion apps like **Razer Synapse**, **Logitech G HUB**, **Corsair iCUE**, and **SteelSeries GG** routinely bundle multi-hundred-megabyte browser runtimes, background updaters, cloud login walls, and telemetry daemons just to tune hardware settings.

**Fang** replaces that stack with a **3.3 MB native Rust executable** using **under 10 MB of RAM** (or **~1 MB** after CLI exit). Double-click `fang.exe` on Windows to launch the embedded **Gear Deck** in your browser with no console window, or automate every hardware register directly from the terminal.

<p align="center">
  <img src=".github/assets/fang-benchmarks-v2.svg" alt="Fang vs vendor peripheral software: Idle RAM and Install Size chart" width="100%" />
</p>

| Metric | Razer Synapse 4 | SteelSeries GG | Logitech G HUB | ASUS Armoury Crate | Corsair iCUE 5 | **Fang** |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Install Size** | 718 MB | 1,300 MB | 628 MB | 815 MB | 3,540 MB | ✅ **`3.13 MB`** |
| **Idle RAM** | 1,582 MB | 1,215 MB | 866 MB | 798 MB | 520 MB | ✅ **`< 10 MB` (~1 MB CLI)** |
| **Background Processes** | 10+ | 8+ | 6+ | 24 | 8+ | ✅ **`1` (only while open)** |
| **Account / Cloud Login** | ❌ Encouraged | ❌ Required | ❌ Encouraged | ❌ Encouraged | ❌ Encouraged | ✅ **None (100% offline)** |
| **Telemetry / Updaters** | ❌ Yes | ❌ Yes | ❌ Yes | ❌ Yes | ❌ Yes | ✅ **Zero network egress** |
| **Brands Supported** | 1 brand | 1 brand | 1 brand | 1 brand | 1 brand | ✅ **35+ brands / 200+ devices** |
| **Memory Safety** | C++ / C# / JS | C# / JS | C# / JS | C++ / C# | C++ / C# | ✅ **100% memory-safe Rust** |

<sub>Vendor figures reflect published Windows 11 measurements from OpenMouse (Oct 2026), TechOnRamen (Oct 2026), and Tom's Hardware (2025); actual numbers vary by OS, installed modules, and connected gear. Fang's 3.13 MB footprint is measured directly from the release `fang.exe` binary (3,287,040 bytes). Fang is an independent open-source project and is not affiliated with any hardware manufacturer.</sub>

---

## Installation

### Windows (Recommended)

1. **Guided Installer**: Download **`Fang-Setup-*-x86_64.exe`** from the **[Latest GitHub Release](https://github.com/root-Ultima/Fang/releases/latest)**.
2. **Standalone App**: Download **`fang-*-x86_64-pc-windows-msvc.exe`** and double-click it. Fang starts silently, hands off any older copy that is already running, and opens the **Gear Deck** at `http://127.0.0.1:41937`.
3. **One-Line PowerShell**:
   ```powershell
   irm https://raw.githubusercontent.com/root-Ultima/Fang/main/installer/install.ps1 | iex
   ```

### Linux & macOS

Download the prebuilt `.tar.gz` archive from **[Releases](https://github.com/root-Ultima/Fang/releases/latest)**. On Linux, generate rootless `hidraw` permissions for all supported vendors with:

```bash
fang udev | sudo tee /etc/udev/rules.d/70-fang.rules
sudo udevadm control --reload-rules && sudo udevadm trigger
```

---

## Feature Access

- **Universal Multi-Vendor Hardware Discovery**: Built-in catalog of **200+ peripherals across 35+ brands** (Logitech, Corsair, SteelSeries, Wooting, Keychron, Glorious, HyperX, ASUS ROG, Razer, Elgato, Shure, RØDE, Blue, Audio-Technica, Focusrite, Insta360, OBSBOT, Sony, Xbox, Nintendo, Valve, 8BitDo, and more) plus automatic zero-config detection of any standard USB HID mouse, keyboard, headset, microphone, camera, stream deck, or controller.
- **High-Precision Sensor & Polling Control**: Independent X/Y DPI up to 45,000 DPI, 1–5 onboard DPI stages, classic (125–1000 Hz) and ultra-high-rate polling up to **8000 Hz** with automatic wireless receiver quirk handling.
- **27-Preset RGB Lighting Matrix**: 16 calibrated solid color presets, 11 animated lighting waveforms (directional waves, spectrum cycle, dual-color breathing, starlight twinkle, reactive key flash, stealth off), custom color picker, and hardware brightness control.
- **Wireless Power & Scroll Mechanics**: Live battery percentage, charging status, configurable idle sleep timers (`60–900s`), low-battery thresholds, tactile vs. free-spin scroll wheel switching, Smart-Reel auto-clutch, and scroll acceleration.
- **Embedded Gear Deck Control Panel**: Localhost-only web interface (`127.0.0.1:41937`) with cross-site write protection (`Sec-Fetch-Site`), capability-prioritized sidebar (active tunable gear on top, passive USB devices tucked cleanly into a collapsible drawer), live ASCII hardware schematics, and automatic single-instance replacement.
- **Virtual Hardware Desk (`--virtual`)**: Full wire-level simulator for testing CLI commands, scripts, and UI workflows without physical USB hardware attached.

---

## CLI Quick Reference

```bash
# Launch the Gear Deck Control Panel in your browser
fang

# Inspect all connected peripherals and live telemetry
fang list
fang doctor

# Adjust mouse DPI and polling rate
fang dpi set 1600
fang poll set 8000

# Control RGB lighting and brightness
fang rgb static 00FF66
fang rgb wave --direction right --speed 40
fang rgb brightness 80%

# Wireless battery and idle sleep timer
fang battery
fang power idle 300

# Search the 200+ multi-vendor hardware directory
fang catalog logitech
fang catalog microphone
```

---

## Architecture

Fang is engineered as a modular six-crate Rust workspace with strict compiler and supply-chain checks (`clippy::pedantic`, `cargo-deny`):

| Crate | Responsibility |
| :--- | :--- |
| **`fang-wire`** | Low-level USB HID Feature Report framing, XOR CRC validation, Report ID routing, and hardware command codecs |
| **`fang-hw`** | 200+ multi-vendor peripheral specifications across 35+ brands, protocol families, capability flags, and TOML overlay loader |
| **`fang-usb`** | Cross-platform `HidApiTransport`, composite interface scoring, retry-aware `DeviceSession`, virtual simulator, and Linux `udev` generator |
| **`fang-presets`** | Declarative TOML configuration store and multi-device batch applicator |
| **`fang-hub`** | Localhost Axum HTTP API (`127.0.0.1:41937`), cross-site request guard, single-instance handoff, and embedded Gear Deck UI |
| **`fang-cli`** | Single-binary entrypoint combining full CLI automation and zero-console Control Panel launch on Windows |

---

## Building from Source

Requires **Rust 1.88+** (Edition 2024).

```bash
git clone https://github.com/root-Ultima/Fang.git
cd Fang
cargo build --release --bin fang
```

Run the full verification suite:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

---

## License

Dual-licensed under either of:

- **MIT License** ([LICENSE-MIT](LICENSE-MIT))
- **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE))

at your option.

> *Fang is an independent open-source project and is not affiliated with, endorsed by, or sponsored by any hardware manufacturer. All product names and trademarks belong to their respective owners.*

---

<p align="center"><sub>Made with Grok Build</sub></p>
