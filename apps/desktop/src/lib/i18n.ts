import type {
  CoolingAction,
  FanCurve,
  GearPreset,
  LcdMetricKind,
  RgbEffectConfig,
  RuleTraceItem,
} from "./types";

export const GEAR_RPMS: Record<number, number> = {
  1: 1200,
  2: 2134,
  3: 3067,
  4: 3534,
};

export const RGB_MODES = [
  { id: 1, zh: "常亮", en: "Steady" },
  { id: 2, zh: "呼吸", en: "Breathing" },
  { id: 3, zh: "闪烁", en: "Flashing" },
  { id: 4, zh: "彩色循环", en: "Color Cycle" },
  { id: 5, zh: "彩色流动", en: "Color Flow" },
  { id: 6, zh: "响应", en: "Reactive" },
  { id: 7, zh: "音频同步", en: "Audio Sync" },
];

export function formatTemp(c: number | null | undefined, unit: string): string {
  if (c == null || Number.isNaN(c)) return "--";
  if (unit === "F") return `${Math.round((c * 9) / 5 + 32)}°F`;
  return `${Math.round(c)}°C`;
}

export function formatGearSource(source: string | undefined, lang: string): string {
  switch (source) {
    case "custom":
      return lang === "en-US" ? "Custom" : "已自定义";
    case "device_firmware":
      return lang === "en-US" ? "Device Firmware (0x26)" : "原版设备读取 (0x26)";
    case "brand_default":
      return lang === "en-US" ? "Brand Default" : "品牌默认";
    default:
      return lang === "en-US" ? "Universal Default" : "通用默认";
  }
}

export function formatCoolingAction(
  action: CoolingAction | null | undefined,
  lang: string,
  curves?: FanCurve[],
  gears?: GearPreset[],
): string {
  if (!action) return lang === "en-US" ? "Inherit" : "继承下级";
  switch (action.kind) {
    case "Gear": {
      const rpm = gears?.find((g) => g.gear === action.value)?.rpm ?? GEAR_RPMS[action.value];
      return lang === "en-US"
        ? `Gear ${action.value} (${rpm ?? ""} RPM)`
        : `${action.value} 档 (${rpm ?? ""} RPM)`;
    }
    case "FixedRpm":
      return `${action.value} RPM`;
    case "Curve": {
      const name = curves?.find((c) => c.id === action.value)?.name ?? action.value;
      return lang === "en-US" ? `Curve: ${name}` : `曲线: ${name}`;
    }
    case "FanOff":
      return lang === "en-US" ? "Fan Off" : "停转";
  }
}

export function formatSensorSource(source: string | null | undefined, lang: string): string {
  if (!source || source === "Unavailable" || source === "None") {
    return lang === "en-US" ? "Not detected" : "未接入";
  }
  if (source === "Windows ACPI") {
    return lang === "en-US" ? "ACPI Zone" : "ACPI 温区";
  }
  return source;
}

export function formatRuleTraceStatus(
  tr: Pick<RuleTraceItem, "selected_as_winner" | "applied_as_overlay" | "status">,
  lang: string,
): string {
  if (tr.selected_as_winner) return lang === "en-US" ? "Winner" : "胜出";
  if (tr.applied_as_overlay) return lang === "en-US" ? "Overlay Cap" : "限速生效";
  switch (tr.status) {
    case "Active":
      return lang === "en-US" ? "Active" : "生效中";
    case "PendingEnter":
      return lang === "en-US" ? "Pending" : "防抖中";
    case "CoolingDown":
      return lang === "en-US" ? "Cooldown" : "余热保持";
    case "Disabled":
      return lang === "en-US" ? "Disabled" : "已禁用";
    default:
      return lang === "en-US" ? "Idle" : "未命中";
  }
}

export const LCD_DEFAULT_SLOT_X = [10, 143, 276] as const;
export const LCD_DEFAULT_SLOT_Y = 100;

export const LCD_METRICS: {
  id: LcdMetricKind;
  zh: string;
  en: string;
  shortLabel: string;
}[] = [
  { id: "CpuTemp", zh: "CPU 温度", en: "CPU Temp", shortLabel: "CPU TEMP" },
  { id: "CpuLoad", zh: "CPU 占用", en: "CPU Load", shortLabel: "CPU LOAD" },
  { id: "GpuTemp", zh: "GPU 温度", en: "GPU Temp", shortLabel: "GPU TEMP" },
  { id: "GpuLoad", zh: "GPU 占用", en: "GPU Load", shortLabel: "GPU LOAD" },
  { id: "FanRpm", zh: "风扇转速", en: "Fan RPM", shortLabel: "FAN RPM" },
  { id: "MemoryUsage", zh: "内存占用", en: "Memory %", shortLabel: "RAM" },
  { id: "DiskUsage", zh: "磁盘占用", en: "Disk %", shortLabel: "DISK" },
  { id: "TimeMinutes", zh: "当前时间", en: "Time", shortLabel: "TIME" },
];

export function formatLcdMetric(id: LcdMetricKind, lang: string): string {
  const m = LCD_METRICS.find((item) => item.id === id);
  if (!m) return id;
  return lang === "en-US" ? m.en : m.zh;
}

export function formatRgbAction(
  sw: boolean | null | undefined,
  eff: RgbEffectConfig | null | undefined,
  lang: string,
): { label: string; hex: string | null } | null {
  if (sw === false) {
    return {
      label: lang === "en-US" ? "RGB Off" : "RGB 关",
      hex: null,
    };
  }
  if (eff) {
    const modeObj = RGB_MODES.find((m) => m.id === eff.mode);
    const modeName = modeObj
      ? lang === "en-US"
        ? modeObj.en
        : modeObj.zh
      : `M${eff.mode}`;
    const hex = `#${eff.r.toString(16).padStart(2, "0")}${eff.g.toString(16).padStart(2, "0")}${eff.b.toString(16).padStart(2, "0")}`.toUpperCase();
    return {
      label: `${modeName} · ${eff.brightness}%`,
      hex,
    };
  }
  if (sw === true) {
    return {
      label: lang === "en-US" ? "RGB On" : "RGB 开",
      hex: null,
    };
  }
  return null;
}

export function t(lang: string, zh: string, en: string): string {
  return lang === "en-US" ? en : zh;
}
