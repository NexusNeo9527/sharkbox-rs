import { useCallback, useEffect, useRef, useState } from "react";
import {
  Activity,
  Languages,
  LayoutGrid,
  ListFilter,
  Monitor,
  Moon,
  PictureInPicture2,
  RefreshCw,
  Settings,
  SlidersHorizontal,
  Sun,
  X,
} from "lucide-react";
import { api, isTauri } from "./lib/api";
import { playSwitchChime } from "./lib/chime";
import type {
  AppConfig,
  EngineStatus,
  HardwareSpecs,
  OverrideRequest,
  RgbEffectConfig,
  UpdateCheckResult,
} from "./lib/types";
import { formatCoolingAction, formatTemp, t } from "./lib/i18n";
import { DashboardView } from "./components/DashboardView";
import { CoolingView } from "./components/CoolingView";
import { RulesView } from "./components/RulesView";
import { LightingScreenView } from "./components/LightingScreenView";
import { SystemSettingsView } from "./components/SystemSettingsView";

type Tab = "dashboard" | "cooling" | "rules" | "lighting" | "settings";

const VALID_TABS: Tab[] = ["dashboard", "cooling", "rules", "lighting", "settings"];

function getInitialTab(): Tab {
  try {
    const param = new URLSearchParams(window.location.search).get("tab");
    if (param && VALID_TABS.includes(param as Tab)) {
      return param as Tab;
    }
  } catch {
    // ignore
  }
  return "dashboard";
}

function SharkBoxMark() {
  return (
    <div
      className="w-8 h-8 rounded-lg flex items-center justify-center shrink-0"
      style={{
        backgroundColor: "var(--sb-accent-soft)",
        border: "1px solid var(--sb-accent-border)",
        boxShadow: "0 0 14px var(--sb-accent-glow)",
      }}
      aria-hidden="true"
    >
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none">
        <path
          d="M12 2L20.66 7V17L12 22L3.34 17V7L12 2Z"
          stroke="currentColor"
          strokeWidth="1.65"
          strokeLinejoin="round"
          style={{ color: "var(--sb-text)" }}
        />
        <path
          d="M8.2 15.6L11.6 7.4L15.8 15.6L12.1 13.7L8.2 15.6Z"
          fill="currentColor"
          style={{ color: "var(--sb-accent)" }}
        />
      </svg>
    </div>
  );
}

function LoadingSkeleton() {
  return (
    <div className="space-y-4 animate-pulse">
      <div className="sb-surface p-6 h-[240px] flex gap-6 items-center">
        <div
          className="w-[208px] h-[184px] rounded-full shrink-0"
          style={{ backgroundColor: "var(--sb-panel-2)" }}
        />
        <div className="flex-1 space-y-3.5">
          <div
            className="h-5 w-52 rounded-md"
            style={{ backgroundColor: "var(--sb-panel-2)" }}
          />
          <div
            className="h-3.5 w-72 rounded-md"
            style={{ backgroundColor: "var(--sb-panel-2)" }}
          />
          <div className="grid grid-cols-6 gap-2 pt-3">
            {Array.from({ length: 6 }).map((_, i) => (
              <div
                key={i}
                className="h-14 rounded-[10px]"
                style={{ backgroundColor: "var(--sb-panel-2)" }}
              />
            ))}
          </div>
        </div>
      </div>
      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        <div className="sb-surface h-[148px]" />
        <div className="sb-surface h-[148px]" />
      </div>
      <div className="sb-surface h-[104px]" />
    </div>
  );
}

export function App() {
  const [tab, setTab] = useState<Tab>(getInitialTab);
  const [status, setStatus] = useState<EngineStatus | null>(null);
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [specs, setSpecs] = useState<HardwareSpecs | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [reconnecting, setReconnecting] = useState(false);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(null);
  const [scanTrigger, setScanTrigger] = useState(0);
  const [widgetVisible, setWidgetVisible] = useState(false);
  const [switchToast, setSwitchToast] = useState<{
    id: number;
    title: string;
    detail: string;
  } | null>(null);

  const [conflictErr, setConflictErr] = useState<string | null>(null);
  const [historyCpu, setHistoryCpu] = useState<number[]>([]);
  const [historyGpu, setHistoryGpu] = useState<number[]>([]);
  const [historyCpuTemp, setHistoryCpuTemp] = useState<number[]>([]);
  const [historyGpuTemp, setHistoryGpuTemp] = useState<number[]>([]);
  const [historyRpm, setHistoryRpm] = useState<number[]>([]);
  const lastTelemetryTsRef = useRef<number | null>(null);
  const lastEventTsRef = useRef<number | null>(null);
  const lastTargetRpmRef = useRef<number | null>(null);
  const inFlightRef = useRef(false);
  const pollSeqRef = useRef(0);
  const configRef = useRef<AppConfig | null>(null);
  const toastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  configRef.current = config;

  const poll = useCallback(async (force = false) => {
    if (!force && inFlightRef.current) return;
    inFlightRef.current = true;
    const seq = ++pollSeqRef.current;
    try {
      const s = await api.getStatus();
      if (seq < pollSeqRef.current) return;
      setStatus(s);
      setErr(null);
      if (s.telemetry && s.telemetry.timestamp_ms > (lastTelemetryTsRef.current ?? -1)) {
        lastTelemetryTsRef.current = s.telemetry.timestamp_ms;
        const cpu = s.telemetry.cpu_load_pct;
        const gpu = s.telemetry.gpu_load_pct ?? 0;
        const rpm = s.device.current_rpm ?? 0;
        setHistoryCpu((prev) => [...prev.slice(-59), cpu]);
        setHistoryGpu((prev) => [...prev.slice(-59), gpu]);
        setHistoryRpm((prev) => [...prev.slice(-59), rpm]);
        if (s.telemetry.cpu_temp_c != null) {
          const ct = s.telemetry.cpu_temp_c;
          setHistoryCpuTemp((prev) => [...prev.slice(-59), ct]);
        }
        if (s.telemetry.gpu_temp_c != null) {
          const gt = s.telemetry.gpu_temp_c;
          setHistoryGpuTemp((prev) => [...prev.slice(-59), gt]);
        }
      }

      const newestEv = s.history?.[0];
      if (newestEv) {
        if (lastEventTsRef.current === null) {
          lastEventTsRef.current = newestEv.timestamp_ms;
          lastTargetRpmRef.current = s.target_rpm;
        } else if (newestEv.timestamp_ms > lastEventTsRef.current) {
          const prevRpm = lastTargetRpmRef.current;
          lastEventTsRef.current = newestEv.timestamp_ms;
          lastTargetRpmRef.current = s.target_rpm;
          const cfgNow = configRef.current;
          const langNow = cfgNow?.general.language ?? "zh-CN";
          if (cfgNow?.general.notify_on_rule_switch !== false) {
            const detail = formatCoolingAction(
              newestEv.resolved_action.cooling,
              langNow,
              cfgNow?.curves,
              s.effective_gears,
            );
            setSwitchToast({
              id: newestEv.timestamp_ms,
              title: newestEv.reason,
              detail,
            });
            if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
            toastTimerRef.current = setTimeout(() => setSwitchToast(null), 3500);
          }
          if (cfgNow?.general.notify_sound_enabled) {
            const dir =
              prevRpm != null && s.target_rpm != null
                ? s.target_rpm > prevRpm
                  ? "up"
                  : s.target_rpm < prevRpm
                    ? "down"
                    : "neutral"
                : "neutral";
            playSwitchChime(dir);
          }
        }
      }
    } catch (e) {
      if (seq >= pollSeqRef.current) {
        setErr(e instanceof Error ? e.message : String(e));
      }
    } finally {
      if (seq === pollSeqRef.current) {
        inFlightRef.current = false;
      }
    }
  }, []);

  useEffect(() => {
    api.getConfig().then(setConfig).catch(() => {});
    api.getSpecs().then(setSpecs).catch(() => {});
    api.checkForUpdates().then(setUpdateResult).catch(() => {});
    if (isTauri()) {
      api.isMiniWidgetVisible().then(setWidgetVisible).catch(() => {});
    }
    void poll(true);
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") {
        void poll();
      }
    }, 400);
    const widgetTimer = isTauri()
      ? setInterval(() => {
          if (document.visibilityState === "visible") {
            api.isMiniWidgetVisible().then(setWidgetVisible).catch(() => {});
          }
        }, 1500)
      : null;
    const onVisibility = () => {
      if (document.visibilityState === "visible") {
        void poll(true);
        if (isTauri()) {
          api.isMiniWidgetVisible().then(setWidgetVisible).catch(() => {});
        }
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      clearInterval(timer);
      if (widgetTimer) clearInterval(widgetTimer);
      document.removeEventListener("visibilitychange", onVisibility);
      if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    };
  }, [poll]);

  const lang = config?.general.language ?? "zh-CN";
  const theme = config?.general.theme ?? "dark";
  const tempUnit = config?.general.temp_unit ?? "C";

  useEffect(() => {
    document.documentElement.classList.toggle("theme-light", theme === "light");
  }, [theme]);

  const handleSaveConfig = async (cfg: AppConfig) => {
    const saved = await api.saveConfig(cfg);
    setConfig(saved);
  };

  const handleToggleTheme = async () => {
    if (!config) return;
    await handleSaveConfig({
      ...config,
      general: {
        ...config.general,
        theme: theme === "dark" ? "light" : "dark",
      },
    });
  };

  const handleToggleLang = async () => {
    if (!config) return;
    await handleSaveConfig({
      ...config,
      general: {
        ...config.general,
        language: lang === "en-US" ? "zh-CN" : "en-US",
      },
    });
  };

  const handleOverride = async (req: OverrideRequest) => {
    await api.applyOverride(req);
    await poll();
  };

  const handleReconnect = async () => {
    setReconnecting(true);
    try {
      await api.reconnectDevice().catch(() => {});
      await poll();
    } finally {
      setReconnecting(false);
    }
  };

  const handleStopConflicts = async () => {
    setConflictErr(null);
    setReconnecting(true);
    try {
      const results = await api.stopConflicts();
      const failed = results.filter((r) => !r.stopped);
      if (failed.length > 0) {
        setConflictErr(failed.map((f) => f.error || f.name).join("; "));
      }
      await api.reconnectDevice().catch(() => {});
      await poll(true);
    } catch (e) {
      setConflictErr(e instanceof Error ? e.message : String(e));
    } finally {
      setReconnecting(false);
    }
  };

  const handleSetRgb = async (sw?: boolean, effect?: RgbEffectConfig) => {
    await api.setRgbDirect(sw, effect);
    await poll();
  };

  const handleSetLcd = async (on: boolean) => {
    await api.setLcdDirect(on);
    await poll();
  };

  const navItems: {
    id: Tab;
    icon: typeof LayoutGrid;
    zh: string;
    en: string;
    subZh: string;
    subEn: string;
  }[] = [
    {
      id: "dashboard",
      icon: LayoutGrid,
      zh: "概览",
      en: "Overview",
      subZh: "实时转速、温度与快捷档位调度",
      subEn: "Live RPM, thermal telemetry & quick gear control",
    },
    {
      id: "cooling",
      icon: SlidersHorizontal,
      zh: "温控曲线",
      en: "Fan Curves",
      subZh: "拖拽曲线节点、防抖参数与压温会话报告",
      subEn: "Interactive fan curves, damping & thermal reports",
    },
    {
      id: "rules",
      icon: ListFilter,
      zh: "程序规则",
      en: "App Rules",
      subZh: "全局默认策略、优先级仲裁与无副作用模拟",
      subEn: "Default fallback, priority rules & dry-run tester",
    },
    {
      id: "lighting",
      icon: Monitor,
      zh: "灯效与屏幕",
      en: "RGB & LCD",
      subZh: "机甲灯效律动、428×142 屏显布局与自定义壁纸",
      subEn: "RGB effects, audio sync & custom LCD layouts",
    },
    {
      id: "settings",
      icon: Settings,
      zh: "系统设置",
      en: "Settings",
      subZh: "硬件概览、多品牌设备探测与偏好配置",
      subEn: "Hardware specs, cooler discovery & preferences",
    },
  ];

  const activeNav = navItems.find((n) => n.id === tab) ?? navItems[0];
  const connected = status?.device.connected ?? false;
  const maxRpm = Math.max(1000, status?.device.capabilities?.max_rpm ?? 4000);
  const currentRpm = status?.device.current_rpm ?? 0;
  const rpmPct = connected ? Math.min(100, Math.max(0, (currentRpm / maxRpm) * 100)) : 0;
  const activeModeLabel = status?.evaluation?.manual_override_active
    ? t(lang, "手动接管", "Manual")
    : status?.evaluation?.winning_rule_name ??
      (status?.evaluation?.resolved_action.cooling
        ? formatCoolingAction(
            status.evaluation.resolved_action.cooling,
            lang,
            config?.curves,
            status.effective_gears,
          )
        : t(lang, "自动模式", "Auto"));

  const cpuTemp = status?.telemetry?.cpu_temp_c ?? null;
  const gpuTemp = status?.telemetry?.gpu_temp_c ?? null;
  const cpuTempColor =
    cpuTemp == null
      ? "var(--sb-muted)"
      : cpuTemp >= 85
        ? "var(--sb-danger)"
        : cpuTemp >= 72
          ? "var(--sb-warn)"
          : "var(--sb-accent)";
  const gpuTempColor =
    gpuTemp == null
      ? "var(--sb-muted)"
      : gpuTemp >= 80
        ? "var(--sb-danger)"
        : gpuTemp >= 70
          ? "var(--sb-warn)"
          : "var(--sb-cyan)";

  const deviceShortName =
    status?.device.transport?.device_name ||
    (status?.device.model === "Brb03"
      ? "BRB03"
      : status?.device.model === "GenericJieLi"
        ? "JieLi Cooler"
        : status?.device.model === "Brb02"
          ? "BRB02"
          : t(lang, "智能散热器", "Cooler"));

  return (
    <div
      className={`h-screen overflow-hidden flex ${theme === "light" ? "theme-light" : ""}`}
      style={{ backgroundColor: "var(--sb-bg)", color: "var(--sb-text)" }}
    >
      {/* Sidebar */}
      <aside
        className="w-[228px] shrink-0 h-full flex flex-col justify-between p-3.5"
        style={{
          backgroundColor: "var(--sb-sidebar)",
          borderRight: "1px solid var(--sb-border)",
        }}
      >
        <div className="space-y-6">
          {/* Brand Header */}
          <div className="flex items-center gap-2.5 px-1.5 pt-1">
            <SharkBoxMark />
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-1.5">
                <span className="text-[14px] font-semibold tracking-tight truncate">
                  SharkBox
                </span>
                <span
                  className="sb-mono text-[9.5px] font-semibold px-1.5 py-0.5 rounded"
                  style={{
                    backgroundColor: "var(--sb-panel-2)",
                    color: "var(--sb-accent)",
                    border: "1px solid var(--sb-border-strong)",
                  }}
                >
                  RS
                </span>
              </div>
              <div className="sb-mono text-[10px] sb-muted leading-tight mt-0.5">
                v{updateResult?.current_version ?? "0.2.7"} · {t(lang, "温控中心", "Thermal Hub")}
              </div>
            </div>
          </div>

          {/* Primary Navigation */}
          <div className="space-y-2">
            <div className="sb-eyebrow px-2.5">
              {t(lang, "控制中心", "Control")}
            </div>
            <nav className="space-y-1" aria-label={t(lang, "主导航", "Main navigation")}>
              {navItems.map((item) => {
                const Icon = item.icon;
                const active = tab === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    aria-current={active ? "page" : undefined}
                    onClick={() => setTab(item.id)}
                    className={`sb-nav-item ${active ? "is-active" : ""}`}
                  >
                    <span className="flex items-center gap-2.5 truncate">
                      <span
                        className="w-6 h-6 rounded-md inline-flex items-center justify-center shrink-0 transition-colors"
                        style={{
                          backgroundColor: active ? "var(--sb-accent-soft)" : "transparent",
                          color: active ? "var(--sb-accent)" : "var(--sb-muted)",
                        }}
                      >
                        <Icon className="w-[15px] h-[15px]" />
                      </span>
                      <span className="truncate">{t(lang, item.zh, item.en)}</span>
                    </span>
                    {active && (
                      <span
                        className="w-1.5 h-1.5 rounded-full shrink-0"
                        style={{
                          backgroundColor: "var(--sb-accent)",
                          boxShadow: "0 0 8px var(--sb-accent)",
                        }}
                      />
                    )}
                  </button>
                );
              })}
            </nav>
          </div>
        </div>

        {/* Sidebar Footer: Quick Theme/Lang Toggles + Hardware Telemetry Card */}
        <div className="space-y-2.5">
          <div className="grid grid-cols-2 gap-1.5">
            <button
              type="button"
              disabled={!config}
              onClick={() => void handleToggleTheme()}
              className="sb-inset h-8 px-2.5 inline-flex items-center justify-center gap-1.5 text-[11.5px] font-medium sb-text-2 cursor-pointer transition-colors hover:bg-[var(--sb-panel-hover)] hover:text-[var(--sb-text)] disabled:opacity-45"
              title={
                theme === "dark"
                  ? t(lang, "切换至浅色模式", "Switch to light mode")
                  : t(lang, "切换至深色模式", "Switch to dark mode")
              }
              aria-label={
                theme === "dark"
                  ? t(lang, "切换至浅色模式", "Switch to light mode")
                  : t(lang, "切换至深色模式", "Switch to dark mode")
              }
            >
              {theme === "dark" ? (
                <Sun className="w-3.5 h-3.5 shrink-0" />
              ) : (
                <Moon className="w-3.5 h-3.5 shrink-0" />
              )}
              <span>{theme === "dark" ? t(lang, "浅色", "Light") : t(lang, "深色", "Dark")}</span>
            </button>

            <button
              type="button"
              disabled={!config}
              onClick={() => void handleToggleLang()}
              className="sb-inset h-8 px-2.5 inline-flex items-center justify-center gap-1.5 text-[11.5px] font-medium sb-text-2 cursor-pointer transition-colors hover:bg-[var(--sb-panel-hover)] hover:text-[var(--sb-text)] disabled:opacity-45"
              title={t(lang, "切换语言 (中文 / English)", "Switch language")}
              aria-label={t(lang, "切换语言", "Switch language")}
            >
              <Languages className="w-3.5 h-3.5 shrink-0" />
              <span className="sb-mono">{lang === "en-US" ? "中文" : "EN"}</span>
            </button>
          </div>

          <div
            className="rounded-[10px] p-3 space-y-2.5"
            style={{
              backgroundColor: "var(--sb-panel)",
              border: "1px solid var(--sb-border)",
              boxShadow: "inset 0 1px 0 var(--sb-specular)",
            }}
          >
            <div className="flex items-center justify-between text-[12px] gap-2">
              <span className="flex items-center gap-2 font-medium min-w-0">
                <span className="relative flex w-2 h-2 shrink-0">
                  {connected && (
                    <span
                      className="sb-pulse-ring absolute inset-0 rounded-full"
                      style={{ backgroundColor: "var(--sb-accent)" }}
                    />
                  )}
                  <span
                    className="relative inline-flex w-2 h-2 rounded-full"
                    style={{
                      backgroundColor: connected ? "var(--sb-accent)" : "var(--sb-danger)",
                    }}
                  />
                </span>
                <span className="truncate">{deviceShortName}</span>
              </span>
              <span
                className="text-[10.5px] font-semibold px-1.5 h-[18px] inline-flex items-center rounded shrink-0"
                style={
                  connected
                    ? {
                        backgroundColor: "var(--sb-accent-soft)",
                        color: "var(--sb-accent)",
                      }
                    : {
                        backgroundColor: "var(--sb-danger-soft)",
                        color: "var(--sb-danger)",
                      }
                }
              >
                {connected ? t(lang, "在线", "Live") : t(lang, "离线", "Off")}
              </span>
            </div>

            <div className="space-y-1.5">
              <div className="flex items-baseline justify-between gap-2">
                <div className="sb-mono flex items-baseline gap-1">
                  <span className="text-[16px] font-semibold leading-none tracking-tight">
                    {connected && status?.device.current_rpm != null ? status.device.current_rpm : "--"}
                  </span>
                  <span className="text-[10px] sb-muted">RPM</span>
                </div>
                <span className="sb-mono text-[10px] sb-muted">
                  {connected
                    ? `${status?.device.transport_kind === "Usb" ? "USB" : "BLE"}${
                        status?.device.firmware_version
                          ? ` · v${status.device.firmware_version}`
                          : ""
                      }`
                    : t(lang, "未连接", "Offline")}
                </span>
              </div>
              <div
                className="h-1.5 rounded-full overflow-hidden"
                style={{ backgroundColor: "var(--sb-track)" }}
              >
                <div
                  className="h-full rounded-full transition-all duration-300"
                  style={{
                    width: `${rpmPct}%`,
                    backgroundColor:
                      rpmPct >= 80
                        ? "var(--sb-danger)"
                        : rpmPct >= 62.5
                          ? "var(--sb-warn)"
                          : "var(--sb-accent)",
                  }}
                />
              </div>
            </div>
          </div>
        </div>
      </aside>

      {/* Main Column */}
      <div className="flex-1 flex flex-col min-w-0 h-full overflow-hidden">
        {/* Top Utility Bar */}
        <header
          className="h-[56px] shrink-0 z-20 px-6 flex items-center justify-between gap-4"
          style={{
            backgroundColor: "var(--sb-bg)",
            borderBottom: "1px solid var(--sb-border)",
          }}
        >
          <div className="min-w-0">
            <h1 className="text-[15px] font-semibold tracking-tight leading-tight truncate">
              {t(lang, activeNav.zh, activeNav.en)}
            </h1>
            <p className="text-[11px] sb-muted truncate mt-0.5 hidden sm:block">
              {t(lang, activeNav.subZh, activeNav.subEn)}
            </p>
          </div>

          <div className="flex items-center gap-2.5 text-[12px] shrink-0">
            {/* Grouped live telemetry capsule */}
            <div
              className="hidden sm:inline-flex items-center gap-3 h-8 px-3 rounded-lg"
              style={{
                backgroundColor: "var(--sb-panel)",
                border: "1px solid var(--sb-border)",
                boxShadow: "inset 0 1px 0 var(--sb-specular)",
              }}
            >
              {cpuTemp != null && (
                <span className="inline-flex items-center gap-1.5">
                  <span
                    className="w-1.5 h-1.5 rounded-full"
                    style={{ backgroundColor: cpuTempColor }}
                  />
                  <span className="sb-muted text-[11px]">CPU</span>
                  <span className="sb-mono font-semibold text-[11.5px]" style={{ color: cpuTempColor }}>
                    {formatTemp(cpuTemp, tempUnit)}
                  </span>
                </span>
              )}
              {gpuTemp != null && (
                <span className="inline-flex items-center gap-1.5">
                  <span
                    className="w-1.5 h-1.5 rounded-full"
                    style={{ backgroundColor: gpuTempColor }}
                  />
                  <span className="sb-muted text-[11px]">GPU</span>
                  <span className="sb-mono font-semibold text-[11.5px]" style={{ color: gpuTempColor }}>
                    {formatTemp(gpuTemp, tempUnit)}
                  </span>
                </span>
              )}
              {(cpuTemp != null || gpuTemp != null) && (
                <span className="h-3.5 w-px" style={{ backgroundColor: "var(--sb-border)" }} />
              )}
              <span className="inline-flex items-center gap-1.5">
                <Activity className="w-3.5 h-3.5" style={{ color: "var(--sb-muted)" }} />
                <span className="sb-mono font-semibold text-[11.5px]">
                  {connected && status?.device.current_rpm != null
                    ? status.device.current_rpm
                    : "--"}
                </span>
                <span className="sb-muted text-[10px]">RPM</span>
              </span>
            </div>

            <span
              className="hidden md:inline-flex items-center h-8 px-2.5 rounded-lg text-[11.5px] font-medium truncate max-w-[160px]"
              style={{
                backgroundColor: status?.evaluation?.manual_override_active
                  ? "var(--sb-warn-soft)"
                  : "var(--sb-panel-2)",
                color: status?.evaluation?.manual_override_active
                  ? "var(--sb-warn)"
                  : "var(--sb-text-2)",
                border: `1px solid ${
                  status?.evaluation?.manual_override_active
                    ? "var(--sb-warn-border)"
                    : "var(--sb-border)"
                }`,
              }}
            >
              {activeModeLabel}
            </span>

            {isTauri() && (
              <button
                type="button"
                onClick={async () => {
                  const next = await api.toggleMiniWidget();
                  setWidgetVisible(next);
                }}
                className="inline-flex items-center gap-1.5 h-8 px-2.5 rounded-lg text-[11.5px] font-medium cursor-pointer transition-colors"
                style={
                  widgetVisible
                    ? {
                        backgroundColor: "var(--sb-accent-soft)",
                        color: "var(--sb-accent)",
                        border: "1px solid var(--sb-accent-border)",
                      }
                    : {
                        backgroundColor: "var(--sb-panel-2)",
                        color: "var(--sb-text-2)",
                        border: "1px solid var(--sb-border)",
                      }
                }
                title={t(lang, "打开或隐藏桌面悬浮迷你窗", "Toggle desktop mini widget")}
                aria-label={t(lang, "打开或隐藏桌面悬浮迷你窗", "Toggle desktop mini widget")}
                aria-pressed={widgetVisible}
              >
                <PictureInPicture2 className="w-3.5 h-3.5" />
                <span className="hidden lg:inline">{t(lang, "悬浮窗", "Widget")}</span>
              </button>
            )}

            {updateResult?.has_update && (
              <button
                type="button"
                onClick={() => setTab("settings")}
                className="inline-flex items-center h-8 px-2.5 rounded-lg text-[11.5px] font-semibold cursor-pointer"
                style={{
                  backgroundColor: "var(--sb-accent-soft)",
                  color: "var(--sb-accent)",
                  border: "1px solid var(--sb-accent-border)",
                }}
              >
                {t(lang, `新版本 v${updateResult.latest_version}`, `Update v${updateResult.latest_version}`)}
              </button>
            )}

            {!connected && (
              <button
                type="button"
                onClick={handleReconnect}
                disabled={reconnecting}
                className="sb-btn-secondary !h-8 !px-3 text-[11.5px]"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${reconnecting ? "animate-spin" : ""}`} />
                {t(lang, "重连", "Reconnect")}
              </button>
            )}
          </div>
        </header>

        {/* Scrollable Content Viewport */}
        <main className="flex-1 overflow-y-auto sb-scroll-viewport">
          <div className="px-6 py-5 max-w-[1320px] w-full mx-auto">
            {err && (
              <div
                className="mb-4 rounded-xl px-4 py-3 text-[12px]"
                style={{
                  backgroundColor: "var(--sb-danger-soft)",
                  border: "1px solid var(--sb-danger-border)",
                  color: "var(--sb-danger)",
                }}
              >
                {status
                  ? t(
                      lang,
                      "后台连接中断，数据可能已过期：",
                      "Background connection interrupted (data may be stale): ",
                    )
                  : t(
                      lang,
                      "无法连接后台服务：",
                      "Unable to connect to background engine: ",
                    )}
                {err}
              </div>
            )}

            {!status || !config ? (
              <LoadingSkeleton />
            ) : (
              <div key={tab} className="sb-view-enter">
                {tab === "dashboard" ? (
                  <DashboardView
                    status={status}
                    config={config}
                    lang={lang}
                    tempUnit={tempUnit}
                    historyCpu={historyCpu}
                    historyGpu={historyGpu}
                    historyCpuTemp={historyCpuTemp}
                    historyGpuTemp={historyGpuTemp}
                    historyRpm={historyRpm}
                    reconnecting={reconnecting}
                    conflictErr={conflictErr}
                    onDismissConflictErr={() => setConflictErr(null)}
                    onSaveConfig={handleSaveConfig}
                    onRefreshStatus={() => poll(true)}
                    onOverride={handleOverride}
                    onReconnect={handleReconnect}
                    onStopConflicts={handleStopConflicts}
                    onOpenSettings={() => setTab("settings")}
                    onOpenDeviceDiscovery={() => {
                      setScanTrigger((v) => v + 1);
                      setTab("settings");
                    }}
                    onNavigateTab={(next) => setTab(next)}
                    onRestartAsAdmin={() => api.restartAsAdmin()}
                  />
                ) : tab === "cooling" ? (
                  <CoolingView
                    config={config}
                    status={status}
                    onSaveConfig={handleSaveConfig}
                    onRefreshStatus={poll}
                  />
                ) : tab === "rules" ? (
                  <RulesView
                    config={config}
                    status={status}
                    onSaveConfig={handleSaveConfig}
                  />
                ) : tab === "lighting" ? (
                  <LightingScreenView
                    config={config}
                    status={status}
                    onSaveConfig={handleSaveConfig}
                    onSetRgb={handleSetRgb}
                    onSetLcd={handleSetLcd}
                  />
                ) : (
                  <SystemSettingsView
                    config={config}
                    status={status}
                    specs={specs}
                    onSaveConfig={handleSaveConfig}
                    onDeviceConnected={async () => {
                      const cfg = await api.getConfig().catch(() => null);
                      if (cfg) setConfig(cfg);
                      await poll();
                    }}
                    autoScanToken={scanTrigger}
                    onAutoScanHandled={() => setScanTrigger(0)}
                    updateResult={updateResult}
                    onUpdateResult={setUpdateResult}
                    isElevated={status.is_elevated ?? false}
                    onRestartAsAdmin={() => api.restartAsAdmin()}
                  />
                )}
              </div>
            )}
          </div>
        </main>
      </div>

      {/* Rule / Gear switch notification toast */}
      {switchToast && (
        <div
          key={switchToast.id}
          role="status"
          aria-live="polite"
          className="fixed bottom-4 right-4 z-50 rounded-xl pl-3 pr-2.5 py-2.5 flex items-center gap-3 max-w-[360px] sb-modal-panel overflow-hidden"
          style={{
            borderColor: "var(--sb-accent-border)",
          }}
        >
          <span
            className="w-1 self-stretch rounded-full shrink-0"
            style={{ backgroundColor: "var(--sb-accent)" }}
          />
          <div className="min-w-0 text-[12px] flex-1">
            <div className="font-semibold truncate">{switchToast.title}</div>
            <div className="sb-mono text-[11px] sb-muted truncate mt-0.5">{switchToast.detail}</div>
          </div>
          <button
            type="button"
            onClick={() => setSwitchToast(null)}
            className="w-6 h-6 rounded-md inline-flex items-center justify-center sb-muted hover:text-[var(--sb-text)] hover:bg-[var(--sb-panel-2)] cursor-pointer shrink-0 transition-colors"
            aria-label={t(lang, "关闭通知", "Dismiss notification")}
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}
    </div>
  );
}

export default App;
