//! Embedded single-file Fang Control Panel UI and Axum local daemon server.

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
use fang_usb::{DeviceSession, DeviceSnapshot, HidTransport, PacketTraceEntry};
use fang_wire::{
    DeviceMode, DpiStages, DpiValue, LightingEffect, PollingRate, ScrollMode, Storage,
};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tower_http::trace::TraceLayer;
use tracing::info;

const CONTROL_PANEL_HTML: &str = include_str!("../assets/index.html");
const MAX_GLOBAL_PACKETS: usize = 120;

/// Default local daemon port (chosen outside common 3000/5173/8080 ranges).
pub const DEFAULT_PORT: u16 = 41937;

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
        .route("/api/v1/devices/{id}/brightness", post(set_brightness))
        .route("/api/v1/devices/{id}/scroll", post(set_scroll))
        .route("/api/v1/devices/{id}/power", post(set_power))
        .route("/api/v1/devices/{id}/mode", post(set_mode))
        .route("/api/v1/profiles", get(list_profiles))
        .route("/api/v1/profiles/{name}/apply", post(apply_profile))
        .route("/api/v1/packets", get(list_packets))
        .route("/api/v1/catalog", get(search_catalog))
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
}

async fn health(State(state): State<Arc<DaemonState>>) -> Json<HealthResponse> {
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
        if dev.spec.protocol != fang_hw::VendorProtocol::Razer90Byte {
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
