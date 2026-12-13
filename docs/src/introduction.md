# Introduction

**Fang** is a 100% pure-Rust, zero-unsafe, single-binary replacement for Razer Synapse.

Instead of installing a 1.2 GB Electron suite and background cloud services, Fang compiles to a **3.3 MB** native executable that communicates directly with Razer USB HID peripherals (`VID 0x1532`) in userspace across **Linux, Windows, and macOS**.

## What You Get in One Binary

- **Scriptable CLI** (`fang list`, `fang dpi`, `fang poll`, `fang rgb`, `fang battery`, `fang scroll`, `fang profile`) with `--json` output.
- **Declarative TOML Profiles** (`esports-8k`, `stealth-dark`, `work-productivity`, `chroma-showcase`, plus custom profiles in `~/.config/fang/profiles/`).
- **Local HTTP Daemon & Web Control Panel** (`fang serve`) with live controls, catalog search, and a real-time 90-byte HID packet trace inspector.
- **Wire-Accurate Virtual Desk** (`--virtual`) so you can test every command, profile, and API endpoint without hardware connected.
