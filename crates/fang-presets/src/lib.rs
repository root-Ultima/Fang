//! Declarative TOML profile schema, built-in presets, storage, and multi-device apply engine.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use fang_hw::{DeviceCategory, DeviceRegistry, LightingProtocol};
use fang_usb::{DeviceSession, HidTransport};
use fang_wire::{
    DeviceMode, DpiStages, DpiValue, LightingEffect, PollingProtocol, PollingRate, Rgb, ScrollMode,
    Storage, WaveDirection,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned while loading, saving, validating, or applying profiles.
#[derive(Debug, Error)]
pub enum ProfileError {
    /// Filesystem I/O failure.
    #[error("profile I/O error at `{path}`: {source}")]
    Io {
        /// Path that failed.
        path: String,
        /// Underlying OS error.
        #[source]
        source: std::io::Error,
    },

    /// Failed to deserialize TOML profile.
    #[error("invalid profile TOML in `{path}`: {source}")]
    Parse {
        /// Profile file path.
        path: String,
        /// TOML parse error.
        #[source]
        source: toml::de::Error,
    },

    /// Failed to serialize profile to TOML.
    #[error("failed to serialize profile `{name}`: {source}")]
    Serialize {
        /// Profile name.
        name: String,
        /// TOML serialize error.
        #[source]
        source: toml::ser::Error,
    },

    /// Requested profile name was not found.
    #[error("profile `{0}` not found")]
    NotFound(String),

    /// Invalid profile name (path traversal or empty).
    #[error("invalid profile name `{0}`: use alphanumeric, `-`, or `_` only")]
    InvalidName(String),

    /// Underlying HID transport error while applying a profile.
    #[error(transparent)]
    Hid(#[from] fang_usb::HidError),
}

/// Convenience result alias for `fang-presets`.
pub type Result<T> = std::result::Result<T, ProfileError>;

/// Settings applied to a peripheral category or specific device slug inside a [`Profile`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceProfileRule {
    /// Optional target DPI (X/Y).
    #[serde(default)]
    pub dpi: Option<DpiValue>,
    /// Optional 1–5 onboard DPI stages.
    #[serde(default)]
    pub dpi_stages: Option<DpiStages>,
    /// Optional USB polling rate in Hz (`125`, `250`, `500`, `1000`, `2000`, `4000`, `8000`).
    #[serde(default)]
    pub polling_hz: Option<u16>,
    /// Optional LED brightness (`0..=255`).
    #[serde(default)]
    pub brightness: Option<u8>,
    /// Optional Chroma lighting effect.
    #[serde(default)]
    pub effect: Option<LightingEffect>,
    /// Whether lighting writes should persist to onboard memory (`VARSTORE`). Defaults to session-only.
    #[serde(default)]
    pub persist_lighting: bool,
    /// Optional wireless idle sleep timer in seconds (`60..=900`).
    #[serde(default)]
    pub idle_seconds: Option<u16>,
    /// Optional low-battery warning percentage (`5..=25`).
    #[serde(default)]
    pub low_battery_percent: Option<u8>,
    /// Optional Basilisk scroll wheel mode.
    #[serde(default)]
    pub scroll_mode: Option<ScrollMode>,
    /// Optional scroll wheel acceleration toggle.
    #[serde(default)]
    pub scroll_acceleration: Option<bool>,
    /// Optional Smart-Reel auto-clutch toggle.
    #[serde(default)]
    pub smart_reel: Option<bool>,
    /// Always ensure Normal Mode (`0x00`) so Fn/media keys never stay trapped in Driver Mode.
    #[serde(default = "default_true")]
    pub ensure_normal_mode: bool,
}

const fn default_true() -> bool {
    true
}

/// Named, shareable peripheral profile stored as human-readable TOML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// Stable profile identifier (e.g., `esports-8k`, `stealth-dark`).
    pub name: String,
    /// Human-readable summary shown in CLI and Web Control Panel.
    pub description: String,
    /// Whether this profile is one of Fang's built-in presets.
    #[serde(default)]
    pub builtin: bool,
    /// Global fallback rule applied to every matched peripheral.
    #[serde(default)]
    pub global: DeviceProfileRule,
    /// Per-category rules (`mouse`, `keyboard`, `mousemat`, `dock`, `audio`, `accessory`).
    #[serde(default)]
    pub categories: BTreeMap<String, DeviceProfileRule>,
    /// Per-device slug overrides (e.g., `viper-v3-pro-wireless`).
    #[serde(default)]
    pub devices: BTreeMap<String, DeviceProfileRule>,
}

impl Profile {
    /// Merge `global` → `categories[category]` → `devices[slug]` into one effective rule for a peripheral.
    pub fn resolve_for(&self, slug: &str, category: DeviceCategory) -> DeviceProfileRule {
        let mut merged = self.global.clone();
        let cat_key = category_key(category);
        if let Some(cat_rule) = self.categories.get(cat_key) {
            overlay_rule(&mut merged, cat_rule);
        }
        if let Some(dev_rule) = self.devices.get(slug) {
            overlay_rule(&mut merged, dev_rule);
        }
        merged
    }
}

fn category_key(category: DeviceCategory) -> &'static str {
    match category {
        DeviceCategory::Mouse => "mouse",
        DeviceCategory::Keyboard => "keyboard",
        DeviceCategory::Mousemat => "mousemat",
        DeviceCategory::Dock => "dock",
        DeviceCategory::Audio => "audio",
        DeviceCategory::Headset => "headset",
        DeviceCategory::Microphone => "microphone",
        DeviceCategory::Camera => "camera",
        DeviceCategory::StreamController => "stream_controller",
        DeviceCategory::Keypad => "keypad",
        DeviceCategory::Gamepad => "gamepad",
        DeviceCategory::Motherboard => "motherboard",
        DeviceCategory::Accessory => "accessory",
        DeviceCategory::Unknown => "unknown",
    }
}

fn overlay_rule(base: &mut DeviceProfileRule, over: &DeviceProfileRule) {
    if over.dpi.is_some() {
        base.dpi = over.dpi;
    }
    if over.dpi_stages.is_some() {
        base.dpi_stages.clone_from(&over.dpi_stages);
    }
    if over.polling_hz.is_some() {
        base.polling_hz = over.polling_hz;
    }
    if over.brightness.is_some() {
        base.brightness = over.brightness;
    }
    if over.effect.is_some() {
        base.effect.clone_from(&over.effect);
    }
    if over.persist_lighting {
        base.persist_lighting = true;
    }
    if over.idle_seconds.is_some() {
        base.idle_seconds = over.idle_seconds;
    }
    if over.low_battery_percent.is_some() {
        base.low_battery_percent = over.low_battery_percent;
    }
    if over.scroll_mode.is_some() {
        base.scroll_mode = over.scroll_mode;
    }
    if over.scroll_acceleration.is_some() {
        base.scroll_acceleration = over.scroll_acceleration;
    }
    if over.smart_reel.is_some() {
        base.smart_reel = over.smart_reel;
    }
    base.ensure_normal_mode = over.ensure_normal_mode;
}

/// Outcome of applying a profile to one connected peripheral.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceApplyReport {
    /// Target device ID.
    pub device_id: String,
    /// Human-readable device name.
    pub device_name: String,
    /// Changes successfully applied (or planned when `dry_run = true`).
    pub applied: Vec<String>,
    /// Unsupported or skipped settings with reasons.
    pub skipped: Vec<String>,
    /// Non-fatal hardware errors encountered on individual settings.
    pub errors: Vec<String>,
}

/// Aggregate outcome of applying a [`Profile`] across all connected peripherals.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileApplyReport {
    /// Applied profile name.
    pub profile: String,
    /// Whether this run was a read-only dry run.
    pub dry_run: bool,
    /// Per-device results.
    pub devices: Vec<DeviceApplyReport>,
}

/// Manage built-in and user-defined TOML profiles stored under a config directory.
#[derive(Debug, Clone)]
pub struct ProfileStore {
    dir: PathBuf,
}

impl ProfileStore {
    /// Open a profile store rooted at `dir` (typically `~/.config/fang/profiles`).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Resolve the default platform config directory (`$XDG_CONFIG_HOME/fang/profiles` or `~/.config/fang/profiles`).
    pub fn default_dir() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
            && !xdg.trim().is_empty()
        {
            return PathBuf::from(xdg).join("fang").join("profiles");
        }
        if let Ok(appdata) = std::env::var("APPDATA")
            && !appdata.trim().is_empty()
        {
            return PathBuf::from(appdata).join("fang").join("profiles");
        }
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            return PathBuf::from(home)
                .join(".config")
                .join("fang")
                .join("profiles");
        }
        PathBuf::from(".fang").join("profiles")
    }

    /// Return the directory backing this store.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// List all available profiles (built-in presets merged with user TOML profiles on disk).
    pub fn list(&self) -> Result<Vec<Profile>> {
        let mut by_name: BTreeMap<String, Profile> = BTreeMap::new();
        for preset in builtin_presets() {
            by_name.insert(preset.name.clone(), preset);
        }

        if self.dir.exists() {
            let entries = fs::read_dir(&self.dir).map_err(|source| ProfileError::Io {
                path: self.dir.display().to_string(),
                source,
            })?;
            for entry in entries {
                let entry = entry.map_err(|source| ProfileError::Io {
                    path: self.dir.display().to_string(),
                    source,
                })?;
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                    continue;
                }
                let raw = fs::read_to_string(&path).map_err(|source| ProfileError::Io {
                    path: path.display().to_string(),
                    source,
                })?;
                let mut profile: Profile =
                    toml::from_str(&raw).map_err(|source| ProfileError::Parse {
                        path: path.display().to_string(),
                        source,
                    })?;
                profile.builtin = false;
                by_name.insert(profile.name.clone(), profile);
            }
        }

        Ok(by_name.into_values().collect())
    }

    /// Load a single profile by name (checking user overrides first, then built-in presets).
    pub fn get(&self, name: &str) -> Result<Profile> {
        validate_profile_name(name)?;
        let all = self.list()?;
        all.into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| ProfileError::NotFound(name.to_owned()))
    }

    /// Persist a profile to `<dir>/<name>.toml`.
    pub fn save(&self, profile: &Profile) -> Result<PathBuf> {
        validate_profile_name(&profile.name)?;
        fs::create_dir_all(&self.dir).map_err(|source| ProfileError::Io {
            path: self.dir.display().to_string(),
            source,
        })?;
        let path = self.dir.join(format!("{}.toml", profile.name));
        let mut to_write = profile.clone();
        to_write.builtin = false;
        let encoded =
            toml::to_string_pretty(&to_write).map_err(|source| ProfileError::Serialize {
                name: profile.name.clone(),
                source,
            })?;
        fs::write(&path, encoded).map_err(|source| ProfileError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Ok(path)
    }
}

/// Validate a profile name against path traversal and unsafe characters.
pub fn validate_profile_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ProfileError::InvalidName(name.to_owned()));
    }
    Ok(())
}

/// Apply a [`Profile`] to a single open [`DeviceSession`].
#[allow(clippy::too_many_lines)]
pub fn apply_profile_to_session(
    session: &mut DeviceSession,
    profile: &Profile,
    dry_run: bool,
) -> DeviceApplyReport {
    let spec = session.spec().clone();
    let rule = profile.resolve_for(&spec.slug, spec.category);
    let mut report = DeviceApplyReport {
        device_id: session.device().id.clone(),
        device_name: spec.name.clone(),
        applied: Vec::new(),
        skipped: Vec::new(),
        errors: Vec::new(),
    };

    if rule.ensure_normal_mode {
        if dry_run {
            report.applied.push("device_mode -> normal".to_owned());
        } else {
            match session.set_device_mode(DeviceMode::Normal) {
                Ok(()) => report.applied.push("device_mode -> normal".to_owned()),
                Err(e) => report.errors.push(format!("device_mode: {e}")),
            }
        }
    }

    if let Some(stages) = &rule.dpi_stages {
        if spec.capabilities.dpi_stages {
            let desc = format!(
                "dpi_stages -> {} stages (active #{})",
                stages.stages.len(),
                stages.active_stage
            );
            if dry_run {
                report.applied.push(desc);
            } else {
                match session.set_dpi_stages(stages) {
                    Ok(_) => report.applied.push(desc),
                    Err(e) => report.errors.push(format!("dpi_stages: {e}")),
                }
            }
        } else {
            report.skipped.push("dpi_stages (not supported)".to_owned());
        }
    } else if let Some(dpi) = rule.dpi {
        if spec.capabilities.dpi {
            let desc = format!("dpi -> {dpi}");
            if dry_run {
                report.applied.push(desc);
            } else {
                match session.set_dpi(dpi, false) {
                    Ok(actual) => report.applied.push(format!("dpi -> {actual}")),
                    Err(e) => report.errors.push(format!("dpi: {e}")),
                }
            }
        } else {
            report.skipped.push("dpi (not supported)".to_owned());
        }
    }

    if let Some(hz) = rule.polling_hz {
        match spec.capabilities.polling {
            PollingProtocol::None => report
                .skipped
                .push("polling_rate (not supported)".to_owned()),
            PollingProtocol::Classic => {
                // Gracefully clamp >1000Hz presets to 1000Hz on classic mice.
                let target_hz = hz.min(1000);
                if let Ok(rate) = PollingRate::from_hz(target_hz) {
                    if dry_run {
                        report.applied.push(format!("polling_rate -> {rate}"));
                    } else {
                        match session.set_polling_rate(rate) {
                            Ok(r) => report.applied.push(format!("polling_rate -> {r}")),
                            Err(e) => report.errors.push(format!("polling_rate: {e}")),
                        }
                    }
                }
            }
            PollingProtocol::HyperPolling | PollingProtocol::HyperPollingDualWrite => {
                if let Ok(rate) = PollingRate::from_hz(hz) {
                    if dry_run {
                        report.applied.push(format!("polling_rate -> {rate}"));
                    } else {
                        match session.set_polling_rate(rate) {
                            Ok(r) => report.applied.push(format!("polling_rate -> {r}")),
                            Err(e) => report.errors.push(format!("polling_rate: {e}")),
                        }
                    }
                }
            }
        }
    }

    let storage = if rule.persist_lighting {
        Storage::VarStore
    } else {
        Storage::NoStore
    };

    if let Some(brightness) = rule.brightness {
        if spec.capabilities.lighting == LightingProtocol::None {
            report
                .skipped
                .push("brightness (no RGB hardware)".to_owned());
        } else {
            let desc = format!("brightness -> {brightness}/255");
            if dry_run {
                report.applied.push(desc);
            } else {
                match session.set_brightness(brightness, storage, None) {
                    Ok(_) => report.applied.push(desc),
                    Err(e) => report.errors.push(format!("brightness: {e}")),
                }
            }
        }
    }

    if let Some(effect) = &rule.effect {
        if spec.capabilities.lighting == LightingProtocol::None {
            report.skipped.push("effect (no RGB hardware)".to_owned());
        } else {
            let desc = format!("effect -> {effect:?}");
            if dry_run {
                report.applied.push(desc);
            } else {
                match session.set_effect(effect, storage, None) {
                    Ok(()) => report.applied.push(desc),
                    Err(e) => report.errors.push(format!("effect: {e}")),
                }
            }
        }
    }

    if let Some(idle) = rule.idle_seconds
        && spec.capabilities.idle_timer
    {
        let desc = format!("idle_timer -> {idle}s");
        if dry_run {
            report.applied.push(desc);
        } else {
            match session.set_idle_time(idle) {
                Ok(actual) => report.applied.push(format!("idle_timer -> {actual}s")),
                Err(e) => report.errors.push(format!("idle_timer: {e}")),
            }
        }
    }

    if let Some(mode) = rule.scroll_mode
        && spec.capabilities.scroll_wheel
    {
        let desc = format!("scroll_mode -> {mode:?}");
        if dry_run {
            report.applied.push(desc);
        } else {
            match session.set_scroll_mode(mode) {
                Ok(_) => report.applied.push(desc),
                Err(e) => report.errors.push(format!("scroll_mode: {e}")),
            }
        }
    }

    if let Some(smart) = rule.smart_reel
        && spec.capabilities.scroll_wheel
    {
        let desc = format!("smart_reel -> {smart}");
        if dry_run {
            report.applied.push(desc);
        } else {
            match session.set_smart_reel(smart) {
                Ok(_) => report.applied.push(desc),
                Err(e) => report.errors.push(format!("smart_reel: {e}")),
            }
        }
    }

    report
}

/// Apply a [`Profile`] across all Razer peripherals discovered on `transport`.
pub fn apply_profile_all(
    transport: &dyn HidTransport,
    registry: &DeviceRegistry,
    profile: &Profile,
    dry_run: bool,
) -> Result<ProfileApplyReport> {
    let devices = transport.enumerate(registry)?;
    let mut reports = Vec::with_capacity(devices.len());
    for dev in devices {
        let handle = transport.open(&dev)?;
        let mut session = DeviceSession::new(dev, handle);
        reports.push(apply_profile_to_session(&mut session, profile, dry_run));
    }
    Ok(ProfileApplyReport {
        profile: profile.name.clone(),
        dry_run,
        devices: reports,
    })
}

/// Built-in profiles ready out of the box with zero Synapse account or cloud sync.
#[allow(clippy::too_many_lines)]
pub fn builtin_presets() -> Vec<Profile> {
    let mut esports_cats = BTreeMap::new();
    esports_cats.insert(
        "mouse".to_owned(),
        DeviceProfileRule {
            dpi: Some(DpiValue::symmetric(1600)),
            dpi_stages: Some(DpiStages {
                active_stage: 2,
                stages: vec![
                    DpiValue::symmetric(800),
                    DpiValue::symmetric(1600),
                    DpiValue::symmetric(3200),
                ],
            }),
            polling_hz: Some(8000),
            idle_seconds: Some(600),
            scroll_mode: Some(ScrollMode::Tactile),
            smart_reel: Some(false),
            ..DeviceProfileRule::default()
        },
    );
    esports_cats.insert(
        "keyboard".to_owned(),
        DeviceProfileRule {
            polling_hz: Some(8000),
            brightness: Some(180),
            effect: Some(LightingEffect::Static {
                color: Rgb::RAZER_GREEN,
            }),
            ..DeviceProfileRule::default()
        },
    );

    let mut work_cats = BTreeMap::new();
    work_cats.insert(
        "mouse".to_owned(),
        DeviceProfileRule {
            dpi: Some(DpiValue::symmetric(1200)),
            polling_hz: Some(1000),
            idle_seconds: Some(300),
            scroll_mode: Some(ScrollMode::FreeSpin),
            smart_reel: Some(true),
            ..DeviceProfileRule::default()
        },
    );
    work_cats.insert(
        "keyboard".to_owned(),
        DeviceProfileRule {
            polling_hz: Some(1000),
            brightness: Some(140),
            effect: Some(LightingEffect::Static {
                color: Rgb::new(0xE2, 0xE8, 0xF0),
            }),
            ..DeviceProfileRule::default()
        },
    );

    vec![
        Profile {
            name: "esports-8k".to_owned(),
            description: "Maximum responsiveness: 8000 Hz HyperPolling, 1600 DPI active stage, tactile scroll, crisp emerald backlight.".to_owned(),
            builtin: true,
            global: DeviceProfileRule {
                brightness: Some(160),
                effect: Some(LightingEffect::Static {
                    color: Rgb::RAZER_GREEN,
                }),
                ensure_normal_mode: true,
                ..DeviceProfileRule::default()
            },
            categories: esports_cats,
            devices: BTreeMap::new(),
        },
        Profile {
            name: "stealth-dark".to_owned(),
            description: "Zero RGB distraction and maximum wireless battery life across all peripherals.".to_owned(),
            builtin: true,
            global: DeviceProfileRule {
                brightness: Some(0),
                effect: Some(LightingEffect::Off),
                polling_hz: Some(1000),
                idle_seconds: Some(180),
                ensure_normal_mode: true,
                ..DeviceProfileRule::default()
            },
            categories: BTreeMap::new(),
            devices: BTreeMap::new(),
        },
        Profile {
            name: "work-productivity".to_owned(),
            description: "Clean neutral white lighting, 1000 Hz polling, 1200 DPI, and Basilisk Smart-Reel free-spin enabled.".to_owned(),
            builtin: true,
            global: DeviceProfileRule {
                brightness: Some(128),
                effect: Some(LightingEffect::Static {
                    color: Rgb::new(0xE2, 0xE8, 0xF0),
                }),
                ensure_normal_mode: true,
                ..DeviceProfileRule::default()
            },
            categories: work_cats,
            devices: BTreeMap::new(),
        },
        Profile {
            name: "chroma-showcase".to_owned(),
            description: "Full-brightness Chroma Wave lighting synced across keyboards, mats, docks, and RGB mice.".to_owned(),
            builtin: true,
            global: DeviceProfileRule {
                brightness: Some(255),
                effect: Some(LightingEffect::Wave {
                    direction: WaveDirection::Right,
                    speed: 0x28,
                }),
                ensure_normal_mode: true,
                ..DeviceProfileRule::default()
            },
            categories: BTreeMap::new(),
            devices: BTreeMap::new(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use fang_usb::VirtualTransport;

    use super::*;

    #[test]
    fn profile_store_lists_presets_and_round_trips_custom_toml() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ProfileStore::new(dir.path());
        let presets = store.list().expect("list presets");
        assert!(presets.len() >= 4);

        let mut custom = store.get("esports-8k").expect("get preset");
        custom.name = "custom-lan".to_owned();
        custom.description = "LAN tournament config".to_owned();
        store.save(&custom).expect("save custom profile");

        let reloaded = store.get("custom-lan").expect("reload custom profile");
        assert_eq!(reloaded.description, "LAN tournament config");
        assert!(!reloaded.builtin);
    }

    #[test]
    fn apply_profile_updates_virtual_desk_devices() {
        let registry = DeviceRegistry::builtin();
        let transport = VirtualTransport::demo_desk(&registry);
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ProfileStore::new(dir.path());
        let profile = store.get("esports-8k").expect("preset");

        let report = apply_profile_all(&transport, &registry, &profile, false).expect("apply");
        assert_eq!(report.devices.len(), 4);
        for dev in &report.devices {
            assert!(
                dev.errors.is_empty(),
                "errors on {}: {:?}",
                dev.device_id,
                dev.errors
            );
            assert_ne!(dev.applied.len(), 0);
        }
    }

    #[test]
    fn profile_name_validation_blocks_path_traversal() {
        assert!(validate_profile_name("../evil").is_err());
        assert!(validate_profile_name("a/b").is_err());
        assert!(validate_profile_name("valid-profile_1").is_ok());
    }
}
