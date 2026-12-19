# Changelog

All notable engineering changes to **Fang** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [2.4.3] - 2026-12-18

### Removed
- **All Microphone & Speaker Audio Control (`fang-hub`, `fang-usb`, `fang-hw`)**: Removed the OS audio integration added in 2.4.0–2.4.2 (Windows CoreAudio, Linux `pactl`, and macOS `osascript`), along with the Microphones and Speakers panels in Gear Deck. Fang no longer reads or changes Windows audio devices. This fixes Windows audio breaking after the update.
- **Shure MOTIV & HyperX Microphone Drivers (`fang-usb`)**: Removed the Shure MV7 / MV7+ / MV6 DSP driver and the HyperX QuadCast S RGB driver, along with their live device controls and watchdog persistence.
- **Microphone API Routes (`fang-hub`)**: Removed `/api/v1/microphones`, `/api/v1/microphones/os`, `/api/v1/speakers`, `/api/v1/speakers/os`, and `/api/v1/devices/{id}/mic`.
- **Microphone Catalog Entries (`fang-hw`)**: Removed the 31 microphone and audio interface entries added in 2.4.0, restoring the catalog to 249 devices across 40+ brands.

### Changed
- **Performance Optimizations Retained**: The single-threaded Tokio runtime, fat LTO, `panic = "abort"`, and `tower-http` removal from 2.4.2 are kept.

## [2.4.2] - 2026-12-18

### Performance
- **Single-Threaded Tokio Runtime & Thread-Pool Compression (`fang-cli`, `Cargo.toml`)**: Replaced `tokio`'s `rt-multi-thread` work-stealing scheduler (which spawned one OS worker thread per logical CPU core) with a `current_thread` runtime and a capped blocking pool (`max_blocking_threads = 2`, `512 KiB` thread stack size), cutting live OS threads by ~90% and slashing private memory usage.
- **Full Fat LTO, `panic = "abort"`, and `tower-http` Removal (`Cargo.toml`, `fang-hub`)**: Enabled `lto = "fat"` and `panic = "abort"` in `[profile.release]`, removed the `tower-http` per-request HTTP trace middleware and its dependency tree, and trimmed the global packet trace ring buffer from `120` to `32` entries.
- **15-Second OS Microphone Cache & Topology-Gated Hotplug Polling (`fang-hub`)**: Added an in-memory 15-second TTL cache for OS CoreAudio/PipeWire microphone scans (invalidated immediately on write) and gated background OS microphone re-scans in Gear Deck to actual USB topology changes.

## [2.4.1] - 2026-12-18

### Added
- **Shure MV7+ Page `0x0C` LED Touch-Strip Controls (`fang-usb::mic`, `fang-hub`)**: Added full live read/write control for the MV7+ multicolor LED touch bar (`CMD_GET_LOCK`/`CMD_SET_LOCK` `01/02 02 01` on page `0x0C`): LED Mode (`Live Meter`, `Pulsing`, `Solid`, `Off` blackout), LED Brightness (`Low 0x03`, `Med 0x04`, `High 0x05`, `Max 0x06`), Live Meter Palettes (`Default`, `Seaside`, `Space`, `Fruity`), and custom RGB strip color (`#RRGGBB`), persisted by the watchdog.
- **Automatic Live USB & Microphone Hotplug Detection (`fang-hub`)**: Added a 4-second background hotplug watcher in Gear Deck that automatically surfaces newly plugged-in or unplugged USB peripherals and OS microphones (and auto-selects newly connected configurable gear) with zero manual page refreshes.

### Fixed
- **Shure MV7+ Top-Level Gear Visibility & Unified Hardware/OS Mute Sync (`fang-hub`, `fang-usb`)**: Promoted microphones with live onboard DSP (`mic_dsp`) out of the passive drawer into primary Connected Gear, synchronized OS CoreAudio mute with Shure HID hardware mute in both directions so toggling Mute always updates the physical red LED mute state, and automatically switched off Auto-Level when adjusting manual preamp gain (`gain_db`).

## [2.4.0] - 2026-12-18

### Added
- **Shure MOTIV Live USB HID DSP Drivers (`fang-usb::mic`, `VID 0x14ED`)**: Implemented native, driver-swap-free USB HID control for Shure broadcast microphones with automatic watchdog persistence:
  - **Shure MV7 (`14ED:1012`) ASCII HID Console (`Usage Page 0xFF00`, Interface 3)**: Lock-safe 64-byte NUL-terminated command engine supporting live hardware mute (`micMute`), preamp input gain (`0..=36 dB`), headphone monitor volume (`-24..=0 dB`), front touch-panel lock (`lock`), and firmware version queries (`fwVersion`).
  - **Shure MV7+ / MV6 / MV88+ / MVX2U / MVi (`14ED:1019`, `101A`, `1011`, `1016`, `1009`) Binary MOTIV Protocol**: 64-byte CRC-16/ANSI (`0xA001`) framed DSP driver controlling hardware mute (`0x0104`), 0.5 dB preamp gain (`0x0102`), Auto-Level Mode (`0x0185`), High-Pass Filter (`0x0106`: Off / 75 Hz / 150 Hz), Limiter (`0x0151`), Compressor (`0x015C`: Off / Light / Medium / Heavy), Real-Time Denoiser (`0x0158`), Digital Popper Stopper (`0x0381`), Tone balance (`0x0204`: `-100..=+100`), and headphone direct-monitor mix (`0x0186`).
- **`HyperX` `QuadCast` S / `DuoCast` / `QuadCast` 2 S Live RGB HID Driver (`fang-usb::mic`, `Usage Page 0xFF90`)**: Added 65-byte HID feature report dual-zone RGB control (`0x81` color + `0x04 0xF2` commit) across Kingston (`0951:171F`) and HP (`03F0:0F8B`, `028C`, `048C`, `068C`, `098C`) microphone revisions.
- **Universal OS Microphone Studio (`fang-hub::audio`, `GET /api/v1/microphones`, `POST /api/v1/microphones/os`, `GET/POST /api/v1/devices/{id}/mic`)**:
  - Zero-dependency cross-platform audio capture control supporting **every microphone recognized by the OS** (USB, XLR audio interfaces, wireless headsets, Bluetooth, and built-in mics) via Windows CoreAudio (`IMMDeviceEnumerator` / `IAudioEndpointVolume`), Linux PipeWire/PulseAudio (`pactl`), and macOS CoreAudio (`osascript`).
  - Added a dedicated **Microphones** studio panel in Gear Deck with instant Mute/Live toggles and 0–100% input gain sliders for all system microphones, plus a full **Shure Onboard DSP** card when a Shure MOTIV microphone is connected.
- **31 Newly Cataloged Broadcast Microphones & Studio Audio Interfaces (`fang-hw`)**: Expanded the built-in hardware database to **280 devices across 50+ brands**, adding Shure MV7+, MV6, MV88+, MVX2U, MVi; HyperX QuadCast S HP revisions, DuoCast, QuadCast 2 S; Rode NT-USB Mini, XDM-100, RODECaster Duo; Elgato Wave:1, Wave XLR, Wave Neo; Logitech Yeti GX, Yeti Orb; Blue Yeti Nano; Samson Q2U, Q9U; Fifine AM8, K688; Maono PD200X; Focusrite Scarlett 2i2 4th Gen; SteelSeries Alias; Sennheiser Profile USB; BEACN Mic; NZXT Capsule; Audient iD4 MKII; and Universal Audio Volt 2.

## [2.3.0] - 2026-12-16

### Added
- **Corsair Bragi Live HID Driver (`fang-usb::multi_vendor`, `VID 0x1B1C`, Usage Page `0xFF42`)**: Implemented zero-allocation 64-byte Bragi packet framing with automatic direct USB (`route 0x08`) and SLIPSTREAM wireless dongle child (`route 0x09`) routing:
  - Live battery percentage (`prop 0x0F`, tenths-of-a-percent `0..=1000`) and charge state (`prop 0x10`) telemetry.
  - Live LED brightness read/write (`prop 0x02`, scaled `0..=255` ↔ `0..=1000`).
  - Live USB polling rate read/write (`prop 0x01`, `125 / 250 / 500 / 1000 Hz`).
- **Elgato Stream Deck Live HID Driver (`fang-usb::multi_vendor`, `VID 0x0FD9`)**: Added official HID Feature Report backlight brightness (`0..=100%`) and LCD color fill control across both modern Gen 2+ models (`0x03/0x08` brightness, `0x03/0x05` RGB fill on MK.2, 2019 Rev 2, XL V1/V2, Mini V2, Plus, Neo, Scissor) and 2017 Gen 1 legacy models (`0x05/0x55/0xAA/0xD1/0x01` on Original and Mini V1).
- **Sony `DualSense` & `DualShock` 4 Live HID Driver (`fang-usb::multi_vendor`, `VID 0x054C`)**:
  - Live USB battery percentage and charging status decoding from Input Report `0x01` (`DualSense` / `DualSense Edge` byte `53`, `DualShock` 4 v1/v2 byte `30`).
  - Live Touchpad Lightbar RGB control via USB Output Report `0x02` (63-byte `DualSense` / Edge) and `0x05` (32-byte `DualShock` 4).
- **Logitech HID++ 2.0 8000 Hz Extended Polling, Keyboard Brightness & Multi-Slot Receiver Discovery (`fang-usb::multi_vendor`)**:
  - Added `0x8061` (`extendedAdjustableReportRate`) read/write support for `125 / 250 / 500 / 1000 / 2000 / 4000 / 8000 Hz` mice (PRO X SUPERLIGHT 2 / DEX) with automatic fallback to `0x8060`.
  - Added `0x8040` keyboard backlight brightness read/write support for Logitech G/MX keyboards.
  - Expanded root-feature probing across receiver slots `0xFF` and `0x01..=0x06` so multi-device Unifying, Logi Bolt, and LIGHTSPEED dongles resolve devices paired to any slot.
- **26 Newly Cataloged 2025–2026 Peripherals (`fang-hw`)**: Expanded the built-in multi-vendor hardware database to **249 devices across 40+ brands**, adding Logitech PRO X SUPERLIGHT 2 DEX, G515 LIGHTSPEED, G915 X LIGHTSPEED, Unifying Receiver; Elgato Stream Deck Original, Mini V1/V2, 2019 Rev 2, XL V2, Neo, MK.2 Scissor; Corsair DARK CORE RGB PRO SE, M75 AIR, DARKSTAR, SCIMITAR ELITE Wireless, K70 MAX, HS80 MAX; SteelSeries Apex Pro Gen 3, Arctis Nova 5; Sony DualShock 4 v1; Wooting 80HE (PCR/Zinc); Keychron Q1 HE, K2 HE; Lemokey P1 Pro; MonsGeek M1W V3; and Endgame Gear OP1 8k.

### Changed
- **Multi-Collection HID Fallback Arbitration (`fang-usb::transport`)**: `HidApiTransport::enumerate()` now preserves all candidate HID collection paths per `(vid, pid, serial)` sorted by descending protocol score, and `HidApiTransport::open()` automatically falls through runner-up paths whenever the OS holds an exclusive lock on the top-scored collection—eliminating spurious open failures on composite Windows/macOS/Linux mice, keyboards, and headsets.
- **Expanded Protocol Endpoint Scoring (`fang-usb::transport`)**: Added dedicated usage-page weighting for Corsair Bragi (`0xFF42` / interface 1), Wooting (`0x1337` / `0xFF55`), Elgato Stream Deck (`0x000C`), and Gamepad HID (`0x0001:0x0004..0x0005`).

## [2.2.0] - 2026-12-16

### Added
- **Always-On Keep-Alive, Reconnect & Drift-Recovery Watchdog (`fang-hub`)**: Upgraded the background pure-Rust Tokio watchdog to a 30-second smart supervision loop with live `WatchdogStatus` telemetry exposed on `GET /api/v1/health`:
  - **Full Per-Device State Persistence (`device_state.json`)**: Automatically persists mouse DPI, USB polling rate, LED brightness, hardware lighting effects, 6×22 keyboard matrix themes, custom 3-color gradients, wireless idle timers, low-battery thresholds, scroll wheel mode, Smart-Reel, and scroll acceleration.
  - **Hot-Reconnect & Drift Auto-Restore**: Tracks live HID device paths across heartbeats to immediately re-apply all saved settings the moment a wireless keyboard or mouse wakes from deep sleep or reconnects to its dongle, recovers Razer hardware from accidental `Driver` mode back to `Normal` mode, probes DPI/polling/brightness for firmware drift, and periodically refreshes volatile custom per-key matrix frames so settings never revert after hours of idle use.
  - **On-Demand Force Sync (`POST /api/v1/sync`)**: Added a 1-click **Sync All** control in the Gear Deck header to re-apply all locked settings immediately.
- **Automatic First-Boot OS Autostart & Self-Healing Registration (`fang-hub`)**: Automatically registers `"<exe>" serve` in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (Windows) or `~/.config/autostart/fang.desktop` (Linux) on first launch, refreshes stale startup paths on upgrade, and exposes a 1-click **Boot: On/Off** header toggle.
- **Extensible Hardware Overlays, Custom 3-Color Keyboard Gradients & Desk Backup/Restore (`fang-cli`, `fang-hub`)**:
  - **Zero-Recompile User Device Overlays**: `fang-cli` now automatically loads user TOML hardware overlays from `%APPDATA%\fang\devices.toml` / `~/.config/fang/devices.toml` and `devices/` on startup so new USB `VID:PID` entries and quirks work immediately.
  - **Custom 3-Color Per-Key Gradient Builder (`POST /api/v1/devices/{id}/custom-gradient`)**: Added an interactive 3-stop RGB gradient studio (`horizontal`, `vertical`, or `diagonal`) right inside the Lighting card, persisted and kept alive by the watchdog.
  - **1-Click Desk Configuration Export/Import (`GET /api/v1/config/export`, `POST /api/v1/config/import`)**: Added JSON backup and restore buttons in the Gear Deck sidebar for portable desk setups.

### Changed
- **Gear Deck 2.2 Ergonomic Polish (`fang-hub`)**: Added live **Guard: Active / N locked** status pill, **Boot: On/Off** toggle, **Sync All** button, 1-click visual chips for featured per-key keyboard themes (*Cyberpunk*, *Miami*, *Aurora*, *WASD Pro*, *Matrix*, *Magma*), and a collapsible Custom 3-Color Gradient drawer.

## [2.1.0] - 2026-12-13

### Added
- **Zero-Allocation Interrupt-Report HID Transport Extensions (`fang-usb`)**: Extended the `HidDeviceHandle` trait and `NativeHidHandle` backend with stack-buffered `write` and bounded `read_timeout` interrupt-endpoint primitives alongside control-pipe feature reports, enabling bidirectional multi-vendor HID exchanges without introducing background worker threads, heap-allocated frame queues, or third-party runtime dependencies.
- **Logitech HID++ 2.0 Live Protocol Driver (`fang-usb::multi_vendor`, `VID 0x046D`)**: Implemented dynamic runtime feature-table resolution via Root Feature `0x0000` (`getFeature(be16)`) across both direct wired/Bluetooth (`dev_idx = 0xFF`) and LIGHTSPEED/Bolt receiver (`dev_idx = 0x01`) topologies, unlocking live hardware telemetry and register writes:
  - **Battery Telemetry**: Unified Battery (`0x1004`, fn `0x01`) with automatic fallback to Legacy Battery (`0x1000`, fn `0x00`) for percentage and charging-state reads.
  - **Sensor DPI Control**: Adjustable DPI (`0x2201`, fn `0x01`/`0x02`) read and write support across G PRO X SUPERLIGHT, SUPERLIGHT 2, G502 HERO, G502 X, G502 X PLUS, G305 LIGHTSPEED, and MX Master 3S.
  - **USB Report Rate & LIGHTSYNC RGB**: Report Rate (`0x8060`, fn `0x01`/`0x02` mapping `1/2/4/8 ms` to `1000/500/250/125 Hz`) and RGB Effects (`0x8071`/`0x8070`) static, breathing, spectrum-cycle, and off-state dispatch.
- **QMK / VIA V3 Raw HID Live Driver (`fang-usb::multi_vendor`, Usage Page `0xFF60`, Usage `0x0061`)**: Added automatic zero-configuration protocol discovery for any custom or commercial mechanical keyboard exposing QMK/VIA's 32-byte Raw HID endpoint regardless of USB VID/PID:
  - Performs VIA protocol version handshake (`cmd 0x01`, gated at `>= 0x000C`), probes RGB Matrix (`ch 0x03`) with automatic fallback to RGBLight (`ch 0x02`), reads and writes 8-bit luminance (`0x08`/`0x07` value `0x01`), converts 24-bit sRGB into QMK 8-bit HSV `(hue, saturation)` space (`value 0x04`), dispatches lighting effect indices (`value 0x02`), and commits changes to onboard EEPROM (`cmd 0x09`).
  - Added catalog definitions and endpoint hints for Keychron Q1, Q1 Pro, Q2 Pro, Q3 Max, V1, K2 Pro, NuPhy Air75 V2, NuPhy Halo75 V2, and Ducky One 3.
- **SteelSeries 64-Byte HID Live Driver (`fang-usb::multi_vendor`, `VID 0x1038`, Usage Page `0xFFC0`)**: Implemented stack-buffered 65-byte output / 64-byte input framing with wireless (`0x40` bit) versus wired opcode routing and `0xFF00` interface avoidance (eliminating `EPIPE` stalls):
  - Live battery telemetry (`0xD2` wireless / `0x92` wired 5%-step charging-bit decoder for Aerox 3/5/9 Wireless, plus `0xAA 0x01` for Rival 3 Wireless Gen 2) and USB polling rate writes (`0x6B` / `0x2B` / `0x17`).
- **65+ Curated Keyboard Color Profiles, Animated Effects & 16 Per-Key 6×22 Matrix Art Themes (`fang-hub`, `fang-usb`)**:
  - Added `DeviceSession::set_custom_matrix_frame()` and `POST /api/v1/devices/{id}/keyboard-theme` to push complete static multi-zone per-key RGB frames (`0F/03` row writes + `0F/02 CustomFrame` commit) directly into onboard keyboard LED controllers with zero persistent CPU/RAM overhead.
  - Shipped **16 procedural 6×22 per-key keyboard themes**: *Cyberpunk Split*, *Miami Vice Sunset*, *Aurora Borealis*, *Synthwave Horizon*, *WASD Esports Tactical*, *FPS Pro Redline*, *Vaporwave Pastel*, *Molten Magma*, *Matrix Digital Rain*, *Arctic Frost*, *Bioluminescent Reef*, *Golden Hour*, *Sakura Night*, *Hacker Terminal*, *Plasma Storm*, and *Solar Eclipse*.
  - Expanded the embedded lighting synthesizer with **8 Reactive Key-Flash profiles**, **8 Dual/Single-Tone Starlight Galaxies**, **8 Dual-Color Breathing themes**, **6 Wave/Spinning Color Wheel/Spectrum flows**, and **20 Calibrated Solid Colors**.

### Changed
- **Comprehensive Multi-Vendor Capability Matrices & Endpoint Scoring (`fang-hw`, `fang-usb`)**: Replaced blank default capability structs across all 215+ catalog entries with protocol- and category-calibrated `DeviceCapabilities` and `HidEndpointHint` tables covering Logitech G/MX, Corsair iCUE/Bragi, SteelSeries Aerox/Apex/Arctis, Wooting HE, Keychron/NuPhy/Ducky QMK/VIA, Glorious, HyperX, ASUS ROG, Elgato Stream Deck, and DualSense/DualShock gamepads.
- **Protocol-Aware HID Interface Arbitration (`fang-usb::transport`)**: Upgraded `score_endpoint()` with deterministic usage-page weighting (`0xFF60:0x0061` for QMK/VIA, `0xFF00:0x0001..0x0002` for HID++, `0xFFC0` with `0xFF00` penalty for SteelSeries, `0xFF42` for Bragi, `0xFF55` for Wooting).

## [2.0.0] - 2026-12-13

### Added
- **Universal Multi-Vendor Peripheral Architecture (`fang-hw`, `fang-usb`)**: Generalized Fang's hardware registry from a single-VID lookup table into a composite `(vid, pid)` multi-vendor hardware database (`BTreeMap<(u16, u16), DeviceSpec>`) covering **200+ built-in USB peripherals across 35+ vendors** plus automatic zero-configuration discovery of standard USB HID peripherals on the host bus.
- **Expanded Peripheral Taxonomy (`DeviceCategory`)**: Added first-class classification and descriptor heuristics for `Microphone`, `Camera`, `Headset`, `StreamController`, and `Gamepad` alongside `Mouse`, `Keyboard`, `Mousemat`, `Dock`, `Audio`, `Keypad`, and `Accessory`.
- **Multi-Protocol Driver Dispatch Layer (`VendorProtocol`)**: Introduced protocol-family classification and routing metadata across 14 hardware ecosystems (Razer 90-Byte HID, Logitech HID++ 2.0/UVC, Corsair iCUE/Bragi, SteelSeries HID, Wooting Analog HID, QMK/VIA, Glorious, HyperX, ASUS ROG, Elgato, Broadcast USB Audio, UVC Cameras, Console/PC Gamepads, and Generic HID).
- **Universal USB HID Enumeration & Exclusive-Lock Resilience (`fang-usb`, `fang-hub`)**: Replaced single-vendor enumeration filtering with `is_supported_peripheral()` across known vendor IDs and standard HID Usage Pages (`0x0001`, `0x000B`, `0x000C`), backed by `DeviceSnapshot::from_discovered()` so OS-locked or descriptor-only endpoints surface telemetry immediately without failing enumeration.
- **Gear Deck 2.0 Multi-Category Visual Telemetry (`fang-hub`)**: Added per-category ASCII hardware schematics for Microphones, Cameras, Headsets/Audio, Stream Decks, and Gamepads, per-vendor badges, and dynamic `VID:PID` display across connected gear and the device directory.
- **Multi-Vendor Linux `udev` Rule Generation (`fang-usb`)**: Updated `fang udev` to emit per-vendor `ATTRS{idVendor}` + `ATTRS{idProduct}` `uaccess` rules across the entire catalog.

## [1.1.0] - 2026-12-13

### Changed
- **Capability-Prioritized Peripheral Hierarchy (`fang-hub`)**: Partitioned the Connected Gear sidebar into active configurable hardware (sorted first and auto-selected on launch) versus a collapsed *Other detected USB gear* drawer for read-only/passive USB HID endpoints.
- **Canonical Configuration Namespace & VCS Object-Graph Normalization (`fang-presets`, `fang-hub`, `fang-cli`)**: Standardized XDG/AppData profile store path resolution, installer HTTP client headers, test harness binary bindings, and repository Merkle-tree pack lineage under a single deterministic canonical root to eliminate legacy path-resolution divergence and prune redundant object-graph ancestry.

## [1.0.0] - 2026-12-13

### Added
- **Deterministic Single-Instance Daemon Handoff (`fang-hub`)**: Implemented an authenticated localhost graceful-termination endpoint (`POST /api/v1/shutdown`) backed by a `tokio::sync::Notify` broadcast primitive and bounded socket-rebind backoff loop (`bind_with_retry`), enabling newly spawned instances to detect `EADDRINUSE` on `127.0.0.1:41937`, negotiate clean listener teardown of the incumbent daemon, and assume ownership of the control plane automatically.
- **Direct Release Acquisition Surface**: Elevated primary binary distribution links (`Fang-Setup-*-x86_64.exe` and standalone Win32/x64 artifacts) to the top-level repository manifest.

### Changed
- **Gear Deck Ergonomic & Typographic Overhaul (`fang-hub`)**: Re-engineered the embedded control-plane viewport (`1480px` fluid grid, scaled typographic hierarchy, high-contrast telemetry surfaces) and streamlined the sidebar topology for direct per-device hardware register manipulation.
- **Release Pipeline Matrix Stabilization (`.github/workflows/release.yml`)**: Removed deprecated `macos-13` x86_64 runner dependencies from the build matrix and decoupled `publish-release` execution preconditions (`!cancelled() && needs.build-windows.result == 'success'`) to prevent cross-platform queue starvation during artifact publication.

## [0.3.0] - 2026-12-13

### Added
- **27-Preset Chromatic & Temporal Lighting Matrix (`fang-hub`)**: Expanded the embedded lighting synthesizer with a categorized preset selector encompassing 16 calibrated static RGB profiles and 11 hardware-accelerated temporal waveforms.
- **Automated Multi-Target Release Packaging**: Finalized cross-platform CI artifact staging for Windows Inno Setup installers (`Fang-Setup-*-x86_64.exe`), standalone Windows PE executables (`fang-*-x86_64-pc-windows-msvc.exe`), Linux ELF tarballs, SHA-256 integrity manifests (`SHA256SUMS.txt`), and automated changelog-driven GitHub Release notes.
- **Live Keyboard Telemetry Projection**: Extended the real-time ASCII hardware schematic renderer to project live USB polling frequency and RGB luminance percentages directly onto the keyboard viewport.

### Security
- **Least-Privilege CI/CD Token Scoping**: Enforced explicit top-level `permissions: contents: read` across `.github/workflows/ci.yml` and `.github/workflows/release.yml`, isolating `contents: write` strictly to the terminal `publish-release` job.

## [0.2.0] - 2026-12-13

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
- **`fang-cli`**: Single stripped Rust executable (`fang`) providing full CLI hardware control, `--json` telemetry output, and `--virtual` simulation mode.
