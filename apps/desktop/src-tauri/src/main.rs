#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bs_engine::{
    serve_local_api, AppConfig, CoolingAction, EngineHandle, EngineStatus, LcdLayoutRequest,
    LcdWallpaperRequest, OverrideRequest, ProfileAction, RuleEvaluationResult, SimulationInput,
    UpdateCheckResult,
};
use bs_protocol::{DecorativeLightConfig, GearLightConfig, RgbEffectConfig};
use bs_telemetry::{HardwareSpecs, RunningProcess};
use bs_transport::StopResult;
use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, State, WindowEvent};
use tracing::{info, warn};

#[derive(Serialize)]
struct OkResponse {
    ok: bool,
}

#[tauri::command]
async fn get_status(engine: State<'_, EngineHandle>) -> Result<EngineStatus, String> {
    Ok(engine.status().await)
}

#[tauri::command]
async fn get_specs(engine: State<'_, EngineHandle>) -> Result<Option<HardwareSpecs>, String> {
    Ok(engine.hardware_specs().await)
}

#[tauri::command]
async fn get_config(engine: State<'_, EngineHandle>) -> Result<AppConfig, String> {
    Ok(engine.get_config().await)
}

#[tauri::command]
async fn save_config(
    engine: State<'_, EngineHandle>,
    config: AppConfig,
) -> Result<AppConfig, String> {
    engine.update_config(config).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_processes(engine: State<'_, EngineHandle>) -> Result<Vec<RunningProcess>, String> {
    Ok(engine.list_processes().await)
}

#[tauri::command]
async fn get_game_dirs(engine: State<'_, EngineHandle>) -> Result<Vec<String>, String> {
    Ok(engine.detected_game_dirs())
}

#[tauri::command]
async fn simulate_rules(
    engine: State<'_, EngineHandle>,
    sim: SimulationInput,
) -> Result<RuleEvaluationResult, String> {
    Ok(engine.simulate(sim).await)
}

#[tauri::command]
async fn apply_override(
    engine: State<'_, EngineHandle>,
    req: OverrideRequest,
) -> Result<OkResponse, String> {
    engine.apply_override(req).await;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn reconnect_device(engine: State<'_, EngineHandle>) -> Result<OkResponse, String> {
    engine.try_connect().await?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn stop_conflicts(engine: State<'_, EngineHandle>) -> Result<Vec<StopResult>, String> {
    Ok(engine.stop_conflicts().await)
}

#[tauri::command]
async fn set_rgb_direct(
    engine: State<'_, EngineHandle>,
    switch: Option<bool>,
    effect: Option<RgbEffectConfig>,
) -> Result<OkResponse, String> {
    engine.set_rgb_direct(switch, effect).await?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn set_decorative_light(
    engine: State<'_, EngineHandle>,
    config: DecorativeLightConfig,
) -> Result<OkResponse, String> {
    engine.set_decorative_light_direct(config).await?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn set_gear_light(
    engine: State<'_, EngineHandle>,
    config: GearLightConfig,
) -> Result<OkResponse, String> {
    engine.set_gear_light_direct(config).await?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn set_lcd_direct(
    engine: State<'_, EngineHandle>,
    on: bool,
) -> Result<OkResponse, String> {
    engine.set_lcd_direct(on).await?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn apply_lcd_layout(
    engine: State<'_, EngineHandle>,
    req: LcdLayoutRequest,
) -> Result<OkResponse, String> {
    engine.apply_lcd_layout(req).await?;
    Ok(OkResponse { ok: true })
}

#[derive(Serialize)]
struct WallpaperUploadStartResp {
    ok: bool,
    total_frames: usize,
}

#[tauri::command]
async fn upload_lcd_wallpaper(
    engine: State<'_, EngineHandle>,
    req: LcdWallpaperRequest,
) -> Result<WallpaperUploadStartResp, String> {
    let total_frames = engine.start_lcd_wallpaper_upload(req).await?;
    Ok(WallpaperUploadStartResp {
        ok: true,
        total_frames,
    })
}

#[tauri::command]
async fn check_for_updates(engine: State<'_, EngineHandle>) -> Result<UpdateCheckResult, String> {
    engine.check_for_updates().await
}

#[tauri::command]
fn open_external_url(url: String) -> Result<OkResponse, String> {
    if !url.starts_with("https://") {
        return Err("only https:// URLs are allowed".into());
    }
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(OkResponse { ok: true })
}

#[tauri::command]
async fn restart_as_admin(
    app: tauri::AppHandle,
    engine: State<'_, EngineHandle>,
) -> Result<OkResponse, String> {
    tokio::task::spawn_blocking(bs_engine::relaunch_as_admin)
        .await
        .map_err(|e| e.to_string())??;
    engine.disconnect_device().await;
    let app_exit = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        app_exit.exit(0);
    });
    Ok(OkResponse { ok: true })
}

fn quick_gear_override(handle: &EngineHandle, gear: Option<u8>) {
    let h = handle.clone();
    tauri::async_runtime::spawn(async move {
        match gear {
            None => {
                h.apply_override(OverrideRequest {
                    clear: Some(true),
                    action: None,
                    mode: None,
                    minutes: None,
                })
                .await;
            }
            Some(g) => {
                h.apply_override(OverrideRequest {
                    clear: Some(false),
                    action: Some(ProfileAction {
                        cooling: Some(CoolingAction::Gear(g)),
                        ..Default::default()
                    }),
                    mode: Some("until_rule_change".into()),
                    minutes: None,
                })
                .await;
            }
        }
    });
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let engine = EngineHandle::new(AppConfig::default_path());
    let engine_bg = engine.clone();
    let engine_api = engine.clone();
    let engine_tray = engine.clone();
    let engine_close = engine.clone();

    tauri::Builder::default()
        .manage(engine)
        .setup(move |app| {
            // Spawn background engine + local HTTP API
            tauri::async_runtime::spawn(async move {
                let port = engine_api.get_config().await.general.api_port;
                let _bg = engine_bg.spawn_background();
                if let Err(e) = serve_local_api(engine_api, port).await {
                    warn!("local HTTP API exited: {e}");
                }
            });

            // System tray menu
            let show_i = MenuItem::with_id(app, "show", "显示主界面", true, None::<&str>)?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let auto_i = MenuItem::with_id(app, "auto", "自动规则模式", true, None::<&str>)?;
            let g1_i = MenuItem::with_id(app, "gear1", "1档 低噪 (1200 RPM)", true, None::<&str>)?;
            let g2_i = MenuItem::with_id(app, "gear2", "2档 平衡 (2134 RPM)", true, None::<&str>)?;
            let g3_i = MenuItem::with_id(app, "gear3", "3档 强效 (3067 RPM)", true, None::<&str>)?;
            let g4_i = MenuItem::with_id(app, "gear4", "4档 超频 (3534 RPM)", true, None::<&str>)?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let quit_i = MenuItem::with_id(app, "quit", "退出 SharkBox RS", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[&show_i, &sep1, &auto_i, &g1_i, &g2_i, &g3_i, &g4_i, &sep2, &quit_i],
            )?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("SharkBox RS — Black Shark Cooler")
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "auto" => quick_gear_override(&engine_tray, None),
                    "gear1" => quick_gear_override(&engine_tray, Some(1)),
                    "gear2" => quick_gear_override(&engine_tray, Some(2)),
                    "gear3" => quick_gear_override(&engine_tray, Some(3)),
                    "gear4" => quick_gear_override(&engine_tray, Some(4)),
                    "quit" => {
                        info!("quitting SharkBox RS via tray menu");
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            tray_builder.build(app)?;
            Ok(())
        })
        .on_window_event(move |window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let close_to_tray = tauri::async_runtime::block_on(async {
                    engine_close.get_config().await.general.close_to_tray
                });
                if close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            get_specs,
            get_config,
            save_config,
            list_processes,
            get_game_dirs,
            simulate_rules,
            apply_override,
            reconnect_device,
            stop_conflicts,
            set_rgb_direct,
            set_decorative_light,
            set_gear_light,
            set_lcd_direct,
            apply_lcd_layout,
            upload_lcd_wallpaper,
            check_for_updates,
            open_external_url,
            restart_as_admin,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SharkBox RS");
}
