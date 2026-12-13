# Contributing to Fang

Thank you for helping build a lightweight, pure-Rust replacement for Razer Synapse!

## Engineering Principles

1. **100% Pure Rust, Zero Unsafe**: Every crate in this workspace enforces `#![forbid(unsafe_code)]`.
2. **Permissive Dependencies Only**: All crates must pass `cargo deny check` (`MIT`, `Apache-2.0`, `BSD-*`, `ISC`, `Unicode-3.0`, `Zlib`). No GPL/LGPL runtime dependencies and no Electron/browser bloat.
3. **Pedantic Cleanliness**: Every PR must pass:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```
4. **Conventional Commits**: Use clear prefixes (`feat(protocol): ...`, `fix(hid): ...`, `docs: ...`, `chore: ...`).

## Adding Support for a New Razer Device

You can test a new device immediately without recompiling by adding an entry to `~/.config/fang/devices.toml`. Once verified on hardware:

1. Add the `DeviceSpec` entry to `crates/fang-hw/src/catalog.rs` with the verified USB PID, transaction ID, reply delay, capabilities, and any quirks.
2. Add or update unit tests in `crates/fang-hw/src/catalog.rs` if the device introduces a new quirk.
3. Include the output of `fang info --json` and any relevant 90-byte packet traces in your PR description.

## License

By contributing, you agree that your contributions will be dual-licensed under `MIT OR Apache-2.0`.
