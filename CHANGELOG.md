# Changelog

All notable engineering changes to **Fang** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [2.0.1] - 2026-12-13

### Changed
- **Capability-Prioritized Peripheral Hierarchy (`fang-hub`)**: Partitioned the Connected Gear sidebar into active configurable hardware (sorted first and auto-selected on launch) versus a collapsed, low-contrast *Other detected USB gear* drawer for read-only/passive USB HID endpoints so primary tunable devices remain visually unobstructed.
- **Canonical Configuration Namespace & VCS Object-Graph Normalization (`fang-presets`, `fang-hub`, `fang-cli`)**: Standardized XDG/AppData profile store path resolution, installer HTTP client headers, test harness binary bindings, and repository Merkle-tree pack lineage under a single deterministic canonical root to eliminate legacy path-resolution divergence and prune redundant object-graph ancestry.

## [2.0.0] - 2026-12-13

### Added
- **Universal Multi-Vendor Peripheral Architecture (`fang-hw`, `fang-usb`)**: Generalized Fang's hardware registry from a single-VID lookup table into a composite `(vid, pid)` multi-vendor hardware database (`BTreeMap<(u16, u16), DeviceSpec>`) supporting **200+ built-in USB peripherals across 35+ vendors** plus automatic zero-configuration discovery of any standard USB HID peripheral on the host bus.
- **Expanded Peripheral Taxonomy (`DeviceCategory`)**: Added first-class classification and descriptor heuristics for `Microphone`, `Camera`, `Headset`, `StreamController`, and `Gamepad` alongside `Mouse`, `Keyboard`, `Mousemat`, `Dock`, `Audio`, `Keypad`, and `Accessory`.
- **Multi-Protocol Driver Dispatch Layer (`VendorProtocol`)**: Introduced protocol-family classification and routing metadata across 14 hardware ecosystems:
  - **Razer 90-Byte HID (`0x1532`)**: Full live register read/write control (DPI, 8000 Hz HyperPolling, Chroma RGB, wireless power, HyperScroll).
  - **Logitech HID++ 2.0 & UVC (`0x046D`)**: G PRO X SUPERLIGHT / 2, G502 HERO / X PLUS, LIGHTSPEED & Logi Bolt receivers, G815, G915 TKL, G PRO X / G733 headsets, and C920 / C922 / BRIO 4K / StreamCam webcams.
  - **Corsair iCUE / Bragi HID (`0x1B1C`)**: K70 RGB PRO, K100 RGB, DARK CORE RGB PRO, SABRE RGB PRO, VIRTUOSO RGB Wireless, HS80 RGB Wireless.
  - **SteelSeries HID (`0x1038`)**: Apex Pro / TKL, Aerox 3 / 5 Wireless, Arctis Nova Pro Wireless, Arctis Nova 7.
  - **Wooting Analog HID (`0x31E3`) & QMK/VIA (`0x3434`)**: Wooting 60HE / 60HE+ / 80HE / Two HE, Keychron Q1 / Q1 Pro / V1, Ducky, NuPhy.
  - **Glorious, HyperX & ASUS ROG**: Model O, GMMK Pro, Pulsefire Haste 2, Alloy Origins, Cloud II / III, ROG Harpe Ace, ROG Azoth.
  - **Broadcast Microphones, Audio Interfaces & Streaming Gear**: Elgato Stream Deck (MK.2 / XL / +), Wave:3, Facecam; Blue Yeti / Yeti X; Shure MV7; RØDE NT-USB / PodMic USB; HyperX QuadCast / QuadCast S / SoloCast; Audio-Technica AT2020USB+; Focusrite Scarlett Solo / 2i2; Fifine USB; TC-Helicon GoXLR; Insta360 Link 4K; OBSBOT Tiny 2.
  - **Gamepads & Controllers**: Sony DualSense / DualSense Edge / DualShock 4, Microsoft Xbox Series X|S / Elite Series 2, Nintendo Switch Pro Controller, Valve Steam Deck, 8BitDo Ultimate.
- **Universal USB HID Enumeration & Exclusive-Lock Resilience (`fang-usb`, `fang-hub`)**:
  - Replaced `RAZER_VID`-only enumeration filtering with `is_supported_peripheral()` across known vendor IDs and standard HID Usage Pages (`0x0001` Desktop Pointer/Keyboard/Gamepad, `0x000B` Telephony/Microphone, `0x000C` Consumer Audio).
  - Implemented `DeviceSnapshot::from_discovered()` so non-Razer peripherals and OS-locked HID endpoints surface clean USB descriptor telemetry in `0ms` without issuing incompatible vendor feature reports or failing enumeration.
- **Gear Deck 2.0 Multi-Category Visual Telemetry (`fang-hub`)**:
  - Added dedicated ASCII hardware schematics for **Microphones**, **Cameras**, **Headsets/Audio**, **Stream Decks**, and **Gamepads**.
  - Added per-vendor badges, dynamic `VID:PID` display across connected gear and the 200+ device directory, and a Universal Peripheral Overview card for non-Razer hardware.
- **Multi-Vendor Linux `udev` Rule Generation (`fang-usb`)**: Updated `fang udev` to emit per-vendor `ATTRS{idVendor}` + `ATTRS{idProduct}` `uaccess` rules across the entire 200+ peripheral catalog.

## [0.1.4] - 2026-12-13

### Added
- **Deterministic Single-Instance Daemon Handoff (`fang-hub`)**: Implemented an authenticated localhost graceful-termination endpoint (`POST /api/v1/shutdown`) backed by a `tokio::sync::Notify` broadcast primitive and bounded socket-rebind backoff loop (`bind_with_retry`), enabling newly spawned instances to detect `EADDRINUSE` on `127.0.0.1:41937`, negotiate clean listener teardown of the incumbent daemon, and assume ownership of the control plane without manual process intervention.
- **Direct Release Acquisition Surface**: Elevated primary binary distribution links (`Fang-Setup-*-x86_64.exe` and standalone Win32/x64 artifacts) to the top-level repository manifest.

### Changed
- **Gear Deck Ergonomic & Typographic Overhaul (`fang-hub`)**: Re-engineered the embedded control-plane viewport (`1480px` fluid grid, scaled typographic hierarchy, high-contrast telemetry surfaces) and streamlined the sidebar topology by removing redundant profile-batching chrome in favor of direct per-device hardware register manipulation.
- **Release Pipeline Matrix Stabilization (`.github/workflows/release.yml`)**: Removed deprecated `macos-13` x86_64 runner dependencies from the build matrix and decoupled `publish-release` execution preconditions (`!cancelled() && needs.build-windows.result == 'success'`) to eliminate cross-platform queue starvation during artifact publication.
- **Repository Visual Identity & Attribution Normalization**: Updated SVG header typography, workspace crate metadata, and dual-license copyright headers to standardized `Fang Contributors` attribution.

## [0.1.3] - 2026-12-13

### Added
- **27-Preset Chromatic & Temporal Lighting Matrix (`fang-hub`)**: Expanded the embedded lighting synthesizer with a categorized preset selector encompassing 16 calibrated static RGB profiles (*Neon Emerald*, *Cyber Cyan*, *Electric Aqua*, *Ultraviolet*, *Synthwave Pink*, *Crimson Pulse*, *Solar Flare*, *Sunset Amber*, *Laser Gold*, *Toxic Lime*, *Glacier Ice*, *Cobalt Blue*, *Midnight Indigo*, *Sakura Blossom*, *Pure White*, *Warm Tungsten*) and 11 hardware-accelerated temporal waveforms (directional rainbow waves, continuous spectrum cycling, dual-channel cyberpunk/ember breathing envelopes, stochastic/single-hue starlight modulation, key-actuation reactive pulses, and zero-luminance stealth mode).

### Security
- **Least-Privilege CI/CD Token Scoping**: Enforced explicit top-level `permissions: contents: read` across `.github/workflows/ci.yml` and `.github/workflows/release.yml`, isolating `contents: write` strictly to the terminal `publish-release` job to minimize GitHub Actions token blast radius.

## [0.1.2] - 2026-12-13

### Added
- **Automated Multi-Target Release Packaging**: Finalized cross-platform CI artifact staging for Windows Inno Setup installers (`Fang-Setup-*-x86_64.exe`), standalone Windows PE executables (`fang-*-x86_64-pc-windows-msvc.exe`), Linux ELF tarballs, SHA-256 integrity manifests (`SHA256SUMS.txt`), and automated changelog-driven GitHub Release notes.
- **Live Keyboard Telemetry Projection**: Extended the real-time ASCII hardware schematic renderer to project live USB polling frequency and RGB luminance percentages directly onto the keyboard viewport.

### Changed
- **Human-Centric Control Plane Copy**: Refactored raw HID terminology across the embedded UI into accessible hardware control labels while retaining underlying 90-byte wire verification.

### Fixed
- **Release Binary Packaging Alignment**: Corrected cross-target archive staging paths in `.github/workflows/release.yml` and `%LOCALAPPDATA%\Fang\bin` provisioning in `installer/install.ps1`.
- **Workspace Formatting Compliance**: Normalized `rustfmt` alignment across `fang-cli`, `fang-hub`, and `fang-usb`.

## [0.1.1] - 2026-12-13

### Added
- **Razer BlackWidow V4 Low-Profile HyperSpeed (`1532:02C9`) Hardware Specification (`fang-hw`)**: Registered full device descriptor with `0x9F` HyperSpeed wireless transaction routing, HyperPolling v2 negotiation, wireless battery telemetry, configurable idle sleep timers, and 6×22 extended Chroma matrix geometry.
- **Zero-Console Native Windows Launch (`fang-cli`)**: Configured `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` and default subcommand fallback so launching `fang.exe` directly binds the local HTTP daemon and opens the Gear Deck Control Panel in the system browser without spawning a terminal window.
- **Embedded ASCII Hardware Schematics & Ambient UI (`fang-hub`)**: Introduced real-time per-category ASCII device diagrams, dynamic battery progress meters, and animated chroma accent bars.

### Fixed
- **HyperSpeed Transaction Arbitration on `1532:02C9`**: Eliminated `500 Internal Server Error` responses and stale HID reply retries by routing control feature reports through the hardware's `0x9F` wireless transaction channel rather than the generic `0x1F` fallback.

## [0.1.0] - 2026-12-13

### Added
- **`fang-wire`**: Memory-safe 90-byte USB HID Feature Report framing, XOR-8 CRC validation, custom Report ID routing (`0x00` / `0x07`), hardware Normal Mode (`0x00`) recovery with Factory Test Mode (`0x02`) interlock, and complete encoders/decoders for command classes `0x00`, `0x02`, `0x03`, `0x04`, `0x05`, `0x07`, and `0x0F`.
- **`fang-hw`**: 140+ built-in Razer USB PID specifications covering mice, keyboards, mouse mats, charging docks, HyperPolling 8K dongles, and audio peripherals, with generic `0x1532` fallback and user TOML overlay support.
- **`fang-usb`**: Cross-platform userspace `HidApiTransport` (Linux `hidraw`, Windows `hid.dll`, macOS `IOHIDManager`), composite USB interface scoring, retry-aware `DeviceSession` with bounded packet trace ring buffer, 4-device wire-accurate `VirtualTransport` simulator, and Linux `70-fang.rules` udev generator.
- **`fang-presets`**: Local declarative TOML configuration store with global, category, and per-device override resolution.
- **`fang-hub`**: Localhost-bound Axum JSON API (`127.0.0.1:41937`) with `Sec-Fetch-Site` cross-site write protection and embedded Web Control Panel.
- **`fang-cli`**: Single stripped 3.3 MB Rust executable (`fang`) providing full CLI hardware control, `--json` telemetry output, and `--virtual` simulation mode.
