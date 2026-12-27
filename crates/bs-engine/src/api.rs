use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Query, Request, State};
use axum::http::{header, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use bs_protocol::{DecorativeLightConfig, GearLightConfig, RgbEffectConfig};
use bs_telemetry::{HardwareSpecs, RunningProcess};
use bs_transport::{DiscoveredCooler, DriverDescriptor, StopResult};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::Notify;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tracing::info;

use crate::config::AppConfig;
use crate::rules::{RuleEvaluationResult, SimulationInput};
use crate::runtime::{
    EngineHandle, EngineStatus, LcdLayoutRequest, LcdWallpaperRequest, OverrideRequest,
};
use crate::thermal_history::ThermalHistoryResponse;

const ALLOWED_LOCAL_ORIGINS: &[&str] = &[
    "http://localhost:5173",
    "http://127.0.0.1:5173",
    "http://localhost:4173",
    "http://127.0.0.1:4173",
    "http://tauri.localhost",
    "https://tauri.localhost",
    "tauri://localhost",
];

fn is_allowed_local_origin(origin: &str) -> bool {
    ALLOWED_LOCAL_ORIGINS
        .iter()
        .any(|allowed| origin.eq_ignore_ascii_case(allowed))
}

async fn reject_cross_origin(req: Request, next: Next) -> Response {
    if let Some(origin) = req.headers().get(header::ORIGIN) {
        let allowed = origin
            .to_str()
            .map(is_allowed_local_origin)
            .unwrap_or(false);
        if !allowed {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "cross-origin request blocked" })),
            )
                .into_response();
        }
    }
    if let Some(site) = req.headers().get("sec-fetch-site") {
        if site
            .to_str()
            .map(|v| v.eq_ignore_ascii_case("cross-site"))
            .unwrap_or(false)
        {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "cross-site request blocked" })),
            )
                .into_response();
        }
    }
    next.run(req).await
}

pub fn build_router(handle: EngineHandle) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin, _| {
            origin
                .to_str()
                .map(is_allowed_local_origin)
                .unwrap_or(false)
        }))
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::OPTIONS])
        .allow_headers([header::CONTENT_TYPE, header::ACCEPT]);

    Router::new()
        .route("/api/status", get(get_status))
        .route("/api/specs", get(get_specs))
        .route("/api/config", get(get_config).put(put_config))
        .route("/api/processes", get(get_processes))
        .route("/api/game-dirs", get(get_game_dirs))
        .route("/api/simulate", post(post_simulate))
        .route("/api/override", post(post_override))
        .route("/api/device/reconnect", post(post_reconnect))
        .route("/api/drivers", get(get_drivers))
        .route("/api/devices/discover", get(get_discover_devices))
        .route("/api/devices/connect", post(post_connect_device))
        .route("/api/device/sync-gears", post(post_sync_gears))
        .route("/api/device/rgb", post(post_rgb))
        .route("/api/device/decorative-light", post(post_decorative_light))
        .route("/api/device/gear-light", post(post_gear_light))
        .route("/api/device/lcd", post(post_lcd))
        .route("/api/device/lcd-layout", post(post_lcd_layout))
        .route("/api/device/lcd-wallpaper", post(post_lcd_wallpaper))
        .route("/api/update/check", get(get_update_check))
        .route("/api/diagnostics", get(get_diagnostics))
        .route("/api/thermal/history", get(get_thermal_history))
        .route("/api/thermal/session/toggle", post(post_toggle_session))
        .route("/api/thermal/sessions/clear", post(post_clear_sessions))
        .route("/api/window/show", post(post_window_show))
        .route("/api/conflicts/stop", post(post_stop_conflicts))
        .layer(middleware::from_fn(reject_cross_origin))
        .layer(cors)
        .with_state(handle)
}

pub async fn serve_local_api_with_shutdown(
    handle: EngineHandle,
    port: u16,
    shutdown: Arc<Notify>,
) -> Result<(), std::io::Error> {
    let app = build_router(handle);
    let addr = format!("127.0.0.1:{port}");
    let mut last_err = None;
    let mut listener = None;
    for attempt in 0..25 {
        match tokio::net::TcpListener::bind(&addr).await {
            Ok(l) => {
                listener = Some(l);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && attempt < 24 => {
                last_err = Some(e);
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(e) => return Err(e),
        }
    }
    let listener = listener.ok_or_else(|| {
        last_err.unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::AddrInUse, addr.clone()))
    })?;
    info!(%addr, "SharkBox RS local HTTP API listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown.notified().await;
        })
        .await
}

pub async fn serve_local_api(handle: EngineHandle, port: u16) -> Result<(), std::io::Error> {
    serve_local_api_with_shutdown(handle, port, Arc::new(Notify::new())).await
}

async fn get_status(State(h): State<EngineHandle>) -> Json<EngineStatus> {
    Json(h.status().await)
}

async fn get_specs(State(h): State<EngineHandle>) -> Json<Option<HardwareSpecs>> {
    Json(h.hardware_specs().await)
}

async fn get_config(State(h): State<EngineHandle>) -> Json<AppConfig> {
    Json(h.get_config().await)
}

async fn put_config(
    State(h): State<EngineHandle>,
    Json(cfg): Json<AppConfig>,
) -> Result<Json<AppConfig>, (StatusCode, Json<Value>)> {
    h.update_config(cfg)
        .await
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))
}

async fn get_processes(State(h): State<EngineHandle>) -> Json<Vec<RunningProcess>> {
    Json(h.list_processes().await)
}

async fn get_game_dirs(State(h): State<EngineHandle>) -> Json<Vec<String>> {
    Json(h.detected_game_dirs())
}

async fn post_simulate(
    State(h): State<EngineHandle>,
    Json(sim): Json<SimulationInput>,
) -> Json<RuleEvaluationResult> {
    Json(h.simulate(sim).await)
}

async fn post_override(
    State(h): State<EngineHandle>,
    Json(req): Json<OverrideRequest>,
) -> Json<Value> {
    h.apply_override(req).await;
    Json(json!({ "ok": true }))
}

async fn post_reconnect(
    State(h): State<EngineHandle>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    h.try_connect()
        .await
        .map(|s| Json(json!({ "ok": true, "device": s })))
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))))
}

async fn get_drivers(State(h): State<EngineHandle>) -> Json<Vec<DriverDescriptor>> {
    Json(h.list_drivers())
}

#[derive(Deserialize)]
struct DiscoverQuery {
    scan_secs: Option<u64>,
}

async fn get_discover_devices(
    State(h): State<EngineHandle>,
    Query(q): Query<DiscoverQuery>,
) -> Json<Vec<DiscoveredCooler>> {
    Json(h.discover_coolers(q.scan_secs.unwrap_or(4)).await)
}

#[derive(Deserialize)]
struct ConnectDeviceReq {
    device_id: String,
    save_preference: Option<bool>,
}

async fn post_connect_device(
    State(h): State<EngineHandle>,
    Json(req): Json<ConnectDeviceReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    h.connect_device(req.device_id, req.save_preference.unwrap_or(true))
        .await
        .map(|s| Json(json!({ "ok": true, "device": s })))
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))))
}

async fn post_sync_gears(
    State(h): State<EngineHandle>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    h.sync_device_gears()
        .await
        .map(|gears| Json(json!({ "ok": true, "gears": gears })))
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))))
}

async fn post_stop_conflicts(State(h): State<EngineHandle>) -> Json<Vec<StopResult>> {
    Json(h.stop_conflicts().await)
}

#[derive(Deserialize)]
struct RgbDirectReq {
    switch: Option<bool>,
    effect: Option<RgbEffectConfig>,
}

async fn post_rgb(
    State(h): State<EngineHandle>,
    Json(req): Json<RgbDirectReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    h.set_rgb_direct(req.switch, req.effect)
        .await
        .map(|()| Json(json!({ "ok": true })))
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))))
}

async fn post_decorative_light(
    State(h): State<EngineHandle>,
    Json(cfg): Json<DecorativeLightConfig>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    h.set_decorative_light_direct(cfg)
        .await
        .map(|()| Json(json!({ "ok": true })))
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))))
}

async fn post_gear_light(
    State(h): State<EngineHandle>,
    Json(cfg): Json<GearLightConfig>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    h.set_gear_light_direct(cfg)
        .await
        .map(|()| Json(json!({ "ok": true })))
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))))
}

#[derive(Deserialize)]
struct LcdDirectReq {
    on: bool,
}

async fn post_lcd(
    State(h): State<EngineHandle>,
    Json(req): Json<LcdDirectReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    h.set_lcd_direct(req.on)
        .await
        .map(|()| Json(json!({ "ok": true })))
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))))
}

async fn post_lcd_layout(
    State(h): State<EngineHandle>,
    Json(req): Json<LcdLayoutRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    h.apply_lcd_layout(req)
        .await
        .map(|()| Json(json!({ "ok": true })))
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": e }))))
}

async fn post_lcd_wallpaper(
    State(h): State<EngineHandle>,
    Json(req): Json<LcdWallpaperRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    h.start_lcd_wallpaper_upload(req)
        .await
        .map(|total| Json(json!({ "ok": true, "total_frames": total })))
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))
}

async fn get_update_check(
    State(h): State<EngineHandle>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    h.check_for_updates()
        .await
        .map(|res| Json(json!(res)))
        .map_err(|e| (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))))
}

async fn get_diagnostics(State(h): State<EngineHandle>) -> Json<Value> {
    Json(h.diagnostics_report().await)
}

#[derive(Deserialize)]
struct ThermalHistoryQuery {
    minutes: Option<u32>,
}

async fn get_thermal_history(
    State(h): State<EngineHandle>,
    Query(q): Query<ThermalHistoryQuery>,
) -> Json<ThermalHistoryResponse> {
    Json(h.thermal_history(q.minutes.unwrap_or(30)).await)
}

#[derive(Deserialize, Default)]
struct ToggleSessionReq {
    label: Option<String>,
}

async fn post_toggle_session(
    State(h): State<EngineHandle>,
    body: Option<Json<ToggleSessionReq>>,
) -> Json<ThermalHistoryResponse> {
    let label = body.and_then(|j| j.0.label);
    Json(h.toggle_manual_session(label).await)
}

async fn post_clear_sessions(State(h): State<EngineHandle>) -> Json<Value> {
    h.clear_thermal_sessions().await;
    Json(json!({ "ok": true }))
}

async fn post_window_show(State(h): State<EngineHandle>) -> Json<Value> {
    h.request_show_window();
    Json(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    async fn send_raw_http(addr: std::net::SocketAddr, request: &str) -> String {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut buf = String::new();
        stream.read_to_string(&mut buf).await.unwrap();
        buf
    }

    #[tokio::test]
    async fn cors_and_cross_origin_protection() {
        let tmp_cfg = std::env::temp_dir().join(format!(
            "sb-api-test-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let engine = EngineHandle::new(tmp_cfg.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let shutdown = Arc::new(Notify::new());
        let sd_clone = Arc::clone(&shutdown);
        let server = tokio::spawn(async move {
            axum::serve(listener, build_router(engine))
                .with_graceful_shutdown(async move {
                    sd_clone.notified().await;
                })
                .await
                .unwrap();
        });

        // 1. No Origin header (CLI / curl / secondary launch) -> 200 OK
        let r1 = send_raw_http(
            addr,
            "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(r1.starts_with("HTTP/1.1 200"), "unexpected response: {r1}");

        // 2. Allowed localhost dev origin -> 200 OK + matching ACAO header
        let r2 = send_raw_http(
            addr,
            "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://localhost:5173\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(r2.starts_with("HTTP/1.1 200"), "unexpected response: {r2}");
        assert!(
            r2.to_ascii_lowercase()
                .contains("access-control-allow-origin: http://localhost:5173"),
            "missing ACAO header: {r2}"
        );

        // 3. Untrusted origin GET & POST -> 403 Forbidden
        let r3 = send_raw_http(
            addr,
            "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.example\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(r3.starts_with("HTTP/1.1 403"), "unexpected response: {r3}");

        let r4 = send_raw_http(
            addr,
            "POST /api/conflicts/stop HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.example\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(r4.starts_with("HTTP/1.1 403"), "unexpected response: {r4}");

        // 4. Sec-Fetch-Site: cross-site without Origin -> 403 Forbidden
        let r5 = send_raw_http(
            addr,
            "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nSec-Fetch-Site: cross-site\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(r5.starts_with("HTTP/1.1 403"), "unexpected response: {r5}");

        shutdown.notify_waiters();
        let _ = server.await;
        let _ = std::fs::remove_file(tmp_cfg);
    }
}
