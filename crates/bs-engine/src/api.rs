use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use bs_protocol::{DecorativeLightConfig, GearLightConfig, RgbEffectConfig};
use bs_telemetry::{HardwareSpecs, RunningProcess};
use bs_transport::{DiscoveredCooler, DriverDescriptor, StopResult};
use serde::Deserialize;
use serde_json::{json, Value};
use tower_http::cors::{Any, CorsLayer};
use tracing::info;

use crate::config::AppConfig;
use crate::rules::{RuleEvaluationResult, SimulationInput};
use crate::runtime::{
    EngineHandle, EngineStatus, LcdLayoutRequest, LcdWallpaperRequest, OverrideRequest,
};
use crate::thermal_history::ThermalHistoryResponse;

pub fn build_router(handle: EngineHandle) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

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
        .layer(cors)
        .with_state(handle)
}

pub async fn serve_local_api(handle: EngineHandle, port: u16) -> Result<(), std::io::Error> {
    let app = build_router(handle);
    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    info!(%addr, "SharkBox RS local HTTP API listening");
    axum::serve(listener, app).await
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
