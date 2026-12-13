# Razer 90-Byte USB HID Protocol

Fang implements Razer's 90-byte USB HID Feature Report wire protocol in `crates/fang-wire` with `#![forbid(unsafe_code)]`.

## Report Frame Layout

Every control exchange sends a `SET_FEATURE_REPORT`, sleeps for the peripheral's wireless/wired reply window (`600 µs` – `59.9 ms`), and reads back a `GET_FEATURE_REPORT`:

```text
Offset   Size   Field
------   ----   -----
0        1      status (0x00=New, 0x01=Busy, 0x02=Success, 0x03=Fail, 0x04=Timeout, 0x05=Unsupported)
1        1      transaction_id (0x1F / 0x3F / 0x9F / 0xFF)
2..=3    2      remaining_packets (big-endian)
4        1      protocol_type (0x00)
5        1      data_size (0..=80)
6        1      command_class
7        1      command_id
8..=87   80     arguments (big-endian payload)
88       1      crc = XOR(bytes[2..=87])
89       1      reserved (0x00)
```

When transmitted over HIDAPI, a 1-byte HID Report ID (`0x00` for standard peripherals; `0x07` for Leviathan V2 / Nommo V2 X audio devices) is prepended, making a 91-byte transfer buffer.

## Implemented Command Classes

| Class | Subsystem | Operations |
| --- | --- | --- |
| `0x00` | Device Info & Polling | Firmware (`00/81`), Serial (`00/82`), Device Mode (`00/04` & `00/84`), Classic Polling (`00/05` & `00/85`), HyperPolling v2 (`00/40` & `00/C0`) |
| `0x02` | Controls & Keymaps | Basilisk scroll mode (`02/14`), scroll acceleration (`02/16`), Smart-Reel (`02/17`), Fn toggle (`02/06`), debounce (`02/19`), onboard mouse (`02/0C`) & keyboard (`02/0D`) remaps |
| `0x03` | Classic / Matrix RGB | Classic LED state/effect/color/brightness (`03/00..03/04`), Standard Matrix (`03/0A`), Mouse Extended Matrix (`03/0D`) |
| `0x04` | Mouse Sensor DPI | Active X/Y DPI (`04/05` & `04/85`), multi-stage 1–5 onboard DPI table (`04/06` & `04/86`) |
| `0x05` | Onboard Profiles | Profile count & active profile query (`05/81` & `05/83`) |
| `0x07` | Power & Battery | Battery % (`07/80`), charging status (`07/84`), idle sleep (`07/03` & `07/83`), low-battery threshold (`07/01` & `07/81`), dock brightness (`07/02`), dongle LED (`07/10`) |
| `0x0F` | Extended Matrix RGB | Modern Chroma effects (`0F/02`), custom per-LED rows (`0F/03`), brightness (`0F/04` & `0F/84`) |
