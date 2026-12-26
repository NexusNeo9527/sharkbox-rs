export interface CurvePoint {
  temp_c: number;
  rpm: number;
}

export type CoolingConfig =
  | { Fixed: { flag: number; gear: number; rpm: number } }
  | {
      SmartCurve: {
        flag: number;
        is_smart: number;
        gear: number;
        points: CurvePoint[];
      };
    };

export interface RgbEffectConfig {
  mode: number;
  sub_mode: number;
  param: number;
  brightness: number;
  speed: number;
  r: number;
  g: number;
  b: number;
}

export interface CharacteristicInfo {
  uuid: string;
  properties: string[];
  raw_flags: number;
}

export type CoolerModel = "Brb02" | "Brb03" | "GenericJieLi" | "Unknown";
export type TransportKind = "Ble" | "Usb";
export type TransportPreference = "Auto" | "UsbOnly" | "BleOnly" | "BleFirst";

export interface GearPreset {
  gear: number;
  label_zh: string;
  label_en: string;
  rpm: number;
}

export interface DeviceCapabilities {
  min_rpm: number;
  max_rpm: number;
  gears: GearPreset[];
  supports_stepless_rpm: boolean;
  supports_rpm_readback: boolean;
  supports_rgb: boolean;
  supports_brb03_lights: boolean;
  supports_lcd: boolean;
  supports_lcd_wallpaper: boolean;
  supports_fan_off: boolean;
}

export interface DriverDescriptor {
  id: string;
  brand: string;
  name: string;
  transports: TransportKind[];
  supported_models: string[];
  description: string;
}

export interface DiscoveredCooler {
  id: string;
  name: string;
  brand: string;
  driver_id: string | null;
  supported: boolean;
  model: CoolerModel;
  transport_kind: TransportKind;
  connected: boolean;
  rssi: number | null;
  usb_vid: number | null;
  usb_pid: number | null;
  usb_usage_page: number | null;
  manufacturer: string | null;
  service_uuids: string[];
  capabilities: DeviceCapabilities | null;
  fingerprint_summary: string;
}

export interface DecorativeLightConfig {
  zone: number;
  mode: number;
  sub_mode: number;
  extra: number;
  brightness: number;
  param: number;
  speed: number;
  r: number;
  g: number;
  b: number;
}

export interface GearLightConfig {
  gear: number;
  mode: number;
  brightness: number;
  param: number;
  r: number;
  g: number;
  b: number;
}

export interface TransportInfo {
  device_name: string;
  device_id: string;
  kind?: TransportKind;
  model?: CoolerModel;
  driver_id?: string | null;
  brand?: string | null;
  service_uuid: string;
  tx_char_uuid: string;
  tx_write_option: string;
  rx_char_uuid: string;
  rx_cccd_mode: string;
  characteristics: CharacteristicInfo[];
  usb_vid?: number | null;
  usb_pid?: number | null;
  usb_usage_page?: number | null;
}

export interface DeviceSnapshot {
  connected: boolean;
  model?: CoolerModel;
  driver_id?: string | null;
  brand?: string | null;
  capabilities?: DeviceCapabilities;
  firmware_gears?: GearPreset[] | null;
  transport_kind?: TransportKind | null;
  firmware_version: string | null;
  current_rpm: number | null;
  heartbeat_status: number | null;
  last_heartbeat_ms: number | null;
  cooling_config: CoolingConfig | null;
  cooling_source: number | null;
  rgb_switch: boolean | null;
  rgb_effect: RgbEffectConfig | null;
  decorative_light?: DecorativeLightConfig | null;
  gear_light?: GearLightConfig | null;
  lcd_switch: boolean | null;
  transport: TransportInfo | null;
  last_error: string | null;
}

export interface PowerStatus {
  on_ac: boolean;
  battery_pct: number | null;
}

export interface TelemetrySnapshot {
  timestamp_ms: number;
  cpu_load_pct: number;
  cpu_temp_c: number | null;
  cpu_temp_source: string;
  gpu_name: string | null;
  gpu_load_pct: number | null;
  gpu_temp_c: number | null;
  gpu_mem_used_mb: number | null;
  gpu_mem_total_mb: number | null;
  mem_used_gb: number;
  mem_total_gb: number;
  mem_usage_pct: number;
  disk_usage_pct: number;
  disk_used_gb: number;
  disk_total_gb: number;
  net_rx_kbps: number;
  net_tx_kbps: number;
  power: PowerStatus;
}

export interface DiskSpec {
  name: string;
  mount_point: string;
  total_gb: number;
  available_gb: number;
}

export interface HardwareSpecs {
  hostname: string;
  os_name: string;
  cpu_brand: string;
  cpu_cores: number;
  cpu_freq_mhz: number;
  gpu_name: string | null;
  gpu_driver: string | null;
  gpu_vram_mb: number | null;
  mem_total_gb: number;
  disks: DiskSpec[];
  network_interfaces: string[];
}

export type SensorSource =
  | { type: "Cpu" }
  | { type: "Gpu" }
  | { type: "MaxCpuGpu" }
  | { type: "Weighted"; cpu_weight: number; gpu_weight: number };

export interface FanCurve {
  id: string;
  name: string;
  sensor_source: SensorSource;
  hysteresis_c: number;
  ramp_up_rpm_per_sec: number;
  ramp_down_rpm_per_sec: number;
  points: CurvePoint[];
}

export type RuleCombineMode = "Exclusive" | "OverlayConstraint";
export type MatchScope = "Running" | "Foreground" | "Fullscreen";
export type PowerCondition = "Any" | "AcOnly" | "BatteryOnly";

export interface TimeWindow {
  start_hour: number;
  start_minute: number;
  end_hour: number;
  end_minute: number;
}

export interface RuleMatcher {
  process_names: string[];
  exclude_process_names?: string[];
  path_globs: string[];
  window_title_contains: string[];
  scope: MatchScope;
  power: PowerCondition;
  time_window: TimeWindow | null;
  min_temp_c: number | null;
}

export type CoolingAction =
  | { kind: "Gear"; value: number }
  | { kind: "FixedRpm"; value: number }
  | { kind: "Curve"; value: string }
  | { kind: "FanOff" };

export interface ProfileAction {
  cooling: CoolingAction | null;
  max_rpm_cap: number | null;
  rgb_switch: boolean | null;
  rgb_effect: RgbEffectConfig | null;
  lcd_switch: boolean | null;
}

export interface PriorityRule {
  id: string;
  name: string;
  enabled: boolean;
  priority: number;
  combine_mode: RuleCombineMode;
  matchers: RuleMatcher;
  action: ProfileAction;
  enter_delay_secs: number;
  exit_hold_secs: number;
}

export type RuleMatchStatus =
  | "Disabled"
  | "NotMatched"
  | "PendingEnter"
  | "Active"
  | "CoolingDown";

export interface RuleTraceItem {
  rule_id: string;
  rule_name: string;
  priority: number;
  combine_mode: RuleCombineMode;
  status: RuleMatchStatus;
  raw_matched: boolean;
  matched_by: string | null;
  detail: string;
  remaining_timer_secs: number | null;
  selected_as_winner: boolean;
  applied_as_overlay: boolean;
}

export interface RuleEvaluationResult {
  manual_override_active: boolean;
  winning_rule_id: string | null;
  winning_rule_name: string | null;
  winning_priority: number | null;
  applied_overlay_names: string[];
  fallback_label: string;
  resolved_action: ProfileAction;
  summary: string;
  traces: RuleTraceItem[];
}

export interface SwitchEvent {
  timestamp_ms: number;
  source: string;
  rule_id: string | null;
  reason: string;
  resolved_action: ProfileAction;
}

export interface ConflictingProcess {
  pid: number;
  name: string;
  reason: string;
}

export interface StopResult {
  pid: number;
  name: string;
  stopped: boolean;
  error: string | null;
}

export interface WallpaperUploadState {
  uploading: boolean;
  sent_frames: number;
  total_frames: number;
  last_error: string | null;
  last_success_ms: number | null;
}

export interface LcdWallpaperRequest {
  rgb565_base64?: string | null;
  rgba_base64?: string | null;
  slot?: number | null;
}

export interface UpdateCheckResult {
  current_version: string;
  latest_version: string;
  has_update: boolean;
  release_url: string;
  release_notes: string;
  msi_download_url: string | null;
  nsis_download_url: string | null;
  published_at: string | null;
}

export interface EngineStatus {
  timestamp_ms: number;
  device: DeviceSnapshot;
  telemetry: TelemetrySnapshot | null;
  evaluation: RuleEvaluationResult | null;
  target_rpm: number | null;
  active_curve_temp_c: number | null;
  conflicts: ConflictingProcess[];
  history: SwitchEvent[];
  audio_level?: number;
  wallpaper_upload?: WallpaperUploadState;
  is_elevated?: boolean;
  effective_gears?: GearPreset[];
  gear_profile_key?: string;
  gear_source?: "custom" | "device_firmware" | "brand_default" | "default" | string;
}

export interface GeneralSettings {
  language: string;
  theme: string;
  temp_unit: string;
  close_to_tray: boolean;
  launch_on_startup: boolean;
  launch_as_admin?: boolean;
  start_minimized?: boolean;
  sleep_fan_off?: boolean;
  global_hotkeys_enabled?: boolean;
  notify_on_rule_switch?: boolean;
  notify_sound_enabled?: boolean;
  show_mini_widget_on_startup?: boolean;
  lcd_push_enabled: boolean;
  lcd_push_interval_ms: number;
  lhm_url: string | null;
  api_port: number;
  smart_start_stop: boolean;
  transport_preference?: TransportPreference;
  preferred_device_id?: string | null;
  last_gear_profile_key?: string | null;
  audio_sync_enabled?: boolean;
  audio_sync_sensitivity?: number;
}

export type LcdMetricKind =
  | "CpuTemp"
  | "CpuLoad"
  | "GpuTemp"
  | "GpuLoad"
  | "FanRpm"
  | "MemoryUsage"
  | "DiskUsage"
  | "TimeMinutes";

export interface LcdSlotConfig {
  metric: LcdMetricKind;
  x: number;
  y: number;
}

export interface LcdLayoutTemplate {
  id: string;
  name: string;
  flag: number;
  slots: LcdSlotConfig[];
}

export interface LcdLayoutRequest {
  template_id?: string | null;
  flag?: number | null;
  slots?: LcdSlotConfig[] | null;
}

export interface AppConfig {
  version: number;
  general: GeneralSettings;
  ac_default: ProfileAction;
  battery_default: ProfileAction;
  curves: FanCurve[];
  rules: PriorityRule[];
  active_lcd_template_id?: string;
  lcd_templates?: LcdLayoutTemplate[];
  gear_profiles?: Record<string, GearPreset[]>;
}

export interface RunningProcess {
  pid: number;
  name: string;
  exe_path: string;
  is_foreground: boolean;
  is_fullscreen: boolean;
  window_title: string;
}

export interface SimulationInput {
  process_names: string[];
  exe_paths: string[];
  window_title: string;
  is_fullscreen: boolean;
  on_ac: boolean;
  cpu_temp_c: number | null;
  gpu_temp_c: number | null;
  hour: number;
  minute: number;
}

export interface OverrideRequest {
  clear?: boolean;
  action?: ProfileAction;
  mode?: "permanent" | "minutes" | "until_rule_change";
  minutes?: number;
}

export interface ThermalSample {
  timestamp_ms: number;
  cpu_temp_c: number | null;
  gpu_temp_c: number | null;
  rpm: number | null;
  target_rpm: number | null;
  active_rule: string;
}

export interface ThermalSessionReport {
  id: string;
  rule_name: string;
  cooling_label: string;
  manual: boolean;
  started_ms: number;
  ended_ms: number | null;
  duration_secs: number;
  sample_count: number;
  avg_cpu_temp_c: number | null;
  max_cpu_temp_c: number | null;
  avg_gpu_temp_c: number | null;
  max_gpu_temp_c: number | null;
  avg_rpm: number | null;
  max_rpm: number | null;
  samples: ThermalSample[];
}

export interface ThermalHistoryResponse {
  samples: ThermalSample[];
  active_session: ThermalSessionReport | null;
  sessions: ThermalSessionReport[];
}
