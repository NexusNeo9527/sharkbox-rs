import { useCallback, useEffect, useRef, useState } from "react";
import {
  Activity,
  LayoutGrid,
  ListFilter,
  Monitor,
  PictureInPicture2,
  RefreshCw,
  Settings,
  SlidersHorizontal,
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
    <svg
      width="24"
      height="24"
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
      className="shrink-0"
    >
      <path
        d="M12 2L20.66 7V17L12 22L3.34 17V7L12 2Z"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinejoin="round"
        style={{ color: "var(--sb-text)" }}
      />
      <path
        d="M8.2 15.6L11.6 7.4L15.8 15.6L12.1 13.7L8.2 15.6Z"
        fill="currentColor"
        style={{ color: "var(--sb-accent)" }}
      />
    </svg>
  );
}

function LoadingSkeleton() {
  return (
    <div className="space-y-4">
      <div className="sb-surface p-6 h-[220px] flex gap-6 items-center">
        <div
          className="w-[172px] h-[156px] rounded-lg shrink-0"
          style={{ backgroundColor: "var(--sb-panel-2)" }}
        />
        <div className="flex-1 space-y-3">
          <div
            className="h-5 w-48 rounded"
            style={{ backgroundColor: "var(--sb-panel-2)" }}
          />
          <div
            className="h-3.5 w-72 rounded"
            style={{ backgroundColor: "var(--sb-panel-2)" }}
          />
          <div className="grid grid-cols-6 gap-2 pt-4">
            {Array.from({ length: 6 }).map((_, i) => (
              <div
                key={i}
                className="h-12 rounded-md"
                style={{ backgroundColor: "var(--sb-panel-2)" }}
              />
            ))}
          </div>
        </div>
      </div>
      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        <div
          className="sb-surface h-[132px]"
          style={{ backgroundColor: "var(--sb-panel)" }}
        />
        <div
          className="sb-surface h-[132px]"
          style={{ backgroundColor: "var(--sb-panel)" }}
        />
      </div>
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

  const [historyCpu, setHistoryCpu] = useState<number[]>([]);
  const [historyGpu, setHistoryGpu] = useState<number[]>([]);
  const [historyRpm, setHistoryRpm] = useState<number[]>([]);
  const lastTelemetryTsRef = useRef<number | null>(null);
  const lastEventTsRef = useRef<number | null>(null);
  const lastTargetRpmRef = useRef<number | null>(null);
  const configRef = useRef<AppConfig | null>(null);
  const toastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  configRef.current = config;

  const poll = useCallback(async () => {
    try {
      const s = await api.getStatus();
      setStatus(s);
      setErr(null);
      if (s.telemetry && s.telemetry.timestamp_ms !== lastTelemetryTsRef.current) {
        lastTelemetryTsRef.current = s.telemetry.timestamp_ms;
        const cpu = s.telemetry.cpu_load_pct;
        const gpu = s.telemetry.gpu_load_pct ?? 0;
        const rpm = s.device.current_rpm ?? 0;
        setHistoryCpu((prev) => [...prev.slice(-59), cpu]);
        setHistoryGpu((prev) => [...prev.slice(-59), gpu]);
        setHistoryRpm((prev) => [...prev.slice(-59), rpm]);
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
      setErr(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    api.getConfig().then(setConfig).catch(() => {});
    api.getSpecs().then(setSpecs).catch(() => {});
    api.checkForUpdates().then(setUpdateResult).catch(() => {});
    if (isTauri()) {
      api.isMiniWidgetVisible().then(setWidgetVisible).catch(() => {});
    }
    poll();
    const timer = setInterval(poll, 400);
    const widgetTimer = isTauri()
      ? setInterval(() => {
          api.isMiniWidgetVisible().then(setWidgetVisible).catch(() => {});
        }, 1500)
      : null;
    return () => {
      clearInterval(timer);
      if (widgetTimer) clearInterval(widgetTimer);
      if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    };
  }, [poll]);

  const lang = config?.general.language ?? "zh-CN";
  const theme = config?.general.theme ?? "dark";
  const tempUnit = config?.general.temp_unit ?? "C";

  const handleSaveConfig = async (cfg: AppConfig) => {
    const saved = await api.saveConfig(cfg);
    setConfig(saved);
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
    await api.stopConflicts();
    await api.reconnectDevice().catch(() => {});
    await poll();
  };

  const handleSetRgb = async (sw?: boolean, effect?: RgbEffectConfig) => {
    await api.setRgbDirect(sw, effect);
    await poll();
  };

  const handleSetLcd = async (on: boolean) => {
    await api.setLcdDirect(on);
    await poll();
  };

  const navItems: { id: Tab; icon: typeof LayoutGrid; zh: string; en: string }[] = [
    { id: "dashboard", icon: LayoutGrid, zh: "概览", en: "Overview" },
    { id: "cooling", icon: SlidersHorizontal, zh: "温控曲线", en: "Fan Curves" },
    { id: "rules", icon: ListFilter, zh: "程序规则", en: "App Rules" },
    { id: "lighting", icon: Monitor, zh: "灯效与屏幕", en: "RGB & LCD" },
    { id: "settings", icon: Settings, zh: "系统设置", en: "Settings" },
  ];

  const activeNav = navItems.find((n) => n.id === tab) ?? navItems[0];
  const connected = status?.device.connected ?? false;
  const activeModeLabel = status?.evaluation?.manual_override_active
    ? t(lang, "手动接管", "Manual")
    : status?.evaluation?.winning_rule_name ?? t(lang, "默认曲线", "Auto");

  return (
    <div
      className={`h-screen overflow-hidden flex ${theme === "light" ? "theme-light" : ""}`}
      style={{ backgroundColor: "var(--sb-bg)", color: "var(--sb-text)" }}
    >
      {/* Sidebar */}
      <aside
        className="w-[216px] shrink-0 h-full flex flex-col justify-between p-3.5"
        style={{
          backgroundColor: "var(--sb-sidebar)",
          borderRight: "1px solid var(--sb-border)",
        }}
      >
        <div className="space-y-6">
          <div className="flex items-center gap-2.5 px-2 pt-1.5">
            <SharkBoxMark />
            <div className="flex items-center gap-1.5 min-w-0">
              <span className="text-[14px] font-semibold tracking-tight truncate">
                SharkBox
              </span>
              <span
                className="sb-mono text-[10px] font-medium px-1.5 py-0.5 rounded"
                style={{
                  backgroundColor: "var(--sb-panel-2)",
                  color: "var(--sb-text-2)",
                  border: "1px solid var(--sb-border)",
                }}
              >
                RS
              </span>
            </div>
          </div>

          <nav className="space-y-0.5" aria-label="Main navigation">
            {navItems.map((item) => {
              const Icon = item.icon;
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  onClick={() => setTab(item.id)}
                  className={`sb-nav-item ${active ? "is-active" : ""}`}
                >
                  <span className="flex items-center gap-2.5 truncate">
                    <Icon
                      className="w-4 h-4 shrink-0"
                      style={{ color: active ? "var(--sb-accent)" : "var(--sb-muted)" }}
                    />
                    <span className="truncate">{t(lang, item.zh, item.en)}</span>
                  </span>
                  {active && (
                    <span
                      className="w-1.5 h-1.5 rounded-full shrink-0"
                      style={{ backgroundColor: "var(--sb-accent)" }}
                    />
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        {/* Bottom hardware status summary */}
        <div
          className="rounded-md p-3 space-y-2"
          style={{
            backgroundColor: "var(--sb-panel)",
            border: "1px solid var(--sb-border)",
          }}
        >
          <div className="flex items-center justify-between text-[12px] gap-2">
            <span className="flex items-center gap-1.5 font-medium min-w-0">
              <span
                className="w-1.5 h-1.5 rounded-full shrink-0"
                style={{
                  backgroundColor: connected ? "var(--sb-accent)" : "var(--sb-danger)",
                }}
              />
              <span className="truncate">
                {status?.device.transport?.device_name ||
                  (status?.device.model === "Brb03"
                    ? "BRB03"
                    : status?.device.model === "GenericJieLi"
                      ? "JieLi Cooler"
                      : status?.device.model === "Brb02"
                        ? "BRB02"
                        : t(lang, "散热器", "Cooler"))}
              </span>
            </span>
            <span
              className="text-[11px] font-medium"
              style={{
                color: connected ? "var(--sb-accent)" : "var(--sb-danger)",
              }}
            >
              {connected ? t(lang, "在线", "Online") : t(lang, "离线", "Offline")}
            </span>
          </div>
          <div
            className="pt-2 flex items-center justify-between text-[11px]"
            style={{ borderTop: "1px solid var(--sb-border)" }}
          >
            <span className="sb-mono font-medium" style={{ color: "var(--sb-text)" }}>
              {connected && status?.device.current_rpm != null
                ? `${status.device.current_rpm} RPM`
                : "-- RPM"}
            </span>
            <span className="sb-mono sb-muted">
              {status?.device.transport_kind === "Usb" ? "USB" : "BLE"}
              {status?.device.firmware_version ? ` · v${status.device.firmware_version}` : ""}
            </span>
          </div>
        </div>
      </aside>

      {/* Main Column */}
      <div className="flex-1 flex flex-col min-w-0 h-full overflow-hidden">
        {/* Top Utility Bar */}
        <header
          className="h-12 shrink-0 z-20 px-6 flex items-center justify-between gap-4"
          style={{
            backgroundColor: "var(--sb-bg)",
            borderBottom: "1px solid var(--sb-border)",
          }}
        >
          <div className="flex items-center gap-2 min-w-0">
            <h1 className="text-[14px] font-semibold tracking-tight truncate">
              {t(lang, activeNav.zh, activeNav.en)}
            </h1>
          </div>

          <div className="flex items-center gap-3 text-[12px] shrink-0">
            {status?.telemetry?.cpu_temp_c != null && (
              <span className="hidden sm:inline-flex items-center gap-1.5 sb-text-2">
                <span className="sb-muted">CPU</span>
                <span
                  className="sb-mono font-medium"
                  style={{
                    color:
                      status.telemetry.cpu_temp_c >= 85
                        ? "var(--sb-danger)"
                        : status.telemetry.cpu_temp_c >= 72
                          ? "var(--sb-warn)"
                          : "var(--sb-accent)",
                  }}
                >
                  {formatTemp(status.telemetry.cpu_temp_c, tempUnit)}
                </span>
              </span>
            )}
            {status?.telemetry?.gpu_temp_c != null && (
              <span className="hidden sm:inline-flex items-center gap-1.5 sb-text-2">
                <span className="sb-muted">GPU</span>
                <span
                  className="sb-mono font-medium"
                  style={{
                    color:
                      status.telemetry.gpu_temp_c >= 80
                        ? "var(--sb-danger)"
                        : status.telemetry.gpu_temp_c >= 70
                          ? "var(--sb-warn)"
                          : "var(--sb-text)",
                  }}
                >
                  {formatTemp(status.telemetry.gpu_temp_c, tempUnit)}
                </span>
              </span>
            )}
            <span
              className="hidden sm:inline-block h-3.5 w-px"
              style={{ backgroundColor: "var(--sb-border)" }}
            />
            <span className="hidden sm:inline-flex items-center gap-1.5 sb-text-2">
              <Activity className="w-3.5 h-3.5" style={{ color: "var(--sb-muted)" }} />
              <span className="sb-mono font-medium" style={{ color: "var(--sb-text)" }}>
                {connected && status?.device.current_rpm != null
                  ? status.device.current_rpm
                  : "--"}
              </span>
              <span className="sb-muted text-[11px]">RPM</span>
            </span>
            <span
              className="hidden md:inline-flex items-center h-6 px-2 rounded text-[11px] font-medium truncate max-w-[160px]"
              style={{
                backgroundColor: "var(--sb-panel-2)",
                color: "var(--sb-text-2)",
                border: "1px solid var(--sb-border)",
              }}
            >
              {activeModeLabel}
            </span>
            {isTauri() && (
              <button
                onClick={async () => {
                  const next = await api.toggleMiniWidget();
                  setWidgetVisible(next);
                }}
                className="inline-flex items-center gap-1 h-6 px-2 rounded text-[11px] font-medium cursor-pointer"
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
              >
                <PictureInPicture2 className="w-3 h-3" />
                <span className="hidden lg:inline">{t(lang, "悬浮窗", "Widget")}</span>
              </button>
            )}
            {updateResult?.has_update && (
              <button
                onClick={() => setTab("settings")}
                className="inline-flex items-center h-6 px-2 rounded text-[11px] font-medium cursor-pointer"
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
                onClick={handleReconnect}
                disabled={reconnecting}
                className="sb-btn-secondary !h-7 !px-2.5 text-[11px]"
              >
                <RefreshCw className={`w-3 h-3 ${reconnecting ? "animate-spin" : ""}`} />
                {t(lang, "重连", "Reconnect")}
              </button>
            )}
          </div>
        </header>

        {/* Scrollable Content Viewport */}
        <main className="flex-1 overflow-y-auto">
          <div className="px-6 py-5 max-w-[1280px] w-full mx-auto">
          {err && !status && (
            <div
              className="mb-4 rounded-lg px-4 py-3 text-[12px]"
              style={{
                backgroundColor: "var(--sb-danger-soft)",
                border: "1px solid var(--sb-danger-border)",
                color: "var(--sb-danger)",
              }}
            >
              {t(lang, "无法连接后台服务：", "Unable to connect to background engine: ")}
              {err}
            </div>
          )}

          {!status || !config ? (
            <LoadingSkeleton />
          ) : tab === "dashboard" ? (
            <DashboardView
              status={status}
              config={config}
              lang={lang}
              tempUnit={tempUnit}
              historyCpu={historyCpu}
              historyGpu={historyGpu}
              historyRpm={historyRpm}
              onSaveConfig={handleSaveConfig}
              onRefreshStatus={poll}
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
              updateResult={updateResult}
              onUpdateResult={setUpdateResult}
              isElevated={status.is_elevated ?? false}
              onRestartAsAdmin={() => api.restartAsAdmin()}
            />
          )}
          </div>
        </main>
      </div>

      {/* Rule / Gear switch notification toast */}
      {switchToast && (
        <div
          key={switchToast.id}
          className="fixed bottom-4 right-4 z-50 rounded-lg px-3.5 py-2.5 flex items-center gap-3 shadow-lg max-w-[340px]"
          style={{
            backgroundColor: "var(--sb-panel)",
            border: "1px solid var(--sb-accent-border)",
            color: "var(--sb-text)",
          }}
        >
          <span
            className="w-2 h-2 rounded-full shrink-0"
            style={{ backgroundColor: "var(--sb-accent)" }}
          />
          <div className="min-w-0 text-[12px]">
            <div className="font-medium truncate">{switchToast.title}</div>
            <div className="sb-mono text-[11px] sb-muted truncate">{switchToast.detail}</div>
          </div>
          <button
            onClick={() => setSwitchToast(null)}
            className="w-5 h-5 rounded inline-flex items-center justify-center sb-muted hover:opacity-100 opacity-70 cursor-pointer shrink-0"
            aria-label="Dismiss notification"
          >
            <X className="w-3 h-3" />
          </button>
        </div>
      )}
    </div>
  );
}

export default App;
