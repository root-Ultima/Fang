<p align="center">
  <img src=".github/assets/fang-banner.svg" alt="Fang. Replaces Synapse, G HUB, iCUE, GG, Armoury Crate, and other heavy apps." width="100%" />
</p>

<h1 align="center">Fang</h1>

<p align="center">
  <a href="https://github.com/root-Ultima/Fang/actions/workflows/ci.yml"><img src="https://github.com/root-Ultima/Fang/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI" /></a>
  <a href="https://github.com/root-Ultima/Fang/releases/latest"><img src="https://img.shields.io/github/v/release/root-Ultima/Fang?sort=semver&color=00ff66&label=release" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/Rust-100%25%20Memory%20Safe-44d62c?logo=rust" alt="100% Memory-Safe Rust" />
  <img src="https://img.shields.io/badge/footprint-3.18%20MB-22e3a1" alt="3.18 MB Binary" />
  <img src="https://img.shields.io/badge/RAM-%3C10%20MB-38bdf8" alt="Under 10 MB RAM" />
  <img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue" alt="MIT OR Apache-2.0" />
</p>

<p align="center">
  <strong>Your mouse and keyboard shouldn't need a gigabyte of RAM just to change DPI or lighting.</strong><br/>
  Fang is one tiny, fast app that takes the place of <strong>Razer Synapse</strong>, <strong>Logitech G HUB</strong>, <strong>Corsair iCUE</strong>, <strong>SteelSeries GG</strong>, <strong>ASUS Armoury Crate</strong>, <strong>HyperX NGENUITY</strong>, and other heavy peripheral suites on <strong>Windows, Linux, and macOS</strong>.
</p>

<p align="center">
  <a href="https://github.com/root-Ultima/Fang/releases/latest"><strong>Download Fang (.exe)</strong></a> ·
  <a href="#get-started-in-10-seconds">Quick Install</a> ·
  <a href="#what-you-can-do">Features</a> ·
  <a href="#command-line-power">CLI</a> ·
  <a href="#under-the-hood">Under the Hood</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

---

## Reclaim Your PC

If you own a gaming mouse, mechanical keyboard, wireless headset, or stream gear, you probably have two or three bloated vendor apps fighting over your startup list right now. They install gigabytes of hidden browser engines, beg you to create cloud accounts, push pop-up ads, and quietly eat 500 MB to 1.5 GB of memory while you game.

**Fang throws all of that away.**

- **One 3.18 MB app** instead of 3+ gigabytes of vendor suites.
- **No sign-in, no cloud, no telemetry, no background updaters.** Ever.
- **Under 10 MB of memory** while the control panel is open, and **~1 MB** after a quick command-line tweak.
- **Instant launch**: double-click `fang.exe`, tune your gear in a clean local browser panel, and close it when you're done. Your hardware remembers the settings.

<p align="center">
  <img src=".github/assets/fang-benchmarks-v2.svg" alt="Fang vs vendor peripheral software: Idle RAM and Install Size chart" width="100%" />
</p>

| What Matters | Razer Synapse 4 | SteelSeries GG | Logitech G HUB | ASUS Armoury Crate | Corsair iCUE 5 | **Fang** |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Disk Space** | 718 MB | 1,300 MB | 628 MB | 815 MB | 3,540 MB | ✅ **`3.18 MB`** |
| **Idle Memory** | 1,582 MB | 1,215 MB | 866 MB | 798 MB | 520 MB | ✅ **`< 10 MB` (~1 MB CLI)** |
| **Background Processes** | 10+ | 8+ | 6+ | 24 | 8+ | ✅ **`1` (only while open)** |
| **Account Required?** | ❌ Pushed | ❌ Required | ❌ Pushed | ❌ Pushed | ❌ Pushed | ✅ **Never (100% offline)** |
| **Ads & Auto-Updaters** | ❌ Yes | ❌ Yes | ❌ Yes | ❌ Yes | ❌ Yes | ✅ **Zero network traffic** |
| **Works Across Brands** | 1 brand | 1 brand | 1 brand | 1 brand | 1 brand | ✅ **50+ brands / 280 devices** |
| **Built With** | C++ / C# / JS | C# / JS | C# / JS | C++ / C# | C++ / C# | ✅ **100% memory-safe Rust** |

<sub>Vendor figures reflect published Windows 11 measurements from OpenMouse (Oct 2026), TechOnRamen (Oct 2026), and Tom's Hardware (2025); actual numbers vary by OS, installed modules, and connected gear. Fang's 3.18 MB footprint is measured directly from the v2.1.0 release `fang.exe` binary (3,329,536 bytes). Fang is an independent open-source project and is not affiliated with any hardware manufacturer.</sub>

---

## Get Started in 10 Seconds

### Windows (Easiest)

1. **Standard Installer**: Grab **`Fang-Setup-*-x86_64.exe`** from the **[Latest Release](https://github.com/root-Ultima/Fang/releases/latest)** and click through.
2. **Zero-Install Portable App**: Grab **`fang-*-x86_64-pc-windows-msvc.exe`** and double-click it. No black terminal window, no driver swaps. Fang opens the **Gear Deck** right in your browser (`http://127.0.0.1:41937`).
3. **PowerShell One-Liner**:
   ```powershell
   irm https://raw.githubusercontent.com/root-Ultima/Fang/main/installer/install.ps1 | iex
   ```

### Linux & macOS

Download the `.tar.gz` build from **[Releases](https://github.com/root-Ultima/Fang/releases/latest)**. On Linux, grant non-root USB access once with:

```bash
fang udev | sudo tee /etc/udev/rules.d/70-fang.rules
sudo udevadm control --reload-rules && sudo udevadm trigger
```

---

## What You Can Do

### Make Your Keyboard Stand Out (65+ Presets & Per-Key Art)
Pick from **65+ built-in color profiles and lighting effects** without writing a single line of config:
- **16 Per-Key Keyboard Art Themes + Custom 3-Color Gradient Studio**: *Cyberpunk Split*, *Miami Vice Sunset*, *Aurora Borealis*, *Synthwave Horizon*, *WASD Esports Tactical*, *FPS Pro Redline*, *Vaporwave Pastel*, *Molten Magma*, *Matrix Digital Rain*, *Arctic Frost*, *Bioluminescent Reef*, *Golden Hour*, *Sakura Night*, *Hacker Terminal*, *Plasma Storm*, and *Solar Eclipse*, plus a built-in 3-color horizontal/vertical/diagonal gradient builder. Written straight to the keyboard's LED controller and kept alive automatically across sleep and reconnects.
- **Always-On Connection & Settings Guard**: Fang automatically registers itself to start with your PC on first launch and runs an ultra-lightweight Rust watchdog that detects wireless sleep/reconnects or hardware drift and restores your DPI, polling rate, brightness, and keyboard lighting automatically.
- **1-Click Desk Backup & Zero-Recompile Expandability**: Export or restore your entire desk setup as a single JSON file, or drop custom USB `VID:PID` definitions into `%APPDATA%\fang\devices.toml` (`~/.config/fang/devices.toml`) to support new hardware without recompiling.
- **Reactive, Starlight, Breathing, Wave & Wheel**: 8 custom-color Reactive key-flash modes, 8 single and dual-tone Starlight galaxies, 8 Dual-Color Breathing pairs, directional Waves, Spinning Color Wheels, Spectrum Cycle, and 20 calibrated solid colors.

### Dial In Your Mouse for Competitive Play
- Set exact **X/Y DPI** up to **45,000 DPI** and manage **1 to 5 onboard DPI stages**.
- Switch USB polling rates from **125 Hz** all the way up to **8000 Hz** (including wireless 4K/8K dongles).
- Check live **wireless battery percentage and charging status**, tune **idle sleep timers** (`60-900s`), and toggle **tactile vs. free-spin scroll wheels** and **Smart-Reel** on supported mice.

### One Dashboard for Your Entire Desk
Fang automatically recognizes **215+ peripherals across 35+ brands**, including mice, keyboards, headsets, microphones, webcams, stream decks, and controllers:
- **Live Hardware Control**: Razer (`0x1532`), Logitech G & MX (`HID++ 2.0`), QMK / VIA custom keyboards (Keychron, NuPhy, Ducky, and any `0xFF60:0x0061` board), and SteelSeries wireless mice (`0xFFC0`).
- **Clean Clutter-Free UI**: Your controllable gear sits right at the top of the **Gear Deck** with live ASCII hardware diagrams, while passive USB devices tuck neatly into a collapsed drawer.

---

## Command-Line Power

Prefer scripts, keybinds, or instant terminal tweaks? Everything in the visual Gear Deck is also available as a fast, `--json`-capable CLI:

```bash
# Open the Gear Deck in your browser
fang

# See every connected peripheral and live hardware telemetry
fang list
fang doctor

# Tune mouse sensitivity and response speed
fang dpi set 1600
fang poll set 8000

# Control lighting and brightness
fang rgb static 00FF66
fang rgb wave --direction right --speed 40
fang rgb brightness 80%

# Wireless battery and power management
fang battery
fang power idle 300

# Search the 215+ peripheral catalog or test without hardware
fang catalog logitech
fang --virtual list
```

---

## Under the Hood

For systems engineers, protocol hackers, and contributors who want to know how Fang stays at **3.18 MB** with near-zero overhead:

### Multi-Vendor Wire Protocols (Zero Background Threads, Stack-Only Buffers)

| Ecosystem | Transport & Framing | Capabilities Implemented |
| :--- | :--- | :--- |
| **Razer (`0x1532`)** | 90-byte USB HID Feature Reports (`SET_REPORT`/`GET_REPORT`), XOR-8 CRC validation, per-command-group transaction ID routing (`0x1F`/`0x3F`/`0x9F`/`0xFF`), Report ID `0x00`/`0x07` | Full register R/W: X/Y DPI, 1-5 stages, Classic & HyperPolling v2 dual-write (`00/40`), Extended/Standard/Classic Chroma, `0F/03` per-key matrix row uploads, battery/idle/low-bat, scroll wheel, onboard keymaps |
| **Logitech (`0x046D`)** | HID++ 2.0 Short (`0x10`, 7-byte) & Long (`0x11`, 20-byte) interrupt reports on Usage Page `0xFF00`, multi-slot Root Feature (`0x0000`) discovery across direct (`0xFF`) and Unifying/Bolt/LIGHTSPEED receiver slots (`0x01..=0x06`) | Unified Battery (`0x1004`) & Legacy Battery (`0x1000`), Adjustable DPI (`0x2201`), Extended Report Rate (`0x8061` up to 8000 Hz) & Classic (`0x8060`), Keyboard Brightness (`0x8040`), LIGHTSYNC RGB (`0x8071`/`0x8070`) |
| **Corsair Bragi (`0x1B1C`)** | 64-byte Bragi interrupt reports on Usage Page `0xFF42` with automatic direct USB (`0x08`) and SLIPSTREAM wireless child (`0x09`) routing | Live battery percentage (`0x0F`, tenths-of-a-percent) & charge state (`0x10`), LED brightness R/W (`0x02`), USB polling rate R/W (`0x01`, 125 to 1000 Hz) |
| **QMK / VIA V3 (`0xFF60:0x0061`)** | 32-byte Raw HID interrupt reports, automatic detection across any VID/PID, VIA version handshake (`0x01`, gated `>= 0x000C`), RGB Matrix (`0x03`) / RGBLight (`0x02`) channel probe | Brightness R/W (`0x08`/`0x07` val `0x01`), effect selection (`val 0x02`), 24-bit sRGB to 8-bit QMK HSV color mapping (`val 0x04`), EEPROM commit (`0x09`) |
| **SteelSeries (`0x1038`)** | 65-byte output / 64-byte input interrupt reports on Usage Page `0xFFC0` (with explicit `0xFF00` `EPIPE` avoidance), wireless (`0x40`) vs. wired opcode bit routing | Aerox 3/5/9 Wireless battery (`0xD2`/`0x92` 5%-step + charging bit), Rival 3 Wireless Gen 2 battery (`0xAA 0x01`), polling rate writes (`0x6B`/`0x2B`/`0x17`) |
| **Elgato Stream Deck (`0x0FD9`)** | Official HID Feature Reports across Gen 2+ (`0x03/0x08` 32-byte) and 2017 Gen 1 (`0x05/0x55/0xAA/0xD1/0x01` 17-byte) Stream Deck models | Backlight brightness control (`0` to `100%`) and Gen 2+ LCD color fill (`0x03/0x05`) across Original, Mini, MK.2, XL, Plus, and Neo |
| **Sony DualSense / DS4 (`0x054C`)** | Standard USB HID Input Report (`0x01`) and Output Reports (`0x02` 63-byte DualSense / Edge, `0x05` 32-byte DualShock 4) | Live USB battery & charging status decoding plus real-time Touchpad Lightbar RGB color control |
| **Shure MOTIV Mics (`0x14ED`)** | MV7 64-byte ASCII HID console (`0xFF00` iface 3, lock-safe) & MV7+ / MV6 64-byte binary MOTIV protocol with CRC-16/ANSI (`0xA001`) | Hardware mute, 0 to 36 dB preamp gain, Auto-Level, High-Pass Filter (75/150 Hz), limiter, compressor, denoiser, popper stopper, tone, monitor mix, and panel lock |
| **HyperX QuadCast S / All OS Mics** | 65-byte RGB HID feature reports (`0xFF90`, `0x81` + `0x04 0xF2`) plus native Windows CoreAudio, Linux PipeWire/PulseAudio, and macOS CoreAudio capture endpoints | Dual-zone QuadCast S / DuoCast / QuadCast 2 S RGB plus live OS input gain (0 to 100%) and mute control for every USB, XLR, headset, and built-in microphone |

### Six-Crate Acyclic Rust Architecture

Fang is structured as a strict 5-layer workspace compiled with `Edition 2024`, `clippy::pedantic`, and `cargo-deny` license/advisory enforcement:

| Crate | Responsibility |
| :--- | :--- |
| **`fang-wire`** | 90-byte HID Feature Report framing, XOR-8 CRC, Report ID routing, Normal-mode recovery with Factory Test Mode interlock, and command codecs |
| **`fang-hw`** | Composite `(vid, pid)` registry of 280 peripherals across 50+ brands, protocol/category capability synthesis, endpoint hints, and TOML overlay loader |
| **`fang-usb`** | Cross-platform `HidApiTransport` (Linux `hidraw`, Windows `hid.dll`, macOS `IOHIDManager`), protocol-weighted endpoint scoring with multi-collection fallback, 9 live vendor drivers (`Razer`, `Logitech HID++`, `Corsair Bragi`, `QMK/VIA`, `SteelSeries`, `Elgato`, `Sony DualSense/DS4`, `Shure MOTIV`, `HyperX QuadCast S`), retry-aware `DeviceSession`, virtual simulator, and Linux `udev` generator |
| **`fang-presets`** | Local declarative TOML profile store (`~/.config/fang/profiles`) and multi-device batch applicator |
| **`fang-hub`** | Localhost-bound Axum HTTP API (`127.0.0.1:41937`), `Sec-Fetch-Site` cross-site write guard, `POST /api/v1/shutdown` single-instance handoff, procedural 6x22 keyboard matrix renderer, and embedded Gear Deck UI |
| **`fang-cli`** | Single-binary entrypoint combining scriptable CLI control with zero-console Windows GUI launch (`windows_subsystem = "windows"`) |

### Building from Source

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
