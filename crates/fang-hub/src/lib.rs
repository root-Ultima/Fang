//! Embedded single-file Fang Control Panel UI and Axum local daemon server.

pub mod audio;

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use fang_hw::{DeviceRegistry, DeviceSpec};
use fang_presets::{Profile, ProfileApplyReport, ProfileStore, apply_profile_all};
use fang_usb::{
    DeviceSession, DeviceSnapshot, HidTransport, MicDspPatch, MicDspState, PacketTraceEntry,
};
use fang_wire::{
    DeviceMode, DpiStages, DpiValue, LightingEffect, PollingRate, Rgb, ScrollMode, Storage,
};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tower_http::trace::TraceLayer;
use tracing::info;

const CONTROL_PANEL_HTML: &str = include_str!("../assets/index.html");
const MAX_GLOBAL_PACKETS: usize = 120;

/// Default local daemon port (chosen outside common 3000/5173/8080 ranges).
pub const DEFAULT_PORT: u16 = 41937;

/// Live status of Fang's Always-On Keep-Alive & Auto-Restore Watchdog.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct WatchdogStatus {
    /// Unix epoch timestamp of the last keep-alive heartbeat.
    pub last_sync_epoch_secs: u64,
    /// Cumulative number of automatic reconnect / drift restores performed this session.
    pub restores_performed: u64,
    /// Number of devices currently protected by saved state.
    pub guarded_devices: usize,
    /// Whether OS autostart is enabled.
    pub autostart_enabled: bool,
}

/// Shared state held by the Fang local HTTP daemon.
pub struct DaemonState {
    /// Device catalog registry.
    pub registry: DeviceRegistry,
    /// Underlying HID transport (physical `HidApiTransport` or simulated `VirtualTransport`).
    pub transport: Arc<dyn HidTransport>,
    /// Profile store for built-in and user TOML profiles.
    pub profiles: ProfileStore,
    /// Whether the daemon is running against virtual demo hardware.
    pub virtual_mode: bool,
    /// Global bounded ring buffer of recent 90-byte HID exchanges.
    pub packets: Mutex<VecDeque<PacketTraceEntry>>,
    /// Live keep-alive watchdog telemetry.
    pub watchdog: Mutex<WatchdogStatus>,
    /// Signal used to gracefully shut down when a newer Fang instance takes over.
    shutdown: Arc<tokio::sync::Notify>,
}

impl std::fmt::Debug for DaemonState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DaemonState")
            .field("catalog_size", &self.registry.len())
            .field("virtual_mode", &self.virtual_mode)
            .finish_non_exhaustive()
    }
}

impl DaemonState {
    /// Create a new [`DaemonState`].
    pub fn new(
        registry: DeviceRegistry,
        transport: Arc<dyn HidTransport>,
        profiles: ProfileStore,
        virtual_mode: bool,
    ) -> Self {
        Self {
            registry,
            transport,
            profiles,
            virtual_mode,
            packets: Mutex::new(VecDeque::with_capacity(MAX_GLOBAL_PACKETS)),
            watchdog: Mutex::new(WatchdogStatus::default()),
            shutdown: Arc::new(tokio::sync::Notify::new()),
        }
    }

    fn record_packets(&self, entries: Vec<PacketTraceEntry>) {
        if let Ok(mut guard) = self.packets.lock() {
            for entry in entries {
                if guard.len() >= MAX_GLOBAL_PACKETS {
                    guard.pop_front();
                }
                guard.push_back(entry);
            }
        }
    }

    fn open_session(&self, device_id: &str) -> Result<DeviceSession, ApiError> {
        let devices = self
            .transport
            .enumerate(&self.registry)
            .map_err(ApiError::from_hid)?;
        let dev = devices
            .into_iter()
            .find(|d| d.id.eq_ignore_ascii_case(device_id))
            .ok_or_else(|| ApiError::not_found(format!("device `{device_id}` not found")))?;
        let handle = self.transport.open(&dev).map_err(ApiError::from_hid)?;
        Ok(DeviceSession::new(dev, handle))
    }
}

/// Structured JSON API error response.
#[derive(Debug, Serialize)]
pub struct ApiError {
    #[serde(skip)]
    status: StatusCode,
    /// Machine-readable error code.
    pub code: &'static str,
    /// Human-readable error message.
    pub message: String,
}

impl ApiError {
    fn not_found(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code: "not_found",
            message: message.into(),
        }
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "bad_request",
            message: message.into(),
        }
    }

    #[allow(clippy::needless_pass_by_value)]
    fn from_hid(err: fang_usb::HidError) -> Self {
        let status = match &err {
            fang_usb::HidError::DeviceNotFound(_) => StatusCode::NOT_FOUND,
            fang_usb::HidError::UnsupportedCapability { .. } | fang_usb::HidError::Protocol(_) => {
                StatusCode::BAD_REQUEST
            }
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self {
            status,
            code: "hid_error",
            message: err.to_string(),
        }
    }

    #[allow(clippy::needless_pass_by_value)]
    fn from_profile(err: fang_presets::ProfileError) -> Self {
        let status = match &err {
            fang_presets::ProfileError::NotFound(_) => StatusCode::NOT_FOUND,
            fang_presets::ProfileError::InvalidName(_) => StatusCode::BAD_REQUEST,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self {
            status,
            code: "profile_error",
            message: err.to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self)).into_response()
    }
}

/// Reject cross-site browser writes (`Sec-Fetch-Site` present and not `same-origin`/`none`).
async fn block_cross_site_writes(
    method: Method,
    headers: HeaderMap,
    request: axum::extract::Request,
    next: Next,
) -> Response {
    let is_write = !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
    if is_write
        && let Some(val) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok())
        && val != "same-origin"
        && val != "none"
    {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "code": "cross_site_blocked",
                "message": "cross-site state-changing requests are forbidden"
            })),
        )
            .into_response();
    }
    next.run(request).await
}

/// Build the Axum [`Router`] for Fang's local API and embedded Web Control Panel.
pub fn build_router(state: Arc<DaemonState>) -> Router {
    Router::new()
        .route("/", get(index_html))
        .route("/healthz", get(health))
        .route("/api/v1/health", get(health))
        .route("/api/v1/devices", get(list_devices))
        .route("/api/v1/devices/{id}/dpi", post(set_dpi))
        .route("/api/v1/devices/{id}/dpi-stages", post(set_dpi_stages))
        .route("/api/v1/devices/{id}/polling", post(set_polling))
        .route("/api/v1/devices/{id}/lighting", post(set_lighting))
        .route(
            "/api/v1/devices/{id}/keyboard-theme",
            post(set_keyboard_theme),
        )
        .route(
            "/api/v1/devices/{id}/custom-gradient",
            post(set_custom_gradient),
        )
        .route("/api/v1/devices/{id}/brightness", post(set_brightness))
        .route("/api/v1/devices/{id}/scroll", post(set_scroll))
        .route("/api/v1/devices/{id}/power", post(set_power))
        .route("/api/v1/devices/{id}/mode", post(set_mode))
        .route("/api/v1/profiles", get(list_profiles))
        .route("/api/v1/profiles/{name}/apply", post(apply_profile))
        .route("/api/v1/packets", get(list_packets))
        .route("/api/v1/catalog", get(search_catalog))
        .route("/api/v1/startup", get(get_startup).post(set_startup))
        .route("/api/v1/sync", post(force_sync_all))
        .route("/api/v1/config/export", get(export_config))
        .route("/api/v1/config/import", post(import_config))
        .route("/api/v1/microphones", get(list_microphones))
        .route("/api/v1/microphones/os", post(set_os_microphone))
        .route(
            "/api/v1/devices/{id}/mic",
            get(get_device_mic_dsp).post(set_device_mic_dsp),
        )
        .route("/api/v1/shutdown", post(request_shutdown))
        .layer(middleware::from_fn(block_cross_site_writes))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Bind and serve the Fang local daemon until Ctrl-C, SIGTERM, or replacement by a newer instance.
pub async fn serve(host: &str, port: u16, state: Arc<DaemonState>) -> std::io::Result<()> {
    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let listener = match TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
            info!(
                address = %addr,
                "existing Fang instance detected on port; requesting handoff"
            );
            request_existing_shutdown(addr).await;
            bind_with_retry(addr).await?
        }
        Err(err) => return Err(err),
    };
    let bound = listener.local_addr()?;
    info!(
        address = %bound,
        virtual_mode = state.virtual_mode,
        catalog_devices = state.registry.len(),
        "Fang daemon listening"
    );
    if !state.virtual_mode {
        ensure_autostart_on_first_run();
        spawn_keepalive_watchdog(Arc::clone(&state));
    }
    let shutdown = Arc::clone(&state.shutdown);
    axum::serve(listener, build_router(state))
        .with_graceful_shutdown(shutdown_signal(shutdown))
        .await
}

async fn request_existing_shutdown(addr: SocketAddr) {
    let _ = tokio::task::spawn_blocking(move || {
        use std::io::Write;
        if let Ok(mut stream) =
            std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(500))
        {
            let req = format!(
                "POST /api/v1/shutdown HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(req.as_bytes());
            let _ = stream.flush();
        }
    })
    .await;
}

async fn bind_with_retry(addr: SocketAddr) -> std::io::Result<TcpListener> {
    let mut last_err = None;
    for _ in 0..20 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        match TcpListener::bind(addr).await {
            Ok(l) => return Ok(l),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AddrInUse,
            "previous Fang instance did not release port in time",
        )
    }))
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct UserPreferences {
    #[serde(default)]
    startup_prompt_seen: bool,
    #[serde(default)]
    start_on_boot: bool,
}

#[derive(Serialize)]
struct StartupResponse {
    prompt_seen: bool,
    enabled: bool,
    supported: bool,
}

#[derive(Deserialize)]
struct SetStartupRequest {
    enabled: bool,
}

fn preferences_path() -> std::path::PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return std::path::PathBuf::from(xdg)
            .join("fang")
            .join("preferences.json");
    }
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return std::path::PathBuf::from(appdata)
            .join("fang")
            .join("preferences.json");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return std::path::PathBuf::from(home)
            .join(".config")
            .join("fang")
            .join("preferences.json");
    }
    std::path::PathBuf::from(".fang").join("preferences.json")
}

fn load_preferences() -> UserPreferences {
    let path = preferences_path();
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_preferences(prefs: &UserPreferences) -> std::io::Result<()> {
    let path = preferences_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(prefs).map_err(std::io::Error::other)?;
    std::fs::write(path, body)
}

fn apply_os_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        if enabled {
            let exe =
                std::env::current_exe().map_err(|e| format!("failed to locate fang.exe: {e}"))?;
            let value = format!("\"{}\" serve", exe.display());
            let status = std::process::Command::new("reg")
                .args([
                    "add", RUN_KEY, "/v", "Fang", "/t", "REG_SZ", "/d", &value, "/f",
                ])
                .status()
                .map_err(|e| format!("failed to run reg.exe: {e}"))?;
            if !status.success() {
                return Err("failed to register Fang startup entry".to_owned());
            }
        } else {
            let _ = std::process::Command::new("reg")
                .args(["delete", RUN_KEY, "/v", "Fang", "/f"])
                .status();
        }
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        let home = std::env::var("HOME").map_err(|_| "HOME not set".to_owned())?;
        let desktop_path = std::path::PathBuf::from(home)
            .join(".config")
            .join("autostart")
            .join("fang.desktop");
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("failed to locate fang binary: {e}"))?;
            if let Some(parent) = desktop_path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let entry = format!(
                "[Desktop Entry]\nType=Application\nName=Fang\nExec=\"{}\" serve\nX-GNOME-Autostart-enabled=true\n",
                exe.display()
            );
            std::fs::write(desktop_path, entry).map_err(|e| e.to_string())?;
        } else {
            let _ = std::fs::remove_file(desktop_path);
        }
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = enabled;
        Ok(())
    }
}

fn ensure_autostart_on_first_run() {
    let prefs = load_preferences();
    // Always repair/refresh the OS autostart entry when enabled (or on first launch)
    // so moving fang.exe or upgrading from older builds stays rock-solid.
    if !prefs.startup_prompt_seen || prefs.start_on_boot {
        if let Err(err) = apply_os_autostart(true) {
            tracing::warn!(error = %err, "could not register OS autostart");
            return;
        }
        if !prefs.startup_prompt_seen {
            let updated = UserPreferences {
                startup_prompt_seen: true,
                start_on_boot: true,
            };
            if let Err(err) = save_preferences(&updated) {
                tracing::warn!(error = %err, "could not persist autostart preference");
            } else {
                info!("registered Fang in OS startup on first launch");
            }
        }
    }
}

/// User-defined 3-stop per-key keyboard gradient persisted across sleep/reboots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CustomGradientConfig {
    left: Rgb,
    mid: Rgb,
    right: Rgb,
    /// `horizontal`, `vertical`, or `diagonal`.
    #[serde(default = "default_gradient_dir")]
    direction: String,
}

fn default_gradient_dir() -> String {
    "horizontal".to_owned()
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct SavedDeviceState {
    #[serde(default)]
    dpi: Option<DpiValue>,
    #[serde(default)]
    polling_rate: Option<PollingRate>,
    #[serde(default)]
    brightness: Option<u8>,
    #[serde(default)]
    effect: Option<LightingEffect>,
    #[serde(default)]
    keyboard_theme: Option<String>,
    #[serde(default)]
    custom_gradient: Option<CustomGradientConfig>,
    #[serde(default)]
    idle_seconds: Option<u16>,
    #[serde(default)]
    low_battery_percent: Option<u8>,
    #[serde(default)]
    scroll_mode: Option<ScrollMode>,
    #[serde(default)]
    smart_reel: Option<bool>,
    #[serde(default)]
    scroll_acceleration: Option<bool>,
    #[serde(default)]
    mic_dsp: Option<MicDspPatch>,
}

fn render_custom_gradient(cfg: &CustomGradientConfig, rows: usize, cols: usize) -> Vec<Vec<Rgb>> {
    let rows = rows.clamp(1, 8);
    let cols = cols.clamp(1, 24);
    let max_r = rows.saturating_sub(1).max(1);
    let max_c = cols.saturating_sub(1).max(1);
    let mut grid = vec![vec![Rgb::new(0, 0, 0); cols]; rows];
    for (r, row) in grid.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            *cell = match cfg.direction.as_str() {
                "vertical" => lerp_tri(cfg.left, cfg.mid, cfg.right, r, max_r),
                "diagonal" => lerp_tri(cfg.left, cfg.mid, cfg.right, c + r, max_c + max_r),
                _ => lerp_tri(cfg.left, cfg.mid, cfg.right, c, max_c),
            };
        }
    }
    grid
}

fn device_state_path() -> std::path::PathBuf {
    preferences_path()
        .parent()
        .map_or_else(
            || std::path::PathBuf::from(".fang"),
            std::path::Path::to_path_buf,
        )
        .join("device_state.json")
}

fn load_saved_device_states() -> std::collections::BTreeMap<String, SavedDeviceState> {
    std::fs::read_to_string(device_state_path())
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_all_device_states(map: &std::collections::BTreeMap<String, SavedDeviceState>) {
    let path = device_state_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(body) = serde_json::to_string_pretty(map) {
        let _ = std::fs::write(path, body);
    }
}

fn update_saved_device_state(id: &str, update: impl FnOnce(&mut SavedDeviceState)) {
    let mut map = load_saved_device_states();
    let entry = map.entry(id.to_owned()).or_default();
    update(entry);
    save_all_device_states(&map);
}

fn now_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[allow(clippy::too_many_lines)]
fn apply_saved_state_to_session(
    session: &mut DeviceSession,
    target: &SavedDeviceState,
    force_all: bool,
) -> bool {
    let mut restored = false;

    // 1. Recover Razer hardware if it accidentally dropped into Driver mode.
    if session.spec().protocol == fang_hw::VendorProtocol::Razer90Byte
        && let Ok(true) = session.ensure_normal_mode()
    {
        restored = true;
    }

    // 2. Restore mouse DPI if missing or drifted from saved value.
    if let Some(want_dpi) = target.dpi {
        let drifted = force_all || session.dpi().ok() != Some(want_dpi);
        if drifted && session.set_dpi(want_dpi, true).is_ok() {
            restored = true;
        }
    }

    // 3. Restore USB polling rate if drifted.
    if let Some(want_poll) = target.polling_rate {
        let drifted = force_all || session.polling_rate().ok() != Some(want_poll);
        if drifted && session.set_polling_rate(want_poll).is_ok() {
            restored = true;
        }
    }

    // 4. Restore wireless power & scroll settings on reconnect / forced sync.
    if force_all {
        if let Some(secs) = target.idle_seconds {
            let _ = session.set_idle_time(secs);
        }
        if let Some(pct) = target.low_battery_percent {
            let _ = session.set_low_battery_percent(pct);
        }
        if let Some(mode) = target.scroll_mode {
            let _ = session.set_scroll_mode(mode);
        }
        if let Some(sr) = target.smart_reel {
            let _ = session.set_smart_reel(sr);
        }
        if let Some(acc) = target.scroll_acceleration {
            let _ = session.set_scroll_acceleration(acc);
        }
    }

    // 5. Restore brightness if drifted.
    let mut lighting_drifted = force_all;
    if let Some(want_br) = target.brightness {
        let cur_br = session.brightness(None).ok();
        if force_all || cur_br != Some(want_br) {
            if session
                .set_brightness(want_br, Storage::VarStore, None)
                .is_ok()
            {
                restored = true;
            }
            lighting_drifted = true;
        }
    }

    // 6. Restore custom 3-color gradient, 6x22 matrix theme, or hardware effect.
    if lighting_drifted {
        if let Some(grad) = &target.custom_gradient {
            let rows = usize::from(session.spec().capabilities.matrix_rows.max(6));
            let cols = usize::from(session.spec().capabilities.matrix_cols.max(22));
            let grid = render_custom_gradient(grad, rows, cols);
            if session.set_custom_matrix_frame(&grid).is_ok() {
                restored = true;
            }
        } else if let Some(theme) = &target.keyboard_theme {
            let rows = usize::from(session.spec().capabilities.matrix_rows.max(6));
            let cols = usize::from(session.spec().capabilities.matrix_cols.max(22));
            if let Some(grid) = render_keyboard_theme(theme, rows, cols)
                && session.set_custom_matrix_frame(&grid).is_ok()
            {
                restored = true;
            }
        } else if let Some(effect) = &target.effect
            && session.set_effect(effect, Storage::VarStore, None).is_ok()
        {
            restored = true;
        }
    }

    // 7. Restore Shure MOTIV onboard microphone DSP settings on reconnect/force sync.
    if force_all
        && let Some(dsp_patch) = &target.mic_dsp
        && fang_usb::is_shure_motiv_mic(session.device().vid, session.device().pid)
        && session.set_mic_dsp(dsp_patch).is_ok()
    {
        restored = true;
    }
    restored
}

fn restore_saved_devices_once(
    state: &DaemonState,
    seen_paths: &mut std::collections::HashSet<String>,
    force_all: bool,
) -> u64 {
    let saved = load_saved_device_states();
    let prefs = load_preferences();
    let mut restored_count = 0u64;
    let Ok(discovered) = state.transport.enumerate(&state.registry) else {
        return 0;
    };
    let mut current_paths = std::collections::HashSet::with_capacity(discovered.len());
    for dev in discovered {
        current_paths.insert(dev.path.clone());
        let newly_connected = !seen_paths.contains(&dev.path);
        let Some(target) = saved.get(&dev.id) else {
            continue;
        };
        if !fang_usb::supports_live_protocol(dev.spec.protocol) {
            continue;
        }
        let Ok(handle) = state.transport.open(&dev) else {
            continue;
        };
        let mut session = DeviceSession::new(dev, handle);
        if apply_saved_state_to_session(&mut session, target, force_all || newly_connected) {
            restored_count += 1;
        }
    }
    *seen_paths = current_paths;
    if let Ok(mut guard) = state.watchdog.lock() {
        guard.last_sync_epoch_secs = now_epoch_secs();
        guard.restores_performed += restored_count;
        guard.guarded_devices = saved.len();
        guard.autostart_enabled = prefs.start_on_boot;
    }
    restored_count
}

fn spawn_keepalive_watchdog(state: Arc<DaemonState>) {
    tokio::spawn(async move {
        let shutdown = Arc::clone(&state.shutdown);
        let mut seen_paths = std::collections::HashSet::<String>::new();
        let mut tick: u64 = 0;
        // Initial restore 2s after boot so wireless dongles finish USB enumeration.
        tokio::select! {
            () = shutdown.notified() => return,
            () = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
        }
        loop {
            let st = Arc::clone(&state);
            // Force a full refresh on boot (tick 0) and every 10th tick (5 minutes)
            // so volatile custom 6x22 keyboard matrix frames stay locked forever.
            let force_all = tick.is_multiple_of(10);
            let mut local_seen = std::mem::take(&mut seen_paths);
            if let Ok(updated_seen) = tokio::task::spawn_blocking(move || {
                let _ = restore_saved_devices_once(&st, &mut local_seen, force_all);
                local_seen
            })
            .await
            {
                seen_paths = updated_seen;
            }
            tick = tick.wrapping_add(1);
            tokio::select! {
                () = shutdown.notified() => break,
                () = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
            }
        }
    });
}

async fn force_sync_all(State(state): State<Arc<DaemonState>>) -> Json<serde_json::Value> {
    let st = Arc::clone(&state);
    let restored = tokio::task::spawn_blocking(move || {
        let mut seen = std::collections::HashSet::new();
        restore_saved_devices_once(&st, &mut seen, true)
    })
    .await
    .unwrap_or(0);
    Json(serde_json::json!({ "status": "synced", "restored_devices": restored }))
}

async fn list_microphones() -> Json<serde_json::Value> {
    let os_mics = tokio::task::spawn_blocking(audio::list_os_microphones)
        .await
        .unwrap_or_default();
    Json(serde_json::json!({ "os_microphones": os_mics }))
}

async fn set_os_microphone(
    Json(body): Json<audio::OsMicPatch>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let updated = tokio::task::spawn_blocking(move || audio::apply_os_mic_patch(&body))
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?
        .map_err(ApiError::bad_request)?;
    Ok(Json(serde_json::json!({ "os_microphones": updated })))
}

async fn get_device_mic_dsp(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> Result<Json<MicDspState>, ApiError> {
    let mut session = state.open_session(&id)?;
    let dsp = session.mic_dsp_state().map_err(ApiError::from_hid)?;
    Ok(Json(dsp))
}

async fn set_device_mic_dsp(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(patch): Json<MicDspPatch>,
) -> Result<Json<MicDspState>, ApiError> {
    let mut session = state.open_session(&id)?;
    let updated = session.set_mic_dsp(&patch).map_err(ApiError::from_hid)?;
    let key = session.device().id.clone();
    update_saved_device_state(&key, |s| {
        let cur = s.mic_dsp.get_or_insert_with(MicDspPatch::default);
        if patch.muted.is_some() {
            cur.muted = patch.muted;
        }
        if patch.gain_db.is_some() {
            cur.gain_db = patch.gain_db;
        }
        if patch.headphone_volume_db.is_some() {
            cur.headphone_volume_db = patch.headphone_volume_db;
        }
        if patch.auto_level.is_some() {
            cur.auto_level = patch.auto_level;
        }
        if patch.hpf_hz.is_some() {
            cur.hpf_hz = patch.hpf_hz;
        }
        if patch.limiter.is_some() {
            cur.limiter = patch.limiter;
        }
        if patch.compressor.is_some() {
            cur.compressor = patch.compressor;
        }
        if patch.denoiser.is_some() {
            cur.denoiser = patch.denoiser;
        }
        if patch.popper_stopper.is_some() {
            cur.popper_stopper = patch.popper_stopper;
        }
        if patch.tone_pct.is_some() {
            cur.tone_pct = patch.tone_pct;
        }
        if patch.monitor_mic_pct.is_some() {
            cur.monitor_mic_pct = patch.monitor_mic_pct;
        }
        if patch.monitor_playback_pct.is_some() {
            cur.monitor_playback_pct = patch.monitor_playback_pct;
        }
        if patch.locked.is_some() {
            cur.locked = patch.locked;
        }
        if patch.led_behavior.is_some() {
            cur.led_behavior = patch.led_behavior;
        }
        if patch.led_brightness.is_some() {
            cur.led_brightness = patch.led_brightness;
        }
        if patch.led_live_theme.is_some() {
            cur.led_live_theme = patch.led_live_theme;
        }
        if patch.led_color.is_some() {
            cur.led_color.clone_from(&patch.led_color);
        }
    });
    Ok(Json(updated))
}

async fn export_config() -> Json<serde_json::Value> {
    let states = load_saved_device_states();
    let prefs = load_preferences();
    Json(serde_json::json!({
        "fang_version": env!("CARGO_PKG_VERSION"),
        "preferences": prefs,
        "devices": states,
    }))
}

#[derive(Deserialize)]
struct ImportConfigRequest {
    devices: std::collections::BTreeMap<String, SavedDeviceState>,
}

async fn import_config(
    State(state): State<Arc<DaemonState>>,
    Json(body): Json<ImportConfigRequest>,
) -> Json<serde_json::Value> {
    save_all_device_states(&body.devices);
    let st = Arc::clone(&state);
    let restored = tokio::task::spawn_blocking(move || {
        let mut seen = std::collections::HashSet::new();
        restore_saved_devices_once(&st, &mut seen, true)
    })
    .await
    .unwrap_or(0);
    Json(serde_json::json!({
        "status": "imported",
        "saved_devices": body.devices.len(),
        "restored_devices": restored,
    }))
}

async fn get_startup() -> Json<StartupResponse> {
    let prefs = load_preferences();
    Json(StartupResponse {
        prompt_seen: prefs.startup_prompt_seen,
        enabled: prefs.start_on_boot,
        supported: cfg!(any(target_os = "windows", target_os = "linux")),
    })
}

async fn set_startup(
    Json(body): Json<SetStartupRequest>,
) -> Result<Json<StartupResponse>, ApiError> {
    apply_os_autostart(body.enabled).map_err(ApiError::bad_request)?;
    let prefs = UserPreferences {
        startup_prompt_seen: true,
        start_on_boot: body.enabled,
    };
    save_preferences(&prefs)
        .map_err(|e| ApiError::bad_request(format!("failed to save preferences: {e}")))?;
    Ok(Json(StartupResponse {
        prompt_seen: true,
        enabled: body.enabled,
        supported: cfg!(any(target_os = "windows", target_os = "linux")),
    }))
}

async fn request_shutdown(State(state): State<Arc<DaemonState>>) -> Json<serde_json::Value> {
    info!("received handoff shutdown request from newer Fang instance");
    state.shutdown.notify_waiters();
    Json(serde_json::json!({ "status": "shutting_down" }))
}

async fn shutdown_signal(notify: Arc<tokio::sync::Notify>) {
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            info!("received Ctrl-C, stopping Fang daemon cleanly");
        }
        () = notify.notified() => {
            info!("stopping Fang daemon for newer instance handoff");
        }
    }
}

async fn index_html() -> Html<&'static str> {
    Html(CONTROL_PANEL_HTML)
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    name: &'static str,
    version: &'static str,
    transport: &'static str,
    catalog_devices: usize,
    watchdog: WatchdogStatus,
}

async fn health(State(state): State<Arc<DaemonState>>) -> Json<HealthResponse> {
    let watchdog = state.watchdog.lock().map(|g| g.clone()).unwrap_or_default();
    Json(HealthResponse {
        status: "ok",
        name: "Fang",
        version: env!("CARGO_PKG_VERSION"),
        transport: if state.virtual_mode {
            "virtual"
        } else {
            "hidapi"
        },
        catalog_devices: state.registry.len(),
        watchdog,
    })
}

async fn list_devices(
    State(state): State<Arc<DaemonState>>,
) -> Result<Json<Vec<DeviceSnapshot>>, ApiError> {
    let discovered = state
        .transport
        .enumerate(&state.registry)
        .map_err(ApiError::from_hid)?;
    let mut snapshots = Vec::with_capacity(discovered.len());
    for dev in discovered {
        if !fang_usb::supports_live_protocol(dev.spec.protocol) {
            snapshots.push(DeviceSnapshot::from_discovered(&dev));
            continue;
        }
        match state.transport.open(&dev) {
            Ok(handle) => {
                let mut session = DeviceSession::new(dev, handle);
                let snap = session.read_snapshot();
                state.record_packets(session.packet_trace());
                snapshots.push(snap);
            }
            Err(_) => {
                snapshots.push(DeviceSnapshot::from_discovered(&dev));
            }
        }
    }
    Ok(Json(snapshots))
}

#[derive(Deserialize)]
struct SetDpiRequest {
    x: u16,
    y: Option<u16>,
    #[serde(default)]
    persist: bool,
}

async fn set_dpi(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(body): Json<SetDpiRequest>,
) -> Result<Json<DeviceSnapshot>, ApiError> {
    let mut session = state.open_session(&id)?;
    let dpi = DpiValue::xy(body.x, body.y.unwrap_or(body.x));
    session
        .set_dpi(dpi, body.persist)
        .map_err(ApiError::from_hid)?;
    if !state.virtual_mode {
        update_saved_device_state(&id, |s| s.dpi = Some(dpi));
    }
    let snap = session.read_snapshot();
    state.record_packets(session.packet_trace());
    Ok(Json(snap))
}

async fn set_dpi_stages(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(stages): Json<DpiStages>,
) -> Result<Json<DeviceSnapshot>, ApiError> {
    let mut session = state.open_session(&id)?;
    session
        .set_dpi_stages(&stages)
        .map_err(ApiError::from_hid)?;
    let snap = session.read_snapshot();
    state.record_packets(session.packet_trace());
    Ok(Json(snap))
}

#[derive(Deserialize)]
struct SetPollingRequest {
    hz: u16,
}

async fn set_polling(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(body): Json<SetPollingRequest>,
) -> Result<Json<DeviceSnapshot>, ApiError> {
    let rate = PollingRate::from_hz(body.hz).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let mut session = state.open_session(&id)?;
    session.set_polling_rate(rate).map_err(ApiError::from_hid)?;
    if !state.virtual_mode {
        update_saved_device_state(&id, |s| s.polling_rate = Some(rate));
    }
    let snap = session.read_snapshot();
    state.record_packets(session.packet_trace());
    Ok(Json(snap))
}

#[derive(Deserialize)]
struct SetLightingRequest {
    effect: LightingEffect,
    #[serde(default)]
    persist: bool,
}

async fn set_lighting(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(body): Json<SetLightingRequest>,
) -> Result<Json<DeviceSnapshot>, ApiError> {
    let storage = if body.persist {
        Storage::VarStore
    } else {
        Storage::NoStore
    };
    let mut session = state.open_session(&id)?;
    session
        .set_effect(&body.effect, storage, None)
        .map_err(ApiError::from_hid)?;
    if !state.virtual_mode {
        let fx = body.effect.clone();
        update_saved_device_state(&id, |s| {
            s.effect = Some(fx);
            s.keyboard_theme = None;
            s.custom_gradient = None;
        });
    }
    let snap = session.read_snapshot();
    state.record_packets(session.packet_trace());
    Ok(Json(snap))
}

#[derive(Deserialize)]
struct SetBrightnessRequest {
    brightness: u8,
    #[serde(default)]
    persist: bool,
}

async fn set_brightness(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(body): Json<SetBrightnessRequest>,
) -> Result<Json<DeviceSnapshot>, ApiError> {
    let storage = if body.persist {
        Storage::VarStore
    } else {
        Storage::NoStore
    };
    let mut session = state.open_session(&id)?;
    session
        .set_brightness(body.brightness, storage, None)
        .map_err(ApiError::from_hid)?;
    if !state.virtual_mode {
        let br = body.brightness;
        update_saved_device_state(&id, |s| {
            s.brightness = Some(br);
        });
    }
    let snap = session.read_snapshot();
    state.record_packets(session.packet_trace());
    Ok(Json(snap))
}

#[derive(Deserialize)]
struct SetKeyboardThemeRequest {
    theme: String,
}

fn lerp_channel(a: u8, b: u8, num: usize, den: usize) -> u8 {
    if den == 0 {
        return a;
    }
    let af = i32::from(a);
    let bf = i32::from(b);
    let num_i = i32::try_from(num).unwrap_or(0);
    let den_i = i32::try_from(den).unwrap_or(1).max(1);
    u8::try_from((af + ((bf - af) * num_i) / den_i).clamp(0, 255)).unwrap_or(a)
}

fn lerp_rgb(a: Rgb, b: Rgb, num: usize, den: usize) -> Rgb {
    Rgb::new(
        lerp_channel(a.r, b.r, num, den),
        lerp_channel(a.g, b.g, num, den),
        lerp_channel(a.b, b.b, num, den),
    )
}

fn lerp_tri(a: Rgb, b: Rgb, c: Rgb, num: usize, den: usize) -> Rgb {
    if den == 0 {
        return a;
    }
    let half = den / 2;
    if num <= half {
        lerp_rgb(a, b, num, half.max(1))
    } else {
        lerp_rgb(b, c, num - half, (den - half).max(1))
    }
}

#[allow(clippy::too_many_lines)]
fn render_keyboard_theme(theme: &str, rows: usize, cols: usize) -> Option<Vec<Vec<Rgb>>> {
    let rows = rows.clamp(1, 8);
    let cols = cols.clamp(1, 24);
    let max_r = rows.saturating_sub(1).max(1);
    let max_c = cols.saturating_sub(1).max(1);
    let mut grid = vec![vec![Rgb::new(0, 0, 0); cols]; rows];

    match theme {
        "cyberpunk-split" => {
            for row in &mut grid {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = lerp_tri(
                        Rgb::new(255, 0, 128),
                        Rgb::new(140, 40, 255),
                        Rgb::new(0, 235, 255),
                        c,
                        max_c,
                    );
                }
            }
        }
        "miami-sunset" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    let top = lerp_rgb(Rgb::new(255, 30, 150), Rgb::new(255, 130, 30), c, max_c);
                    let bot = lerp_rgb(Rgb::new(0, 230, 220), Rgb::new(255, 200, 50), c, max_c);
                    *cell = lerp_rgb(top, bot, r, max_r);
                }
            }
        }
        "aurora-borealis" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = lerp_tri(
                        Rgb::new(35, 20, 160),
                        Rgb::new(0, 255, 130),
                        Rgb::new(0, 195, 255),
                        c + r,
                        max_c + max_r,
                    );
                }
            }
        }
        "synthwave-horizon" => {
            for (r, row) in grid.iter_mut().enumerate() {
                let row_color = lerp_tri(
                    Rgb::new(130, 20, 255),
                    Rgb::new(255, 20, 120),
                    Rgb::new(255, 185, 20),
                    r,
                    max_r,
                );
                row.fill(row_color);
            }
        }
        "wasd-tactical" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = Rgb::new(16, 28, 42);
                    if r == 0 && (c == 1 || (3..=6).contains(&c)) {
                        *cell = Rgb::new(255, 170, 0);
                    }
                    if (r == 2 && c == 3) || (r == 3 && (2..=4).contains(&c)) {
                        *cell = Rgb::new(0, 255, 95);
                    }
                    if (r == 4 && c == 16) || (r == 5 && (15..=17).contains(&c)) {
                        *cell = Rgb::new(0, 220, 255);
                    }
                }
            }
        }
        "fps-redline" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = Rgb::new(12, 16, 36);
                    if (r == 1 && (2..=6).contains(&c))
                        || (r == 2 && c == 3)
                        || (r == 3 && (2..=4).contains(&c))
                        || (r == 4 && c <= 2)
                        || (r == 5 && (c <= 2 || (5..=9).contains(&c)))
                    {
                        *cell = Rgb::new(255, 24, 48);
                    }
                }
            }
        }
        "vaporwave-pastel" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = lerp_tri(
                        Rgb::new(180, 130, 255),
                        Rgb::new(255, 120, 200),
                        Rgb::new(110, 255, 235),
                        c + r,
                        max_c + max_r,
                    );
                }
            }
        }
        "molten-magma" => {
            let mid_c = cols / 2;
            let mid_r = rows / 2;
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    let dist = c.abs_diff(mid_c) + r.abs_diff(mid_r) * 2;
                    let max_d = mid_c + mid_r * 2;
                    *cell = lerp_tri(
                        Rgb::new(255, 235, 120),
                        Rgb::new(255, 65, 0),
                        Rgb::new(80, 8, 8),
                        dist.min(max_d),
                        max_d.max(1),
                    );
                }
            }
        }
        "matrix-rain" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    let phase = (c * 5 + r * 3) % 7;
                    *cell = match phase {
                        0 => Rgb::new(150, 255, 175),
                        1 | 2 => Rgb::new(0, 255, 70),
                        3 | 4 => Rgb::new(0, 130, 35),
                        _ => Rgb::new(0, 40, 12),
                    };
                }
            }
        }
        "arctic-frost" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = lerp_tri(
                        Rgb::new(15, 75, 255),
                        Rgb::new(75, 210, 255),
                        Rgb::new(235, 250, 255),
                        c + r,
                        max_c + max_r,
                    );
                }
            }
        }
        "bioluminescent-reef" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = lerp_tri(
                        Rgb::new(0, 35, 110),
                        Rgb::new(0, 245, 200),
                        Rgb::new(255, 70, 115),
                        c,
                        max_c,
                    );
                    if r == 0 && c % 4 == 0 {
                        *cell = Rgb::new(255, 110, 140);
                    }
                }
            }
        }
        "golden-hour" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = lerp_tri(
                        Rgb::new(255, 195, 45),
                        Rgb::new(255, 110, 35),
                        Rgb::new(190, 45, 95),
                        c + r * 2,
                        max_c + max_r * 2,
                    );
                }
            }
        }
        "sakura-night" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = if (r + c * 2) % 5 == 0 {
                        Rgb::new(255, 155, 200)
                    } else if (r * 3 + c) % 7 == 0 {
                        Rgb::new(255, 230, 240)
                    } else {
                        Rgb::new(35, 20, 85)
                    };
                }
            }
        }
        "hacker-terminal" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = if c < cols / 2 {
                        Rgb::new(0, 220, 75)
                    } else {
                        Rgb::new(255, 175, 0)
                    };
                    if (r == 0 && c == 1) || (r == 3 && c == 13) {
                        *cell = Rgb::new(255, 255, 255);
                    }
                }
            }
        }
        "plasma-storm" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = lerp_tri(
                        Rgb::new(115, 0, 255),
                        Rgb::new(0, 210, 255),
                        Rgb::new(255, 0, 180),
                        (c * 2 + r * 3) % (max_c * 2 + 1),
                        max_c * 2,
                    );
                }
            }
        }
        "solar-eclipse" => {
            for (r, row) in grid.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    let is_edge = r == 0 || r == rows - 1 || c == 0 || c == cols - 1;
                    *cell = if is_edge {
                        Rgb::new(255, 165, 15)
                    } else if r == 1 || r == rows - 2 || c == 1 || c == cols - 2 {
                        Rgb::new(160, 55, 5)
                    } else {
                        Rgb::new(14, 10, 26)
                    };
                }
            }
        }
        _ => return None,
    }
    Some(grid)
}

async fn set_keyboard_theme(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(body): Json<SetKeyboardThemeRequest>,
) -> Result<Json<DeviceSnapshot>, ApiError> {
    let mut session = state.open_session(&id)?;
    let rows = usize::from(session.spec().capabilities.matrix_rows.max(6));
    let cols = usize::from(session.spec().capabilities.matrix_cols.max(22));
    let grid = render_keyboard_theme(&body.theme, rows, cols).ok_or_else(|| {
        ApiError::bad_request(format!("unknown keyboard matrix theme '{}'", body.theme))
    })?;
    session
        .set_custom_matrix_frame(&grid)
        .map_err(ApiError::from_hid)?;
    if !state.virtual_mode {
        let theme_name = body.theme.clone();
        update_saved_device_state(&id, |s| {
            s.keyboard_theme = Some(theme_name);
            s.custom_gradient = None;
            s.effect = None;
        });
    }
    let snap = session.read_snapshot();
    state.record_packets(session.packet_trace());
    Ok(Json(snap))
}

async fn set_custom_gradient(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(body): Json<CustomGradientConfig>,
) -> Result<Json<DeviceSnapshot>, ApiError> {
    let mut session = state.open_session(&id)?;
    let rows = usize::from(session.spec().capabilities.matrix_rows.max(6));
    let cols = usize::from(session.spec().capabilities.matrix_cols.max(22));
    let grid = render_custom_gradient(&body, rows, cols);
    session
        .set_custom_matrix_frame(&grid)
        .map_err(ApiError::from_hid)?;
    if !state.virtual_mode {
        let saved_gradient = body.clone();
        update_saved_device_state(&id, |s| {
            s.custom_gradient = Some(saved_gradient);
            s.keyboard_theme = None;
            s.effect = None;
        });
    }
    let snap = session.read_snapshot();
    state.record_packets(session.packet_trace());
    Ok(Json(snap))
}

#[derive(Deserialize)]
struct SetScrollRequest {
    mode: Option<ScrollMode>,
    acceleration: Option<bool>,
    smart_reel: Option<bool>,
}

async fn set_scroll(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(body): Json<SetScrollRequest>,
) -> Result<Json<DeviceSnapshot>, ApiError> {
    let mut session = state.open_session(&id)?;
    if let Some(mode) = body.mode {
        session.set_scroll_mode(mode).map_err(ApiError::from_hid)?;
    }
    if let Some(accel) = body.acceleration {
        session
            .set_scroll_acceleration(accel)
            .map_err(ApiError::from_hid)?;
    }
    if let Some(smart) = body.smart_reel {
        session.set_smart_reel(smart).map_err(ApiError::from_hid)?;
    }
    if !state.virtual_mode {
        update_saved_device_state(&id, |s| {
            if let Some(mode) = body.mode {
                s.scroll_mode = Some(mode);
            }
            if let Some(accel) = body.acceleration {
                s.scroll_acceleration = Some(accel);
            }
            if let Some(smart) = body.smart_reel {
                s.smart_reel = Some(smart);
            }
        });
    }
    let snap = session.read_snapshot();
    state.record_packets(session.packet_trace());
    Ok(Json(snap))
}

#[derive(Deserialize)]
struct SetPowerRequest {
    idle_seconds: Option<u16>,
    low_battery_percent: Option<u8>,
}

async fn set_power(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(body): Json<SetPowerRequest>,
) -> Result<Json<DeviceSnapshot>, ApiError> {
    let mut session = state.open_session(&id)?;
    if let Some(secs) = body.idle_seconds {
        session.set_idle_time(secs).map_err(ApiError::from_hid)?;
    }
    if let Some(pct) = body.low_battery_percent {
        session
            .set_low_battery_percent(pct)
            .map_err(ApiError::from_hid)?;
    }
    if !state.virtual_mode {
        update_saved_device_state(&id, |s| {
            if let Some(secs) = body.idle_seconds {
                s.idle_seconds = Some(secs);
            }
            if let Some(pct) = body.low_battery_percent {
                s.low_battery_percent = Some(pct);
            }
        });
    }
    let snap = session.read_snapshot();
    state.record_packets(session.packet_trace());
    Ok(Json(snap))
}

#[derive(Deserialize)]
struct SetModeRequest {
    mode: DeviceMode,
}

async fn set_mode(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(body): Json<SetModeRequest>,
) -> Result<Json<DeviceSnapshot>, ApiError> {
    let mut session = state.open_session(&id)?;
    session
        .set_device_mode(body.mode)
        .map_err(ApiError::from_hid)?;
    let snap = session.read_snapshot();
    state.record_packets(session.packet_trace());
    Ok(Json(snap))
}

async fn list_profiles(
    State(state): State<Arc<DaemonState>>,
) -> Result<Json<Vec<Profile>>, ApiError> {
    state
        .profiles
        .list()
        .map(Json)
        .map_err(ApiError::from_profile)
}

async fn apply_profile(
    State(state): State<Arc<DaemonState>>,
    Path(name): Path<String>,
) -> Result<Json<ProfileApplyReport>, ApiError> {
    let profile = state.profiles.get(&name).map_err(ApiError::from_profile)?;
    let report = apply_profile_all(state.transport.as_ref(), &state.registry, &profile, false)
        .map_err(ApiError::from_profile)?;
    Ok(Json(report))
}

async fn list_packets(State(state): State<Arc<DaemonState>>) -> Json<Vec<PacketTraceEntry>> {
    let entries = state
        .packets
        .lock()
        .map(|g| g.iter().rev().take(40).cloned().collect())
        .unwrap_or_default();
    Json(entries)
}

#[derive(Deserialize)]
struct CatalogQuery {
    #[serde(default)]
    q: String,
}

async fn search_catalog(
    State(state): State<Arc<DaemonState>>,
    Query(query): Query<CatalogQuery>,
) -> Json<Vec<DeviceSpec>> {
    let items = state
        .registry
        .search(&query.q)
        .into_iter()
        .cloned()
        .collect();
    Json(items)
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::Request;
    use fang_usb::VirtualTransport;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use super::*;

    fn test_router() -> Router {
        let registry = DeviceRegistry::builtin();
        let transport = Arc::new(VirtualTransport::demo_desk(&registry));
        let dir = tempfile::tempdir().expect("tempdir");
        let profiles = ProfileStore::new(dir.keep());
        let state = Arc::new(DaemonState::new(registry, transport, profiles, true));
        build_router(state)
    }

    #[tokio::test]
    async fn health_and_device_endpoints_respond_cleanly() {
        let app = test_router();

        let resp = app
            .clone()
            .oneshot(Request::get("/api/v1/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("\"status\":\"ok\""));

        let resp = app
            .clone()
            .oneshot(Request::get("/api/v1/devices").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let devices: Vec<DeviceSnapshot> = serde_json::from_slice(&body).unwrap();
        assert_eq!(devices.len(), 4);

        // Update DPI via POST API
        let resp = app
            .clone()
            .oneshot(
                Request::post("/api/v1/devices/viper-v3-pro-wireless/dpi")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"x":2400,"y":2400}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let updated: DeviceSnapshot = serde_json::from_slice(&body).unwrap();
        assert_eq!(updated.dpi, Some(DpiValue::symmetric(2400)));
    }

    #[tokio::test]
    async fn cross_site_writes_are_rejected() {
        let app = test_router();
        let resp = app
            .oneshot(
                Request::post("/api/v1/profiles/esports-8k/apply")
                    .header("sec-fetch-site", "cross-site")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }
}
