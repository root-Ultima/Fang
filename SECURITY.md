# Security Policy

## Supported Versions

| Version | Supported |
| --- | --- |
| `0.1.x` | Yes |

## Security Posture

- **Zero `unsafe` code**: `#![forbid(unsafe_code)]` is enforced at the workspace root across all 6 crates.
- **No cloud, no telemetry, no remote code execution**: Fang never initiates outbound network requests.
- **Localhost daemon hardening**: `fang serve` binds to `127.0.0.1` by default and rejects cross-site browser state-changing requests via `Sec-Fetch-Site` enforcement.
- **Hardware safety**: Destructive Factory Test Mode (`0x02`) is blocked at the protocol layer in `fang-wire`.
- **Supply-chain auditing**: `deny.toml` enforces permissive licenses and runs advisory checks in CI.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities. Instead, report privately via [GitHub Security Advisories](https://github.com/root-Ultima/Fang/security/advisories/new). Include reproduction steps, platform details, and affected versions; we will acknowledge reports promptly.
