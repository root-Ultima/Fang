# Fang Architecture

Fang is designed as a minimal, zero-unsafe, strictly acyclic 6-crate Rust workspace that separates wire protocol encoding, device knowledge, OS HID transport, declarative profile management, local HTTP control, and CLI ergonomics.

## Crate Dependency Graph

```text
                ┌────────────────┐
                │ fang-wire  │  90-byte HID reports, XOR CRC, command codecs
                └───────┬────────┘
                        │
                ┌───────▼────────┐
                │  fang-hw  │  140+ Razer PIDs, capabilities, quirks, TOML overlays
                └───────┬────────┘
                        │
                ┌───────▼────────┐
                │    fang-usb    │  HidTransport, HidApi driver, DeviceSession, VirtualTransport
                └───────┬────────┘
                        │
           ┌────────────┴────────────┐
           ▼                         ▼
  ┌────────────────┐        ┌────────────────┐
  │ fang-presets  │───────▶│  fang-hub   │  Axum REST API + embedded Web UI
  └───────┬────────┘        └───────┬────────┘
          └────────────┬────────────┘
                       ▼
               ┌───────────────┐
               │   fang-cli    │  Single 3.3 MB `fang` binary
               └───────────────┘
```

All six crates enforce:
- `#![forbid(unsafe_code)]`
- `clippy::pedantic = "warn"` with `-D warnings` in CI
- Permissive-only dependencies enforced via `deny.toml` (`MIT`, `Apache-2.0`, `BSD-*`, `ISC`, `Unicode-3.0`, `Zlib`)

---

## The 90-Byte Razer USB HID Wire Protocol (`fang-wire`)

Every Razer peripheral (USB Vendor ID `0x1532`) communicates control commands using fixed **90-byte HID Feature Reports** (transmitted via HIDAPI as a 91-byte buffer prefixed with `report_id`, usually `0x00`, or `0x07` for audio peripherals such as Leviathan V2 and Nommo V2 X):

| Byte Offset | Field | Description |
| --- | --- | --- |
| `0` | `status` | `0x00` New Command, `0x01` Busy, `0x02` Successful, `0x03` Failure, `0x04` No Response / Timeout, `0x05` Not Supported |
| `1` | `transaction_id` | Device-specific transaction group ID (`0x1F`, `0x3F`, `0x9F`, `0xFF`) |
| `2..=3` | `remaining_packets` | Big-endian packet sequence counter (`0x0000` for single-report transfers) |
| `4` | `protocol_type` | Always `0x00` |
| `5` | `data_size` | Number of valid argument bytes (`0..=80`) |
| `6` | `command_class` | Functional subsystem (`0x00`, `0x02`, `0x03`, `0x04`, `0x05`, `0x07`, `0x0F`) |
| `7` | `command_id` | Operation within the class (bit 7 `0x80` conventionally denotes read/get) |
| `8..=87` | `arguments` | Up to 80 bytes of big-endian command arguments / response payload |
| `88` | `crc` | XOR checksum of bytes `2..=87` (`report[2..88].iter().fold(0, |a, b| a ^ b)`) |
| `89` | `reserved` | Always `0x00` |

### Safety Invariants
- **Factory Test Mode Blocked**: Command `00/04` (Set Device Mode) refuses `0x02` (`FactoryTest`) at the protocol layer so Fang can never lock a device into factory diagnostics.
- **Synapse Driver Mode Recovery**: `fang mode normal` writes `0x00, 0x00` to `00/04` to restore peripherals left stuck in Synapse Driver Mode (`0x03`), re-enabling onboard DPI buttons, Fn keys, and hardware lighting.

---

## Hardware Quirks & Device Registry (`fang-hw`)

Real Razer hardware exhibits firmware quirks across product generations. `fang-hw` encodes these declaratively in `DeviceSpec` + `DeviceQuirks`:

1. **Transaction ID Groups**: Mice/keyboards expect `0x1F`, `0x3F`, `0x9F`, or `0xFF` depending on generation and wireless chipset; sending the wrong ID causes silent `0x04` timeouts.
2. **Wireless Reply Delays**: Wired peripherals answer in `600 µs`, while HyperSpeed wireless dongles and mouse docks require `4,900 µs` to `59,900 µs` between `SET_REPORT` and `GET_REPORT`.
3. **HyperPolling v2 Dual-Write**: 4K/8K mice (Viper V3 Pro, DeathAdder V3 Pro, Basilisk V3 Pro 35K, etc.) require writing `00/40` twice — first with `arg0 = 0x00` (active), then `arg0 = 0x01` (persistent) — for polling changes to stick across wireless reconnects.
4. **Custom HID Report IDs**: Soundbars and speakers (`Leviathan V2`, `Nommo V2 X`) use HID Report ID `0x07` instead of `0x00`.
5. **Composite Endpoint Scoring**: A single Razer mouse or keyboard exposes 3–5 USB HID interfaces (boot mouse/keyboard, consumer media, vendor feature channel). `fang-usb` scores every enumerated HID interface by device-specific hints (`interface_number`, `usage_page`, `usage`) and groups multi-interface composite devices by serial/path so the control channel is selected deterministically on Linux, Windows, and macOS.
6. **TOML Overlay Support**: Users can add new PIDs or override quirks without recompiling by placing entries in `~/.config/fang/devices.toml`.

---

## Transport & Wire-Accurate Simulator (`fang-usb`)

`HidTransport` abstracts OS HID I/O behind a clean trait with two implementations:

- **`HidApiTransport`**: Uses `hidapi` with `linux-native-basic-udev` (pure-Rust Linux `hidraw` without `libudev-dev`), `windows-native` (`hid.dll`, no WinUSB/Zadig driver swap), and `macos-shared-device` (`IOHIDManager`).
- **`VirtualTransport`**: Simulates a 4-device Razer desk (`Viper V3 Pro`, `Basilisk V3 Pro`, `BlackWidow V4 Pro 75%`, `Firefly V2 Pro`) by parsing and answering real 90-byte `RazerReport` feature reports, validating XOR CRCs, and mutating simulated firmware registers.

`DeviceSession` wraps any `HidDeviceHandle` with:
- Automatic reply wait + retry on `ReportStatus::Busy` (`0x01`) or transient `Timeout` (`0x04`)
- Dual-write HyperPolling execution
- Bounded in-memory ring buffer (`PacketTrace`) recording every TX/RX 90-byte hex frame for debugging in the Web Control Panel

---

## Security Model (`fang-hub`)

- **Localhost-only by default**: Binds to `127.0.0.1:41937`.
- **Cross-site write protection**: Middleware inspects `Sec-Fetch-Site` on every non-`GET`/`HEAD`/`OPTIONS` request and rejects any browser request carrying a value other than `same-origin` or `none` with `403 Forbidden`.
- **Path-traversal protection**: `ProfileStore` strictly validates profile identifiers (`[a-zA-Z0-9_-]`) before resolving files on disk.
- **Zero external runtime assets**: The Web Control Panel HTML/CSS/JS is embedded directly into the Rust binary via `include_str!` — zero CDN requests, zero external fonts, zero trackers.
