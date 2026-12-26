import { invoke } from "@tauri-apps/api/core";
import type {
  AppConfig,
  DecorativeLightConfig,
  DiscoveredCooler,
  DriverDescriptor,
  EngineStatus,
  GearLightConfig,
  GearPreset,
  HardwareSpecs,
  LcdLayoutRequest,
  LcdWallpaperRequest,
  OverrideRequest,
  RgbEffectConfig,
  RuleEvaluationResult,
  RunningProcess,
  SimulationInput,
  StopResult,
  ThermalHistoryResponse,
  UpdateCheckResult,
} from "./types";

const API_BASE = "http://127.0.0.1:28920/api";

export const isTauri = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function httpJson<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    ...init,
    headers: {
      "Content-Type": "application/json",
      ...(init?.headers ?? {}),
    },
  });
  if (!res.ok) {
    const text = await res.text().catch(() => res.statusText);
    throw new Error(`HTTP ${res.status}: ${text}`);
  }
  return res.json() as Promise<T>;
}

export const api = {
  getStatus: (): Promise<EngineStatus> =>
    isTauri() ? invoke("get_status") : httpJson("/status"),

  getSpecs: (): Promise<HardwareSpecs | null> =>
    isTauri() ? invoke("get_specs") : httpJson("/specs"),

  getConfig: (): Promise<AppConfig> =>
    isTauri() ? invoke("get_config") : httpJson("/config"),

  saveConfig: (cfg: AppConfig): Promise<AppConfig> =>
    isTauri()
      ? invoke("save_config", { config: cfg })
      : httpJson("/config", { method: "PUT", body: JSON.stringify(cfg) }),

  listProcesses: (): Promise<RunningProcess[]> =>
    isTauri() ? invoke("list_processes") : httpJson("/processes"),

  getGameDirs: (): Promise<string[]> =>
    isTauri() ? invoke("get_game_dirs") : httpJson("/game-dirs"),

  simulateRules: (sim: SimulationInput): Promise<RuleEvaluationResult> =>
    isTauri()
      ? invoke("simulate_rules", { sim })
      : httpJson("/simulate", { method: "POST", body: JSON.stringify(sim) }),

  applyOverride: (req: OverrideRequest): Promise<{ ok: boolean }> =>
    isTauri()
      ? invoke("apply_override", { req })
      : httpJson("/override", { method: "POST", body: JSON.stringify(req) }),

  reconnectDevice: (): Promise<{ ok: boolean }> =>
    isTauri()
      ? invoke("reconnect_device")
      : httpJson("/device/reconnect", { method: "POST" }),

  listDrivers: (): Promise<DriverDescriptor[]> =>
    isTauri() ? invoke("list_drivers") : httpJson("/drivers"),

  discoverCoolers: (scanSecs = 4): Promise<DiscoveredCooler[]> =>
    isTauri()
      ? invoke("discover_coolers", { scanSecs })
      : httpJson(`/devices/discover?scan_secs=${scanSecs}`),

  connectDevice: (deviceId: string, savePreference = true): Promise<{ ok: boolean }> =>
    isTauri()
      ? invoke("connect_device", { deviceId, savePreference })
      : httpJson("/devices/connect", {
          method: "POST",
          body: JSON.stringify({ device_id: deviceId, save_preference: savePreference }),
        }),

  syncDeviceGears: async (): Promise<GearPreset[]> => {
    if (isTauri()) {
      return invoke("sync_device_gears");
    }
    const res = await httpJson<{ ok: boolean; gears: GearPreset[] }>("/device/sync-gears", {
      method: "POST",
    });
    return res.gears;
  },

  stopConflicts: (): Promise<StopResult[]> =>
    isTauri()
      ? invoke("stop_conflicts")
      : httpJson("/conflicts/stop", { method: "POST" }),

  setRgbDirect: (
    sw?: boolean,
    effect?: RgbEffectConfig,
  ): Promise<{ ok: boolean }> =>
    isTauri()
      ? invoke("set_rgb_direct", { switch: sw ?? null, effect: effect ?? null })
      : httpJson("/device/rgb", {
          method: "POST",
          body: JSON.stringify({ switch: sw, effect }),
        }),

  setDecorativeLight: (config: DecorativeLightConfig): Promise<{ ok: boolean }> =>
    isTauri()
      ? invoke("set_decorative_light", { config })
      : httpJson("/device/decorative-light", {
          method: "POST",
          body: JSON.stringify(config),
        }),

  setGearLight: (config: GearLightConfig): Promise<{ ok: boolean }> =>
    isTauri()
      ? invoke("set_gear_light", { config })
      : httpJson("/device/gear-light", {
          method: "POST",
          body: JSON.stringify(config),
        }),

  setLcdDirect: (on: boolean): Promise<{ ok: boolean }> =>
    isTauri()
      ? invoke("set_lcd_direct", { on })
      : httpJson("/device/lcd", { method: "POST", body: JSON.stringify({ on }) }),

  applyLcdLayout: (req: LcdLayoutRequest): Promise<{ ok: boolean }> =>
    isTauri()
      ? invoke("apply_lcd_layout", { req })
      : httpJson("/device/lcd-layout", {
          method: "POST",
          body: JSON.stringify(req),
        }),

  uploadLcdWallpaper: (
    req: LcdWallpaperRequest,
  ): Promise<{ ok: boolean; total_frames: number }> =>
    isTauri()
      ? invoke("upload_lcd_wallpaper", { req })
      : httpJson("/device/lcd-wallpaper", {
          method: "POST",
          body: JSON.stringify(req),
        }),

  checkForUpdates: (): Promise<UpdateCheckResult> =>
    isTauri() ? invoke("check_for_updates") : httpJson("/update/check"),

  getDiagnostics: (): Promise<Record<string, unknown>> =>
    isTauri() ? invoke("get_diagnostics") : httpJson("/diagnostics"),

  getThermalHistory: (minutes = 30): Promise<ThermalHistoryResponse> =>
    isTauri()
      ? invoke("get_thermal_history", { minutes })
      : httpJson(`/thermal/history?minutes=${minutes}`),

  toggleManualSession: (label?: string): Promise<ThermalHistoryResponse> =>
    isTauri()
      ? invoke("toggle_manual_session", { label: label ?? null })
      : httpJson("/thermal/session/toggle", {
          method: "POST",
          body: JSON.stringify({ label: label ?? null }),
        }),

  clearThermalSessions: (): Promise<{ ok: boolean }> =>
    isTauri()
      ? invoke("clear_thermal_sessions")
      : httpJson("/thermal/sessions/clear", { method: "POST" }),

  toggleMiniWidget: (visible?: boolean): Promise<boolean> =>
    isTauri()
      ? invoke("toggle_mini_widget", { visible: visible ?? null })
      : Promise.resolve(false),

  isMiniWidgetVisible: (): Promise<boolean> =>
    isTauri() ? invoke("is_mini_widget_visible") : Promise.resolve(false),

  showMainWindow: (): Promise<{ ok: boolean }> =>
    isTauri() ? invoke("show_main_window") : Promise.resolve({ ok: true }),

  pickExecutableFiles: (): Promise<string[]> =>
    isTauri() ? invoke("pick_executable_files") : Promise.resolve([]),

  pickGameFolder: (): Promise<string | null> =>
    isTauri() ? invoke("pick_game_folder") : Promise.resolve(null),

  openExternalUrl: async (url: string): Promise<void> => {
    if (isTauri()) {
      await invoke("open_external_url", { url });
    } else {
      window.open(url, "_blank", "noopener,noreferrer");
    }
  },

  restartAsAdmin: (): Promise<{ ok: boolean }> =>
    isTauri()
      ? invoke("restart_as_admin")
      : Promise.reject(new Error("Desktop app only")),
};
