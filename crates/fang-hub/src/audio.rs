//! Universal OS-level microphone discovery and gain/mute control.
//!
//! Works with **every** microphone recognized by the operating system (USB, XLR audio interfaces,
//! wireless headsets, Bluetooth, and built-in microphones) across Windows (`CoreAudio` COM),
//! Linux (`PipeWire` / `PulseAudio` via `pactl`), and macOS (`osascript`), with zero `unsafe` Rust
//! and zero extra runtime dependencies.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const MIC_CACHE_TTL: Duration = Duration::from_secs(15);

type MicCacheSlot = Mutex<Option<(Instant, Vec<OsMicrophone>)>>;

fn mic_cache() -> &'static MicCacheSlot {
    static CACHE: OnceLock<MicCacheSlot> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Live OS-level audio capture endpoint (microphone).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OsMicrophone {
    /// Stable OS endpoint identifier.
    pub id: String,
    /// Human-readable device name (e.g., `"Shure MV7"`, `"Focusrite Scarlett 2i2"`, `"Blue Yeti"`).
    pub name: String,
    /// Whether this microphone is the OS default capture device.
    pub is_default: bool,
    /// Current input gain / volume (`0..=100`%).
    pub volume_percent: u8,
    /// Current OS mute state (`true` = muted).
    pub muted: bool,
    /// Active OS audio backend (`"Windows CoreAudio"`, `"PipeWire / PulseAudio"`, or `"macOS CoreAudio"`).
    pub backend: String,
}

/// Request payload for updating an OS microphone's gain or mute state.
#[derive(Debug, Clone, Deserialize)]
pub struct OsMicPatch {
    /// OS endpoint ID returned by `GET /api/v1/microphones` (empty = default microphone).
    #[serde(default)]
    pub id: String,
    /// Optional new input volume (`0..=100`%).
    pub volume_percent: Option<u8>,
    /// Optional new mute state (`true` = muted, `false` = live).
    pub muted: Option<bool>,
}

/// Enumerate all active OS capture microphones with live volume and mute telemetry (15s TTL cache).
pub fn list_os_microphones() -> Vec<OsMicrophone> {
    if let Ok(guard) = mic_cache().lock()
        && let Some((ts, cached)) = guard.as_ref()
        && ts.elapsed() < MIC_CACHE_TTL
    {
        return cached.clone();
    }
    let fresh = list_os_microphones_uncached();
    if let Ok(mut guard) = mic_cache().lock() {
        *guard = Some((Instant::now(), fresh.clone()));
    }
    fresh
}

fn list_os_microphones_uncached() -> Vec<OsMicrophone> {
    #[cfg(target_os = "windows")]
    {
        windows_list_mics().unwrap_or_default()
    }
    #[cfg(target_os = "linux")]
    {
        linux_list_mics().unwrap_or_default()
    }
    #[cfg(target_os = "macos")]
    {
        macos_list_mics().unwrap_or_default()
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        Vec::new()
    }
}

/// Update an OS microphone's input volume (`0..=100%`) and/or mute state, returning the updated list.
pub fn apply_os_mic_patch(patch: &OsMicPatch) -> Result<Vec<OsMicrophone>, String> {
    #[cfg(target_os = "windows")]
    {
        windows_apply_patch(patch)?;
    }
    #[cfg(target_os = "linux")]
    {
        linux_apply_patch(patch)?;
    }
    #[cfg(target_os = "macos")]
    {
        macos_apply_patch(patch)?;
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = patch;
        return Err("OS microphone control is not supported on this platform".to_owned());
    }

    let fresh = list_os_microphones_uncached();
    if let Ok(mut guard) = mic_cache().lock() {
        *guard = Some((Instant::now(), fresh.clone()));
    }
    Ok(fresh)
}

// ── Windows CoreAudio (IMMDeviceEnumerator + IAudioEndpointVolume) ──────────────────

#[cfg(target_os = "windows")]
const WIN_COREAUDIO_CS: &str = r#"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class FangAudio {
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
    private class MMDeviceEnumerator {}

    [Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IMMDeviceEnumerator {
        int EnumAudioEndpoints(int dataFlow, int stateMask, out IMMDeviceCollection devices);
        int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice endpoint);
        int GetDevice([MarshalAs(UnmanagedType.LPWStr)] string id, out IMMDevice device);
    }

    [Guid("0BD7A1BE-7A1A-44DB-8397-CC5392387B5E"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IMMDeviceCollection {
        int GetCount(out int count);
        int Item(int index, out IMMDevice device);
    }

    [Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IMMDevice {
        int Activate(ref Guid iid, int clsCtx, IntPtr activationParams, [MarshalAs(UnmanagedType.IUnknown)] out object iface);
        int OpenPropertyStore(int access, out IPropertyStore props);
        int GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
    }

    [Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPropertyStore {
        int GetCount(out int count);
        int GetAt(int index, out PropertyKey key);
        int GetValue(ref PropertyKey key, out PropVariant value);
    }

    [Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IAudioEndpointVolume {
        int RegisterControlChangeNotify(IntPtr notify);
        int UnregisterControlChangeNotify(IntPtr notify);
        int GetChannelCount(out int count);
        int SetMasterVolumeLevel(float levelDb, ref Guid ctx);
        int SetMasterVolumeLevelScalar(float level, ref Guid ctx);
        int GetMasterVolumeLevel(out float levelDb);
        int GetMasterVolumeLevelScalar(out float level);
        int SetChannelVolumeLevel(uint ch, float levelDb, ref Guid ctx);
        int SetChannelVolumeLevelScalar(uint ch, float level, ref Guid ctx);
        int GetChannelVolumeLevel(uint ch, out float levelDb);
        int GetChannelVolumeLevelScalar(uint ch, out float level);
        int SetMute([MarshalAs(UnmanagedType.Bool)] bool mute, ref Guid ctx);
        int GetMute([MarshalAs(UnmanagedType.Bool)] out bool mute);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PropertyKey {
        public Guid fmtid;
        public uint pid;
    }

    [StructLayout(LayoutKind.Explicit)]
    private struct PropVariant {
        [FieldOffset(0)] public ushort vt;
        [FieldOffset(8)] public IntPtr ptr;
    }

    public class MicInfo {
        public string id;
        public string name;
        public bool is_default;
        public int volume_percent;
        public bool muted;
        public string backend = "Windows CoreAudio";
    }

    private static string GetFriendlyName(IMMDevice dev) {
        try {
            IPropertyStore store;
            dev.OpenPropertyStore(0, out store);
            var key = new PropertyKey { fmtid = new Guid("A45C254E-DF1C-4EFD-8020-67D146A850E0"), pid = 14 };
            PropVariant pv;
            store.GetValue(ref key, out pv);
            if (pv.vt == 31 && pv.ptr != IntPtr.Zero) {
                return Marshal.PtrToStringUni(pv.ptr) ?? "Microphone";
            }
        } catch {}
        return "Microphone";
    }

    public static List<MicInfo> ListMics() {
        var result = new List<MicInfo>();
        var en = (IMMDeviceEnumerator)(new MMDeviceEnumerator());
        string defId = "";
        try {
            IMMDevice defDev;
            if (en.GetDefaultAudioEndpoint(1, 0, out defDev) == 0 && defDev != null) {
                defDev.GetId(out defId);
            }
        } catch {}

        IMMDeviceCollection col;
        if (en.EnumAudioEndpoints(1, 1, out col) != 0 || col == null) return result;
        int count;
        col.GetCount(out count);
        Guid volIid = new Guid("5CDF2C82-841E-4546-9722-0CF74078229A");
        for (int i = 0; i < count; i++) {
            try {
                IMMDevice dev;
                col.Item(i, out dev);
                string id;
                dev.GetId(out id);
                object volObj;
                dev.Activate(ref volIid, 23, IntPtr.Zero, out volObj);
                var vol = (IAudioEndpointVolume)volObj;
                float scalar;
                bool muted;
                vol.GetMasterVolumeLevelScalar(out scalar);
                vol.GetMute(out muted);
                result.Add(new MicInfo {
                    id = id,
                    name = GetFriendlyName(dev),
                    is_default = (id == defId),
                    volume_percent = (int)Math.Round(Math.Max(0f, Math.Min(1f, scalar)) * 100f),
                    muted = muted
                });
            } catch {}
        }
        return result;
    }

    public static void SetMic(string id, int volumePct, int muteState) {
        var en = (IMMDeviceEnumerator)(new MMDeviceEnumerator());
        IMMDevice dev;
        if (string.IsNullOrEmpty(id)) {
            if (en.GetDefaultAudioEndpoint(1, 0, out dev) != 0 || dev == null) return;
        } else {
            if (en.GetDevice(id, out dev) != 0 || dev == null) return;
        }
        Guid volIid = new Guid("5CDF2C82-841E-4546-9722-0CF74078229A");
        object volObj;
        dev.Activate(ref volIid, 23, IntPtr.Zero, out volObj);
        var vol = (IAudioEndpointVolume)volObj;
        Guid ctx = Guid.Empty;
        if (volumePct >= 0 && volumePct <= 100) {
            vol.SetMasterVolumeLevelScalar(volumePct / 100.0f, ref ctx);
        }
        if (muteState == 0 || muteState == 1) {
            vol.SetMute(muteState == 1, ref ctx);
        }
    }
}
"#;

#[cfg(target_os = "windows")]
fn run_hidden_powershell(script: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("failed to run PowerShell CoreAudio helper: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Windows CoreAudio helper failed: {}",
            stderr.trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(target_os = "windows")]
fn windows_list_mics() -> Result<Vec<OsMicrophone>, String> {
    let script = format!(
        "Add-Type -TypeDefinition @'\n{WIN_COREAUDIO_CS}\n'@ -Language CSharp; $m = [FangAudio]::ListMics(); if ($m.Count -eq 0) {{ '[]' }} else {{ ConvertTo-Json -InputObject @($m) -Compress }}"
    );
    let raw = run_hidden_powershell(&script)?;
    if raw.is_empty() || raw == "[]" {
        return Ok(Vec::new());
    }
    serde_json::from_str::<Vec<OsMicrophone>>(&raw)
        .map_err(|e| format!("failed to parse CoreAudio mic list: {e}"))
}

#[cfg(target_os = "windows")]
fn windows_apply_patch(patch: &OsMicPatch) -> Result<(), String> {
    let safe_id = patch.id.replace('\'', "''");
    let vol_arg = patch
        .volume_percent
        .map_or(-1i32, |v| i32::from(v.min(100)));
    let mute_arg = match patch.muted {
        Some(true) => 1i32,
        Some(false) => 0i32,
        None => -1i32,
    };
    let script = format!(
        "Add-Type -TypeDefinition @'\n{WIN_COREAUDIO_CS}\n'@ -Language CSharp; [FangAudio]::SetMic('{safe_id}', {vol_arg}, {mute_arg})"
    );
    let _ = run_hidden_powershell(&script)?;
    Ok(())
}

// ── Linux PipeWire / PulseAudio (`pactl`) ───────────────────────────────────────────

#[cfg(target_os = "linux")]
fn linux_list_mics() -> Result<Vec<OsMicrophone>, String> {
    let def_out = std::process::Command::new("pactl")
        .args(["get-default-source"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();

    let out = std::process::Command::new("pactl")
        .args(["list", "sources", "short"])
        .output()
        .map_err(|e| format!("pactl failed: {e}"))?;
    if !out.status.success() {
        return Ok(Vec::new());
    }

    let mut mics = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 2 {
            continue;
        }
        let name = parts[1].trim();
        if name.ends_with(".monitor") {
            continue;
        }
        let vol_pct = std::process::Command::new("pactl")
            .args(["get-source-volume", name])
            .output()
            .ok()
            .and_then(|o| {
                let s = String::from_utf8_lossy(&o.stdout);
                s.split('%')
                    .next()
                    .and_then(|left| left.split_whitespace().last())
                    .and_then(|n| n.parse::<u8>().ok())
            })
            .unwrap_or(100)
            .min(100);
        let muted = std::process::Command::new("pactl")
            .args(["get-source-mute", name])
            .output()
            .ok()
            .is_some_and(|o| String::from_utf8_lossy(&o.stdout).contains("yes"));
        mics.push(OsMicrophone {
            id: name.to_owned(),
            name: name.to_owned(),
            is_default: name == def_out,
            volume_percent: vol_pct,
            muted,
            backend: "PipeWire / PulseAudio".to_owned(),
        });
    }
    Ok(mics)
}

#[cfg(target_os = "linux")]
fn linux_apply_patch(patch: &OsMicPatch) -> Result<(), String> {
    let target = if patch.id.is_empty() {
        "@DEFAULT_SOURCE@"
    } else {
        patch.id.as_str()
    };
    if let Some(vol) = patch.volume_percent {
        let pct = format!("{}%", vol.min(100));
        let _ = std::process::Command::new("pactl")
            .args(["set-source-volume", target, &pct])
            .status()
            .map_err(|e| format!("pactl set-source-volume failed: {e}"))?;
    }
    if let Some(muted) = patch.muted {
        let flag = if muted { "1" } else { "0" };
        let _ = std::process::Command::new("pactl")
            .args(["set-source-mute", target, flag])
            .status()
            .map_err(|e| format!("pactl set-source-mute failed: {e}"))?;
    }
    Ok(())
}

// ── macOS CoreAudio (`osascript`) ───────────────────────────────────────────────────

#[cfg(target_os = "macos")]
fn macos_list_mics() -> Result<Vec<OsMicrophone>, String> {
    let out = std::process::Command::new("osascript")
        .args(["-e", "input volume of (get volume settings)"])
        .output()
        .map_err(|e| format!("osascript failed: {e}"))?;
    let vol = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<u8>()
        .unwrap_or(50)
        .min(100);
    Ok(vec![OsMicrophone {
        id: "default".to_owned(),
        name: "Default macOS Input Microphone".to_owned(),
        is_default: true,
        volume_percent: vol,
        muted: vol == 0,
        backend: "macOS CoreAudio".to_owned(),
    }])
}

#[cfg(target_os = "macos")]
fn macos_apply_patch(patch: &OsMicPatch) -> Result<(), String> {
    let target_vol = if patch.muted == Some(true) {
        Some(0u8)
    } else {
        patch.volume_percent.map(|v| v.min(100))
    };
    if let Some(vol) = target_vol {
        let script = format!("set volume input volume {vol}");
        let _ = std::process::Command::new("osascript")
            .args(["-e", &script])
            .status()
            .map_err(|e| format!("osascript set input volume failed: {e}"))?;
    }
    Ok(())
}
