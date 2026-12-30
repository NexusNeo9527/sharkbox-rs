import React, { useEffect, useState } from "react";
import {
  Bluetooth,
  Check,
  Copy,
  Cpu,
  Download,
  ExternalLink,
  HardDrive,
  MemoryStick,
  Monitor,
  RefreshCw,
  Save,
  Search,
  Shield,
  ShieldCheck,
  Thermometer,
  Upload,
  Usb,
  X,
} from "lucide-react";
import type {
  AppConfig,
  DiscoveredCooler,
  DriverDescriptor,
  EngineStatus,
  HardwareSpecs,
  TransportPreference,
  UpdateCheckResult,
} from "../lib/types";
import { api, isTauri } from "../lib/api";
import { playSwitchChime } from "../lib/chime";
import { t } from "../lib/i18n";
import { SelectField, Switch } from "./ui";

interface Props {
  config: AppConfig;
  status: EngineStatus;
  specs: HardwareSpecs | null;
  onSaveConfig: (cfg: AppConfig) => Promise<void>;
  onDeviceConnected: () => Promise<void>;
  autoScanToken?: number;
  onAutoScanHandled?: () => void;
  updateResult: UpdateCheckResult | null;
  onUpdateResult: (res: UpdateCheckResult | null) => void;
  isElevated: boolean;
  onRestartAsAdmin: () => Promise<{ ok: boolean }>;
}

export const SystemSettingsView: React.FC<Props> = ({
  config,
  status,
  specs,
  onSaveConfig,
  onDeviceConnected,
  autoScanToken = 0,
  onAutoScanHandled,
  updateResult,
  onUpdateResult,
  isElevated,
  onRestartAsAdmin,
}) => {
  const lang = config.general.language;
  const [draft, setDraft] = useState<AppConfig>(config);
  const [saved, setSaved] = useState(false);
  const [saveErr, setSaveErr] = useState<string | null>(null);
  const [savingGeneral, setSavingGeneral] = useState(false);
  const savedTimerRef = React.useRef<ReturnType<typeof setTimeout> | null>(null);
  const [elevating, setElevating] = useState(false);
  const [diagCopied, setDiagCopied] = useState(false);
  const [diagBusy, setDiagBusy] = useState(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateErr, setUpdateErr] = useState<string | null>(null);

  const [drivers, setDrivers] = useState<DriverDescriptor[]>([]);
  const [scanningCoolers, setScanningCoolers] = useState(false);
  const [scanHasRun, setScanHasRun] = useState(false);
  const [discovered, setDiscovered] = useState<DiscoveredCooler[]>([]);
  const [connectingId, setConnectingId] = useState<string | null>(null);
  const [connectErr, setConnectErr] = useState<string | null>(null);
  const [copiedFpId, setCopiedFpId] = useState<string | null>(null);
  const [subTab, setSubTab] = useState<"devices" | "preferences" | "updates">("devices");
  const [pendingImport, setPendingImport] = useState<{
    fileName: string;
    config: AppConfig;
  } | null>(null);
  const dirtyRef = React.useRef(false);

  const handleScanCoolers = async () => {
    setScanningCoolers(true);
    setConnectErr(null);
    try {
      const list = await api.discoverCoolers(4);
      setDiscovered(list);
      setScanHasRun(true);
    } catch (e) {
      setConnectErr(e instanceof Error ? e.message : String(e));
    } finally {
      setScanningCoolers(false);
    }
  };

  const handleConnectDiscovered = async (dev: DiscoveredCooler) => {
    setConnectingId(dev.id);
    setConnectErr(null);
    try {
      await api.connectDevice(dev.id, true);
      await onDeviceConnected();
      setDiscovered((prev) =>
        prev.map((item) => ({ ...item, connected: item.id === dev.id })),
      );
    } catch (e) {
      setConnectErr(e instanceof Error ? e.message : String(e));
    } finally {
      setConnectingId(null);
    }
  };

  const handleCopyFingerprint = async (dev: DiscoveredCooler) => {
    await navigator.clipboard.writeText(dev.fingerprint_summary);
    setCopiedFpId(dev.id);
    setTimeout(() => setCopiedFpId(null), 1800);
  };

  useEffect(() => {
    api.listDrivers().then(setDrivers).catch(() => {});
  }, []);

  useEffect(() => {
    if (autoScanToken > 0) {
      setSubTab("devices");
      void handleScanCoolers();
      setTimeout(() => {
        document
          .getElementById("cooler-discovery-section")
          ?.scrollIntoView({ behavior: "smooth", block: "start" });
      }, 50);
      onAutoScanHandled?.();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [autoScanToken]);

  const handleCopyDiagnostics = async () => {
    setDiagBusy(true);
    try {
      const data = await api.getDiagnostics();
      await navigator.clipboard.writeText(JSON.stringify(data, null, 2));
      setDiagCopied(true);
      setTimeout(() => setDiagCopied(false), 1800);
    } finally {
      setDiagBusy(false);
    }
  };

  const handleExportDiagnostics = async () => {
    setDiagBusy(true);
    try {
      const data = await api.getDiagnostics();
      const blob = new Blob([JSON.stringify(data, null, 2)], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "sharkbox-rs-diagnostics.json";
      a.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } finally {
      setDiagBusy(false);
    }
  };

  const handleCheckUpdate = async () => {
    setCheckingUpdate(true);
    setUpdateErr(null);
    try {
      const res = await api.checkForUpdates();
      onUpdateResult(res);
    } catch (e) {
      setUpdateErr(e instanceof Error ? e.message : String(e));
    } finally {
      setCheckingUpdate(false);
    }
  };

  const dirty = JSON.stringify(draft) !== JSON.stringify(config);
  dirtyRef.current = dirty;

  useEffect(() => {
    if (!dirtyRef.current) {
      setDraft(config);
    }
  }, [config]);

  useEffect(() => {
    return () => {
      if (savedTimerRef.current) clearTimeout(savedTimerRef.current);
    };
  }, []);

  const showSaved = () => {
    setSaved(true);
    if (savedTimerRef.current) clearTimeout(savedTimerRef.current);
    savedTimerRef.current = setTimeout(() => setSaved(false), 1800);
  };

  const applyGeneralPatch = async (patch: Partial<AppConfig["general"]>) => {
    if (savingGeneral) return;
    const prev = draft;
    const next: AppConfig = {
      ...draft,
      general: { ...draft.general, ...patch },
    };
    setDraft(next);
    setSaveErr(null);
    setSavingGeneral(true);
    try {
      await onSaveConfig(next);
      showSaved();
    } catch (e) {
      setDraft(prev);
      setSaveErr(e instanceof Error ? e.message : String(e));
    } finally {
      setSavingGeneral(false);
    }
  };

  const handleSave = async () => {
    setSaveErr(null);
    try {
      await onSaveConfig(draft);
      showSaved();
    } catch (e) {
      setSaveErr(e instanceof Error ? e.message : String(e));
    }
  };

  const handleExport = () => {
    const blob = new Blob([JSON.stringify(config, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "sharkbox-rs-config.json";
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  };

  const handleImport = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    setSaveErr(null);
    try {
      const text = await file.text();
      const parsed = JSON.parse(text) as AppConfig;
      if (
        !parsed ||
        typeof parsed !== "object" ||
        !parsed.general ||
        !Array.isArray(parsed.curves) ||
        !Array.isArray(parsed.rules)
      ) {
        throw new Error(
          t(lang, "配置文件结构无效，缺少必要字段。", "Invalid config JSON structure."),
        );
      }
      setPendingImport({ fileName: file.name, config: parsed });
    } catch (err) {
      setSaveErr(err instanceof Error ? err.message : String(err));
    }
  };

  const handleConfirmImport = async () => {
    if (!pendingImport) return;
    setSaveErr(null);
    try {
      await onSaveConfig(pendingImport.config);
      setDraft(pendingImport.config);
      setPendingImport(null);
      showSaved();
    } catch (err) {
      setSaveErr(err instanceof Error ? err.message : String(err));
    }
  };

  const startupNeedsAdmin = (draft.general.launch_as_admin ?? false) && !isElevated;
  const canToggleStartup = !(draft.general.launch_on_startup && startupNeedsAdmin);
  const canToggleLaunchAsAdmin = draft.general.launch_on_startup && isElevated;
  const canToggleStartMinimized = draft.general.launch_on_startup && !startupNeedsAdmin;

  return (
    <div className="space-y-4">
      {/* Sub-tab Navigation & Toolbar */}
      <div
        className="sticky -top-5 z-20 -mx-6 px-6 pt-3 pb-2.5 backdrop-blur-md space-y-2"
        style={{
          backgroundColor: "color-mix(in srgb, var(--sb-bg) 88%, transparent)",
          borderBottom: "1px solid var(--sb-border)",
        }}
      >
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div
            className="inline-flex flex-wrap items-center p-0.5 rounded-lg gap-0.5"
            style={{
              backgroundColor: "var(--sb-panel-2)",
              border: "1px solid var(--sb-border)",
            }}
          >
            {(
              [
                ["devices", t(lang, "硬件与设备", "Hardware & Devices"), Cpu],
                ["preferences", t(lang, "偏好设置", "Preferences"), Shield],
                ["updates", t(lang, "备份与更新", "Backup & Updates"), RefreshCw],
              ] as const
            ).map(([id, label, Icon]) => {
              const active = subTab === id;
              return (
                <button
                  key={id}
                  type="button"
                  aria-pressed={active}
                  onClick={() => setSubTab(id)}
                  className="h-7 px-3 rounded-md text-[12px] font-medium cursor-pointer transition-colors inline-flex items-center gap-1.5"
                  style={
                    active
                      ? {
                          backgroundColor: "var(--sb-panel)",
                          color: "var(--sb-text)",
                          border: "1px solid var(--sb-border-strong)",
                          boxShadow: "inset 0 1px 0 var(--sb-specular)",
                        }
                      : { color: "var(--sb-text-2)", border: "1px solid transparent" }
                  }
                >
                  <Icon
                    className="w-3.5 h-3.5"
                    style={{ color: active ? "var(--sb-accent)" : "var(--sb-muted)" }}
                  />
                  {label}
                </button>
              );
            })}
          </div>
          <div className="flex items-center gap-2">
            {savingGeneral && (
              <span className="text-[11px] sb-muted">
                {t(lang, "保存中...", "Saving...")}
              </span>
            )}
            {dirty && !saved && !savingGeneral && (
              <span className="text-[11px]" style={{ color: "var(--sb-warn)" }}>
                {t(lang, "有未保存修改", "Unsaved")}
              </span>
            )}
            <button onClick={handleExport} className="sb-btn-secondary">
              <Download className="w-3.5 h-3.5" />
              {t(lang, "导出", "Export")}
            </button>
            <label className="sb-btn-secondary cursor-pointer">
              <Upload className="w-3.5 h-3.5" />
              {t(lang, "导入", "Import")}
              <input type="file" accept=".json" onChange={handleImport} className="hidden" />
            </label>
            <button
              onClick={handleSave}
              disabled={savingGeneral}
              className={dirty || saved ? "sb-btn-primary" : "sb-btn-secondary"}
            >
              {saved ? <Check className="w-3.5 h-3.5" /> : <Save className="w-3.5 h-3.5" />}
              {saved ? t(lang, "已保存", "Saved") : t(lang, "保存设置", "Save")}
            </button>
          </div>
        </div>
        {saveErr && (
          <div
            role="alert"
            className="rounded-md px-3 py-2 text-[12px]"
            style={{
              backgroundColor: "var(--sb-danger-soft)",
              border: "1px solid var(--sb-danger-border)",
              color: "var(--sb-danger)",
            }}
          >
            {saveErr}
          </div>
        )}
      </div>

      {pendingImport && (
        <div
          className="rounded-xl px-4 py-3 flex flex-wrap items-center justify-between gap-3 text-[12px]"
          style={{
            backgroundColor: "var(--sb-warn-soft)",
            border: "1px solid var(--sb-warn-border)",
          }}
        >
          <span className="min-w-0">
            {t(
              lang,
              `即将导入「${pendingImport.fileName}」（${pendingImport.config.rules.length} 条规则 / ${pendingImport.config.curves.length} 条曲线），将覆盖当前配置。`,
              `Import "${pendingImport.fileName}" (${pendingImport.config.rules.length} rules / ${pendingImport.config.curves.length} curves)? This overwrites current settings.`,
            )}
          </span>
          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={() => setPendingImport(null)}
              className="sb-btn-secondary !h-7 !px-2.5 text-[11.5px]"
            >
              {t(lang, "取消", "Cancel")}
            </button>
            <button
              type="button"
              onClick={() => void handleConfirmImport()}
              className="sb-btn-primary !h-7 !px-2.5 text-[11.5px]"
            >
              {t(lang, "确认覆盖导入", "Confirm Import")}
            </button>
          </div>
        </div>
      )}

      {subTab === "devices" && (
      <>
      {/* Hardware Profile Matrix */}
      <section className="sb-surface overflow-hidden">
        <div
          className="px-4 h-9 flex items-center text-[11px] font-medium sb-muted"
          style={{
            backgroundColor: "var(--sb-panel-2)",
            borderBottom: "1px solid var(--sb-border)",
          }}
        >
          {t(lang, "硬件概览", "Hardware Profile")}
        </div>

        {specs ? (
          <div className="sb-hairline-grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3">
            <div className="p-4 min-w-0 flex items-start gap-3" style={{ backgroundColor: "var(--sb-panel)" }}>
              <span className="sb-icon-badge mt-0.5">
                <Monitor className="w-3.5 h-3.5" />
              </span>
              <div className="min-w-0">
                <div className="text-[11px] sb-muted">{t(lang, "主机 / 系统", "Host / OS")}</div>
                <div className="text-[13px] font-semibold mt-1 truncate">
                  {specs.hostname} · {specs.os_name}
                </div>
              </div>
            </div>
            <div className="p-4 min-w-0 flex items-start gap-3" style={{ backgroundColor: "var(--sb-panel)" }}>
              <span
                className="sb-icon-badge mt-0.5"
                style={{
                  color: "var(--sb-accent)",
                  backgroundColor: "var(--sb-accent-soft)",
                  borderColor: "var(--sb-accent-border)",
                }}
              >
                <Cpu className="w-3.5 h-3.5" />
              </span>
              <div className="min-w-0">
                <div className="text-[11px] sb-muted">{t(lang, "处理器", "Processor")}</div>
                <div className="text-[13px] font-semibold mt-1 truncate">
                  {specs.cpu_brand}
                  <span className="sb-mono sb-muted text-[11px] font-normal ml-1.5">
                    {specs.cpu_cores}T
                  </span>
                </div>
              </div>
            </div>
            <div className="p-4 min-w-0 flex items-start gap-3" style={{ backgroundColor: "var(--sb-panel)" }}>
              <span
                className="sb-icon-badge mt-0.5"
                style={{
                  color: "var(--sb-cyan)",
                  backgroundColor: "var(--sb-cyan-soft)",
                  borderColor: "var(--sb-cyan-border)",
                }}
              >
                <Thermometer className="w-3.5 h-3.5" />
              </span>
              <div className="min-w-0">
                <div className="text-[11px] sb-muted">{t(lang, "显卡", "Graphics")}</div>
                <div
                  className="text-[13px] font-semibold mt-1 truncate"
                  title={specs.gpu_name ?? undefined}
                >
                  {specs.gpu_name ?? t(lang, "未检测到", "N/A")}
                  {specs.gpu_vram_mb ? (
                    <span className="sb-mono sb-muted text-[11px] font-normal ml-1.5">
                      {specs.gpu_vram_mb} MB
                    </span>
                  ) : null}
                </div>
                {specs.gpu_driver && (
                  <div className="sb-mono text-[10px] sb-muted mt-0.5">
                    {t(lang, "驱动", "Driver")} {specs.gpu_driver}
                  </div>
                )}
              </div>
            </div>
            <div className="p-4 min-w-0 flex items-start gap-3" style={{ backgroundColor: "var(--sb-panel)" }}>
              <span className="sb-icon-badge mt-0.5">
                <MemoryStick className="w-3.5 h-3.5" />
              </span>
              <div className="min-w-0">
                <div className="text-[11px] sb-muted">{t(lang, "内存容量", "Memory")}</div>
                <div className="sb-mono text-[13.5px] font-semibold mt-1">
                  {specs.mem_total_gb.toFixed(1)} GB
                </div>
              </div>
            </div>
            <div
              className="p-4 min-w-0 sm:col-span-2 lg:col-span-2 flex items-start gap-3"
              style={{ backgroundColor: "var(--sb-panel)" }}
            >
              <span className="sb-icon-badge mt-0.5">
                <HardDrive className="w-3.5 h-3.5" />
              </span>
              <div className="flex-1 min-w-0">
                <div className="text-[11px] sb-muted mb-2.5">
                  {t(lang, "磁盘卷", "Storage Volumes")}
                </div>
                <div className="grid grid-cols-[repeat(auto-fit,minmax(150px,1fr))] gap-4">
                  {specs.disks.map((d) => {
                    const used = d.total_gb - d.available_gb;
                    const pct = d.total_gb > 0 ? Math.min(100, (used / d.total_gb) * 100) : 0;
                    const label =
                      d.total_gb < 1
                        ? `${Math.round(used * 1024)}/${Math.round(d.total_gb * 1024)} MB`
                        : `${used.toFixed(0)}/${d.total_gb.toFixed(0)} GB`;
                    return (
                      <div key={d.mount_point} className="space-y-1.5 min-w-0">
                        <div className="flex items-center justify-between gap-2 text-[11px] sb-mono whitespace-nowrap">
                          <span className="font-semibold shrink-0">{d.mount_point}</span>
                          <span className="sb-muted">{label}</span>
                        </div>
                        <div
                          className="h-1.5 rounded-full overflow-hidden"
                          style={{ backgroundColor: "var(--sb-track)" }}
                        >
                          <div
                            className="h-full rounded-full"
                            style={{
                              width: `${pct}%`,
                              backgroundColor: pct >= 90 ? "var(--sb-warn)" : "var(--sb-text-2)",
                            }}
                          />
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          </div>
        ) : (
          <div className="p-6 text-[12px] sb-muted">{t(lang, "加载中...", "Loading...")}</div>
        )}
      </section>

      {/* Multi-Brand Cooler Discovery & Driver Registry */}
      <section id="cooler-discovery-section" className="sb-surface overflow-hidden">
        <div
          className="px-4 h-10 flex flex-wrap items-center justify-between gap-2"
          style={{
            backgroundColor: "var(--sb-panel-2)",
            borderBottom: "1px solid var(--sb-border)",
          }}
        >
          <div className="flex items-center gap-2 min-w-0">
            <span className="text-[11px] font-medium sb-muted">
              {t(lang, "多品牌散热器连接与设备探测", "Multi-Brand Cooler Discovery")}
            </span>
          </div>
          <button
            onClick={handleScanCoolers}
            disabled={scanningCoolers}
            className="sb-btn-primary !h-7 !px-3 text-[11px]"
          >
            {scanningCoolers ? (
              <RefreshCw className="w-3 h-3 animate-spin" />
            ) : (
              <Search className="w-3 h-3" />
            )}
            {scanningCoolers
              ? t(lang, "扫描中 (约 4 秒)...", "Scanning...")
              : t(lang, "扫描周边散热器", "Scan Coolers")}
          </button>
        </div>

        <div className="p-4 space-y-3">
          {/* Active Drivers & Preferred Device */}
          <div className="flex flex-wrap items-center justify-between gap-2 text-[11.5px]">
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="sb-muted">{t(lang, "已加载协议驱动：", "Drivers: ")}</span>
              {drivers.map((drv) => (
                <span
                  key={drv.id}
                  title={drv.description}
                  className="sb-mono text-[10.5px] px-2 h-5 inline-flex items-center rounded sb-text-2"
                  style={{
                    backgroundColor: "var(--sb-panel-2)",
                    border: "1px solid var(--sb-border)",
                  }}
                >
                  {drv.brand} · {drv.id}
                </span>
              ))}
            </div>
            {config.general.preferred_device_id && (
              <button
                onClick={async () => {
                  const next = {
                    ...config,
                    general: { ...config.general, preferred_device_id: null },
                  };
                  setDraft(next);
                  await onSaveConfig(next);
                }}
                className="sb-btn-secondary !h-6 !px-2 text-[11px]"
              >
                <X className="w-3 h-3" />
                {t(lang, "清除锁定设备", "Clear Pinned Device")}
              </button>
            )}
          </div>

          {connectErr && (
            <div
              className="rounded-md px-3 py-2 text-[12px]"
              style={{
                backgroundColor: "var(--sb-danger-soft)",
                border: "1px solid var(--sb-danger-border)",
                color: "var(--sb-danger)",
              }}
            >
              {connectErr}
            </div>
          )}

          {discovered.length > 0 ? (
            <div className="divide-y divide-[var(--sb-border)] rounded-md border border-[var(--sb-border)] overflow-hidden">
              {discovered.map((dev) => {
                const activeDevId = (status.device.transport?.device_id ?? "").toLowerCase();
                const normId = dev.id.replace(/^usb:|^ble:id:/, "").toLowerCase();
                const isAddrMatch =
                  dev.id.startsWith("ble:addr:") &&
                  activeDevId.includes(dev.id.slice("ble:addr:".length).split(":")[0].toLowerCase());
                const isActive =
                  status.device.connected &&
                  (dev.connected || (activeDevId !== "" && (activeDevId === normId || isAddrMatch)));
                const caps = dev.capabilities;
                return (
                  <div
                    key={dev.id}
                    className="p-3 flex flex-wrap items-center justify-between gap-3"
                    style={{
                      backgroundColor: isActive ? "var(--sb-accent-soft)" : "var(--sb-panel)",
                    }}
                  >
                    <div className="min-w-0 space-y-1">
                      <div className="flex flex-wrap items-center gap-2">
                        {dev.transport_kind === "Usb" ? (
                          <Usb className="w-3.5 h-3.5 shrink-0 sb-text-2" />
                        ) : (
                          <Bluetooth className="w-3.5 h-3.5 shrink-0 sb-text-2" />
                        )}
                        <span className="text-[13px] font-medium truncate">{dev.name}</span>
                        <span
                          className="text-[10px] px-1.5 h-5 inline-flex items-center rounded sb-text-2"
                          style={{
                            backgroundColor: "var(--sb-panel-2)",
                            border: "1px solid var(--sb-border)",
                          }}
                        >
                          {dev.brand}
                        </span>
                        <span
                          className="text-[10px] px-1.5 h-5 inline-flex items-center rounded font-medium"
                          style={
                            dev.supported
                              ? {
                                  backgroundColor: "var(--sb-accent-soft)",
                                  color: "var(--sb-accent)",
                                  border: "1px solid var(--sb-accent-border)",
                                }
                              : {
                                  backgroundColor: "var(--sb-warn-soft)",
                                  color: "var(--sb-warn)",
                                  border: "1px solid var(--sb-warn-border)",
                                }
                          }
                        >
                          {dev.supported
                            ? t(lang, "已支持", "Supported")
                            : t(lang, "待适配候选", "Candidate")}
                        </span>
                      </div>

                      <div className="flex flex-wrap items-center gap-2 text-[11px] sb-mono sb-muted">
                        <span>{dev.transport_kind === "Usb" ? "USB HID" : "BLE"}</span>
                        {dev.usb_vid != null && dev.usb_pid != null && (
                          <span>
                            VID 0x{dev.usb_vid.toString(16).toUpperCase().padStart(4, "0")} · PID 0x
                            {dev.usb_pid.toString(16).toUpperCase().padStart(4, "0")}
                          </span>
                        )}
                        {dev.usb_usage_page != null && (
                          <span>UP 0x{dev.usb_usage_page.toString(16).toUpperCase()}</span>
                        )}
                        {dev.manufacturer && <span>{dev.manufacturer}</span>}
                        {dev.rssi != null && <span>{dev.rssi} dBm</span>}
                        {caps && (
                          <span className="font-sans sb-text-2">
                            {[
                              t(lang, "调速", "PWM"),
                              caps.supports_rpm_readback ? t(lang, "测速", "RPM") : null,
                              caps.supports_rgb ? "RGB" : null,
                              caps.supports_lcd ? "LCD" : null,
                            ]
                              .filter(Boolean)
                              .join(" / ")}
                          </span>
                        )}
                      </div>
                      {!dev.supported && dev.service_uuids.length > 0 && (
                        <div className="text-[10.5px] sb-mono sb-muted truncate max-w-full">
                          UUID: {dev.service_uuids.join(", ")}
                        </div>
                      )}
                    </div>

                    <div className="flex items-center gap-2 shrink-0">
                      {dev.supported ? (
                        isActive ? (
                          <span
                            className="inline-flex items-center gap-1 h-7 px-2.5 rounded text-[11px] font-medium"
                            style={{
                              backgroundColor: "var(--sb-panel)",
                              color: "var(--sb-accent)",
                              border: "1px solid var(--sb-accent-border)",
                            }}
                          >
                            <Check className="w-3 h-3" />
                            {t(lang, "已连接", "Connected")}
                          </span>
                        ) : (
                          <button
                            onClick={() => handleConnectDiscovered(dev)}
                            disabled={connectingId === dev.id}
                            className="sb-btn-primary !h-7 !px-3 text-[11px]"
                          >
                            {connectingId === dev.id
                              ? t(lang, "连接中...", "Connecting...")
                              : t(lang, "连接此设备", "Connect")}
                          </button>
                        )
                      ) : (
                        <button
                          onClick={() => handleCopyFingerprint(dev)}
                          className="sb-btn-secondary !h-7 !px-2.5 text-[11px]"
                        >
                          {copiedFpId === dev.id ? (
                            <Check className="w-3 h-3" />
                          ) : (
                            <Copy className="w-3 h-3" />
                          )}
                          {copiedFpId === dev.id
                            ? t(lang, "已复制", "Copied")
                            : t(lang, "复制设备指纹", "Copy Fingerprint")}
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          ) : (
            <div className="sb-inset p-3.5 text-[12px] sb-muted leading-relaxed">
              {scanHasRun
                ? t(
                    lang,
                    "未发现新的智能散热器。说明：仅通过 5V USB 供电、无数据芯片或蓝牙功能的普通散热底座不会被 Windows 系统识别。",
                    "No smart coolers discovered. Note: USB power-only cooling pads without data or Bluetooth chips cannot be detected by Windows.",
                  )
                : t(
                    lang,
                    "点击「扫描周边散热器」自动查找已接入的 USB HID 与 BLE 智能散热器；对于尚未内置协议的其他品牌散热器，可在此一键复制设备指纹以便适配。",
                    "Click Scan Coolers to detect connected USB HID and BLE smart coolers. Unrecognized cooler brands expose a copyable fingerprint for adding drivers.",
                  )}
            </div>
          )}
        </div>
      </section>

      </>
      )}

      {subTab === "preferences" && (
      /* Preferences */
      <section className="sb-surface overflow-hidden">
        <div
          className="px-4 h-9 flex items-center text-[11px] font-medium sb-muted"
          style={{
            backgroundColor: "var(--sb-panel-2)",
            borderBottom: "1px solid var(--sb-border)",
          }}
        >
          {t(lang, "偏好设置", "Preferences")}
        </div>

        <div className="p-5 grid grid-cols-1 md:grid-cols-2 gap-4">
          <div className="md:col-span-2 sb-eyebrow pt-0.5">
            {t(lang, "外观与连接", "Appearance & Connection")}
          </div>
          <div className="space-y-1.5">
            <span className="text-[11.5px] font-medium sb-text-2 block">
              {t(lang, "界面语言", "Language")}
            </span>
            <SelectField
              ariaLabel={t(lang, "界面语言", "Language")}
              value={draft.general.language}
              options={[
                { value: "zh-CN", label: "简体中文" },
                { value: "en-US", label: "English" },
              ]}
              onChange={(val) => void applyGeneralPatch({ language: val })}
            />
          </div>

          <div className="space-y-1.5">
            <span className="text-[11.5px] font-medium sb-text-2 block">
              {t(lang, "界面主题", "Theme")}
            </span>
            <SelectField
              ariaLabel={t(lang, "界面主题", "Theme")}
              value={draft.general.theme}
              options={[
                { value: "dark", label: t(lang, "深色 (Dark)", "Dark") },
                { value: "light", label: t(lang, "浅色 (Light)", "Light") },
              ]}
              onChange={(val) => void applyGeneralPatch({ theme: val })}
            />
          </div>

          <div className="space-y-1.5">
            <span className="text-[11.5px] font-medium sb-text-2 block">
              {t(lang, "温度单位", "Temperature Unit")}
            </span>
            <SelectField
              ariaLabel={t(lang, "温度单位", "Temperature Unit")}
              value={draft.general.temp_unit}
              options={[
                { value: "C", label: "°C (Celsius)" },
                { value: "F", label: "°F (Fahrenheit)" },
              ]}
              onChange={(val) => void applyGeneralPatch({ temp_unit: val })}
            />
          </div>

          <div className="space-y-1.5">
            <span className="text-[11.5px] font-medium sb-text-2 block">
              {t(lang, "连接传输偏好", "Transport Preference")}
            </span>
            <SelectField
              ariaLabel={t(lang, "连接传输偏好", "Transport Preference")}
              value={draft.general.transport_preference ?? "Auto"}
              options={[
                { value: "Auto", label: t(lang, "自动 (USB 有线优先)", "Auto (USB first)") },
                { value: "BleFirst", label: t(lang, "蓝牙优先 (BLE → USB)", "BLE first (BLE → USB)") },
                { value: "UsbOnly", label: t(lang, "仅 USB 有线", "USB Only") },
                { value: "BleOnly", label: t(lang, "仅蓝牙 BLE", "BLE Only") },
              ]}
              onChange={(val) =>
                void applyGeneralPatch({ transport_preference: val as TransportPreference })
              }
            />
          </div>

          <label className="space-y-1.5 block">
            <span className="text-[11.5px] font-medium sb-text-2 block">
              {t(lang, "LibreHardwareMonitor HTTP 地址 (可选)", "LibreHardwareMonitor HTTP URL (Optional)")}
            </span>
            <input
              value={draft.general.lhm_url ?? ""}
              placeholder="http://127.0.0.1:8085/data.json"
              onChange={(e) =>
                setDraft({
                  ...draft,
                  general: { ...draft.general, lhm_url: e.target.value || null },
                })
              }
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void handleSave();
                }
              }}
              className="sb-input sb-mono !text-[12px]"
            />
          </label>

          <div className="md:col-span-2 sb-eyebrow pt-2">
            {t(lang, "启动、电源与快捷交互", "Startup, Power & Interaction")}
          </div>
          <div
            className="sb-inset h-11 px-3.5 flex items-center justify-between gap-3 cursor-pointer"
            onClick={() =>
              void applyGeneralPatch({ close_to_tray: !draft.general.close_to_tray })
            }
          >
            <span className="text-[12.5px]">
              {t(lang, "关闭窗口时最小化到系统托盘", "Minimize to tray on close")}
            </span>
            <div onClick={(e) => e.stopPropagation()} className="flex items-center">
              <Switch
                checked={draft.general.close_to_tray}
                disabled={savingGeneral}
                onChange={(checked) => void applyGeneralPatch({ close_to_tray: checked })}
                label={t(lang, "关闭窗口时最小化到系统托盘", "Minimize to tray on close")}
              />
            </div>
          </div>

          <div
            className={`sb-inset px-3.5 py-2.5 flex items-center justify-between gap-3 ${
              canToggleStartup ? "cursor-pointer" : "opacity-70"
            }`}
            onClick={() => {
              if (!canToggleStartup) return;
              void applyGeneralPatch({ launch_on_startup: !draft.general.launch_on_startup });
            }}
          >
            <div className="min-w-0">
              <span className="text-[12.5px] block">
                {t(lang, "开机自动启动", "Launch at Windows startup")}
              </span>
              {draft.general.launch_on_startup && startupNeedsAdmin && (
                <span className="text-[11px] sb-muted block mt-0.5">
                  {t(
                    lang,
                    "已开启提权自启，请先以管理员身份重启后再关闭",
                    "Elevated startup is active; restart as Administrator first to disable",
                  )}
                </span>
              )}
            </div>
            <div onClick={(e) => e.stopPropagation()} className="flex items-center shrink-0">
              <Switch
                checked={draft.general.launch_on_startup}
                disabled={!canToggleStartup || savingGeneral}
                onChange={(checked) => void applyGeneralPatch({ launch_on_startup: checked })}
                label={t(lang, "开机自动启动", "Launch at Windows startup")}
              />
            </div>
          </div>

          <div
            className={`sb-inset px-3.5 py-2.5 flex items-center justify-between gap-3 ${
              canToggleLaunchAsAdmin ? "cursor-pointer" : "opacity-70"
            }`}
            onClick={() => {
              if (!canToggleLaunchAsAdmin) return;
              void applyGeneralPatch({
                launch_as_admin: !(draft.general.launch_as_admin ?? false),
              });
            }}
          >
            <div className="min-w-0">
              <span className="text-[12.5px] block">
                {t(
                  lang,
                  "开机时以管理员权限静默启动 (无 UAC 弹窗)",
                  "Silent elevated startup (skip UAC prompt)",
                )}
              </span>
              {!isElevated && (
                <span className="text-[11px] sb-muted block mt-0.5">
                  {t(
                    lang,
                    draft.general.launch_as_admin
                      ? "请先以管理员身份重启后再修改"
                      : "请先以管理员身份重启后开启",
                    draft.general.launch_as_admin
                      ? "Restart as Administrator first to change"
                      : "Restart as Administrator first to enable",
                  )}
                </span>
              )}
            </div>
            <div onClick={(e) => e.stopPropagation()} className="flex items-center shrink-0">
              <Switch
                checked={draft.general.launch_as_admin ?? false}
                disabled={!canToggleLaunchAsAdmin || savingGeneral}
                onChange={(checked) => void applyGeneralPatch({ launch_as_admin: checked })}
                label={t(
                  lang,
                  "开机时以管理员权限静默启动",
                  "Silent elevated startup",
                )}
              />
            </div>
          </div>

          <div
            className={`sb-inset px-3.5 py-2.5 flex items-center justify-between gap-3 ${
              canToggleStartMinimized ? "cursor-pointer" : "opacity-70"
            }`}
            onClick={() => {
              if (!canToggleStartMinimized) return;
              void applyGeneralPatch({
                start_minimized: !(draft.general.start_minimized ?? false),
              });
            }}
          >
            <div className="min-w-0">
              <span className="text-[12.5px] block">
                {t(lang, "开机自启时静默最小化到托盘", "Start minimized to tray on logon")}
              </span>
              {draft.general.launch_on_startup && startupNeedsAdmin && (
                <span className="text-[11px] sb-muted block mt-0.5">
                  {t(
                    lang,
                    "已开启提权自启，请先以管理员身份重启后再修改",
                    "Elevated startup is active; restart as Administrator first to change",
                  )}
                </span>
              )}
            </div>
            <div onClick={(e) => e.stopPropagation()} className="flex items-center shrink-0">
              <Switch
                checked={draft.general.start_minimized ?? false}
                disabled={!canToggleStartMinimized || savingGeneral}
                onChange={(checked) => void applyGeneralPatch({ start_minimized: checked })}
                label={t(lang, "开机自启时静默最小化到托盘", "Start minimized to tray on logon")}
              />
            </div>
          </div>

          <div
            className="sb-inset h-11 px-3.5 flex items-center justify-between gap-3 cursor-pointer"
            onClick={() =>
              void applyGeneralPatch({ sleep_fan_off: !(draft.general.sleep_fan_off ?? true) })
            }
          >
            <span className="text-[12.5px]">
              {t(lang, "系统休眠时自动停转风扇，唤醒后重连", "Stop fan on sleep & reconnect on wake")}
            </span>
            <div onClick={(e) => e.stopPropagation()} className="flex items-center shrink-0">
              <Switch
                checked={draft.general.sleep_fan_off ?? true}
                disabled={savingGeneral}
                onChange={(checked) => void applyGeneralPatch({ sleep_fan_off: checked })}
                label={t(lang, "系统休眠时自动停转风扇", "Stop fan on sleep")}
              />
            </div>
          </div>

          <div
            className="sb-inset px-3.5 py-2.5 flex items-center justify-between gap-3 cursor-pointer"
            onClick={() =>
              void applyGeneralPatch({
                global_hotkeys_enabled: !(draft.general.global_hotkeys_enabled ?? true),
              })
            }
          >
            <div className="min-w-0">
              <span className="text-[12.5px] block">
                {t(lang, "全局快捷键切档", "Global Quick-Switch Hotkeys")}
              </span>
              <span className="text-[11px] sb-mono sb-muted block mt-0.5">
                Ctrl+Alt+0 ({t(lang, "自动", "Auto")}) · Ctrl+Alt+1~4
              </span>
            </div>
            <div onClick={(e) => e.stopPropagation()} className="flex items-center shrink-0">
              <Switch
                checked={draft.general.global_hotkeys_enabled ?? true}
                disabled={savingGeneral}
                onChange={(checked) =>
                  void applyGeneralPatch({ global_hotkeys_enabled: checked })
                }
                label={t(lang, "全局快捷键切档", "Global hotkeys")}
              />
            </div>
          </div>

          <div
            className="sb-inset px-3.5 py-2.5 flex items-center justify-between gap-3 cursor-pointer"
            onClick={() =>
              void applyGeneralPatch({
                notify_on_rule_switch: !(draft.general.notify_on_rule_switch ?? true),
              })
            }
          >
            <div className="min-w-0">
              <span className="text-[12.5px] block">
                {t(lang, "规则命中 / 切档弹窗提醒", "Show toast on rule / gear switch")}
              </span>
              <span className="text-[11px] sb-muted block mt-0.5">
                {t(lang, "自动切入游戏或手动切档时弹出轻量提示", "Display a subtle notification when active profile changes")}
              </span>
            </div>
            <div onClick={(e) => e.stopPropagation()} className="flex items-center shrink-0">
              <Switch
                checked={draft.general.notify_on_rule_switch ?? true}
                disabled={savingGeneral}
                onChange={(checked) =>
                  void applyGeneralPatch({ notify_on_rule_switch: checked })
                }
                label={t(lang, "规则命中弹窗提醒", "Rule switch toast")}
              />
            </div>
          </div>

          <div
            className="sb-inset px-3.5 py-2.5 flex items-center justify-between gap-3 cursor-pointer"
            onClick={() =>
              void applyGeneralPatch({
                notify_sound_enabled: !(draft.general.notify_sound_enabled ?? false),
              })
            }
          >
            <div className="min-w-0">
              <span className="text-[12.5px] block">
                {t(lang, "切档轻柔提示音", "Play soft chime on gear switch")}
              </span>
              <span className="text-[11px] sb-muted block mt-0.5">
                {t(lang, "升档上扬、降档下降，辅助确认状态变化", "Ascending tone on ramp up, descending on ramp down")}
              </span>
            </div>
            <div onClick={(e) => e.stopPropagation()} className="flex items-center gap-2 shrink-0">
              <button
                onClick={() => playSwitchChime("up")}
                className="sb-btn-secondary !h-6 !px-2 text-[10.5px]"
              >
                {t(lang, "试听", "Test")}
              </button>
              <Switch
                checked={draft.general.notify_sound_enabled ?? false}
                disabled={savingGeneral}
                onChange={(checked) =>
                  void applyGeneralPatch({ notify_sound_enabled: checked })
                }
                label={t(lang, "切档轻柔提示音", "Switch sound chime")}
              />
            </div>
          </div>

          {isTauri() && (
            <div
              className="sb-inset px-3.5 py-2.5 md:col-span-2 flex flex-wrap items-center justify-between gap-3 cursor-pointer"
              onClick={() =>
                void applyGeneralPatch({
                  show_mini_widget_on_startup: !(draft.general.show_mini_widget_on_startup ?? false),
                })
              }
            >
              <div className="min-w-0">
                <span className="text-[12.5px] block">
                  {t(lang, "启动时自动显示桌面悬浮迷你窗", "Show floating mini widget on startup")}
                </span>
                <span className="text-[11px] sb-muted block mt-0.5">
                  {t(lang, "置顶小窗口实时显示 CPU/GPU 温度与转速，支持滚轮切档", "Always-on-top compact HUD with mouse-wheel gear switching")}
                </span>
              </div>
              <div onClick={(e) => e.stopPropagation()} className="flex items-center gap-2 shrink-0">
                <button
                  onClick={() => void api.toggleMiniWidget()}
                  className="sb-btn-secondary !h-7 !px-2.5 text-[11px]"
                >
                  {t(lang, "立即打开 / 隐藏", "Toggle Now")}
                </button>
                <Switch
                  checked={draft.general.show_mini_widget_on_startup ?? false}
                  disabled={savingGeneral}
                  onChange={(checked) =>
                    void applyGeneralPatch({ show_mini_widget_on_startup: checked })
                  }
                  label={t(lang, "启动时显示悬浮窗", "Show widget on startup")}
                />
              </div>
            </div>
          )}

          <div className="sb-inset px-3.5 py-2.5 md:col-span-2 flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2.5 min-w-0">
              {isElevated ? (
                <ShieldCheck className="w-4 h-4 shrink-0" style={{ color: "var(--sb-accent)" }} />
              ) : (
                <Shield className="w-4 h-4 shrink-0" style={{ color: "var(--sb-muted)" }} />
              )}
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <span className="text-[12.5px] font-medium">
                    {t(lang, "权限与精确 CPU 温度", "Elevation & CPU Temperature")}
                  </span>
                  <span
                    className="inline-flex items-center h-5 px-1.5 rounded text-[10.5px] font-medium"
                    style={
                      isElevated
                        ? {
                            backgroundColor: "var(--sb-accent-soft)",
                            color: "var(--sb-accent)",
                            border: "1px solid var(--sb-accent-border)",
                          }
                        : {
                            backgroundColor: "var(--sb-panel)",
                            color: "var(--sb-text-2)",
                            border: "1px solid var(--sb-border)",
                          }
                    }
                  >
                    {isElevated
                      ? t(lang, "管理员模式", "Administrator")
                      : t(lang, "普通权限", "Standard User")}
                  </span>
                </div>
                <p className="text-[11px] sb-muted mt-0.5">
                  {isElevated
                    ? t(
                        lang,
                        "已启用管理员权限，可直接读取 OEM WMI（如联想 Lenovo WMI）精确 CPU 温度，并可配置静默提权自启。",
                        "Running elevated; native OEM WMI CPU temperature (e.g. Lenovo WMI) and silent elevated startup are available.",
                      )
                    : t(
                        lang,
                        "普通权限下部分笔记本 WMI 温区会被系统拒绝访问；以管理员身份重启可启用精确 CPU 温度与静默提权自启。",
                        "Some laptop WMI thermal sensors require elevation; restart as Administrator for exact CPU temperature and silent elevated startup.",
                      )}
                </p>
              </div>
            </div>
            {!isElevated && isTauri() && (
              <button
                disabled={elevating}
                onClick={async () => {
                  setElevating(true);
                  try {
                    await onRestartAsAdmin();
                  } catch {
                    // User cancelled UAC prompt
                  } finally {
                    setElevating(false);
                  }
                }}
                className="sb-btn-secondary shrink-0"
              >
                <Shield className="w-3.5 h-3.5" style={{ color: "var(--sb-accent)" }} />
                {t(lang, "以管理员身份重启", "Restart as Admin")}
              </button>
            )}
          </div>
        </div>

      </section>
      )}

      {subTab === "updates" && (
      <>
      {/* Diagnostics & Local API */}
      <section className="sb-surface overflow-hidden">
        <div
          className="px-5 py-3 flex flex-wrap items-center justify-between gap-3 text-[11px]"
          style={{
            backgroundColor: "var(--sb-panel-2)",
          }}
        >
          <div className="flex items-center gap-2">
            <span className="sb-muted">{t(lang, "本地控制 API", "Local Control API")}</span>
            <span className="sb-mono sb-text-2">
              http://127.0.0.1:{config.general.api_port}
            </span>
          </div>
          <div className="flex items-center gap-2">
            <button
              onClick={handleCopyDiagnostics}
              disabled={diagBusy}
              className="sb-btn-secondary !h-7 text-[11px]"
            >
              {diagCopied ? <Check className="w-3 h-3" /> : <Copy className="w-3 h-3" />}
              {diagCopied
                ? t(lang, "已复制诊断", "Copied")
                : t(lang, "复制诊断摘要", "Copy Diagnostics")}
            </button>
            <button
              onClick={handleExportDiagnostics}
              disabled={diagBusy}
              className="sb-btn-secondary !h-7 text-[11px]"
            >
              <Download className="w-3 h-3" />
              {t(lang, "导出诊断 JSON", "Export Diagnostics")}
            </button>
          </div>
        </div>
      </section>

      {/* Version & Updates */}
      <section className="sb-surface overflow-hidden">
        <div
          className="px-4 h-9 flex items-center justify-between text-[11px] font-medium sb-muted"
          style={{
            backgroundColor: "var(--sb-panel-2)",
            borderBottom: "1px solid var(--sb-border)",
          }}
        >
          <span>{t(lang, "版本与更新", "Version & Updates")}</span>
          <span className="sb-mono">v{updateResult?.current_version ?? "0.2.7"}</span>
        </div>

        <div className="p-5 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="space-y-0.5 text-[12px]">
              <div className="font-medium">
                SharkBox RS <span className="sb-mono sb-text-2">v{updateResult?.current_version ?? "0.2.7"}</span>
              </div>
              <p className="text-[11.5px] sb-muted">
                {t(
                  lang,
                  "通过 GitHub Releases 检测最新安装包与版本说明。",
                  "Check GitHub Releases for newer installers and release notes.",
                )}
              </p>
            </div>
            <button
              onClick={handleCheckUpdate}
              disabled={checkingUpdate}
              className="sb-btn-secondary"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${checkingUpdate ? "animate-spin" : ""}`} />
              {checkingUpdate
                ? t(lang, "检查中...", "Checking...")
                : t(lang, "检查更新", "Check for Updates")}
            </button>
          </div>

          {updateErr && (
            <div
              className="rounded-md px-3 py-2 text-[12px]"
              style={{
                backgroundColor: "var(--sb-danger-soft)",
                border: "1px solid var(--sb-danger-border)",
                color: "var(--sb-danger)",
              }}
            >
              {t(lang, "检查更新失败：", "Update check failed: ")}
              {updateErr}
            </div>
          )}

          {updateResult && (
            <div
              className="rounded-md p-3.5 space-y-2.5 text-[12px]"
              style={{
                backgroundColor: updateResult.has_update
                  ? "var(--sb-accent-soft)"
                  : "var(--sb-panel-2)",
                border: updateResult.has_update
                  ? "1px solid var(--sb-accent-border)"
                  : "1px solid var(--sb-border)",
              }}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-medium" style={{ color: updateResult.has_update ? "var(--sb-accent)" : "var(--sb-text)" }}>
                  {updateResult.has_update
                    ? t(
                        lang,
                        `发现新版本 v${updateResult.latest_version}`,
                        `New version available: v${updateResult.latest_version}`,
                      )
                    : t(
                        lang,
                        `已是最新版本 (v${updateResult.latest_version})`,
                        `Up to date (v${updateResult.latest_version})`,
                      )}
                </span>
                {updateResult.published_at && (
                  <span className="sb-mono text-[10.5px] sb-muted">
                    {updateResult.published_at.slice(0, 10)}
                  </span>
                )}
              </div>

              {updateResult.has_update && updateResult.release_notes && (
                <pre className="text-[11px] sb-text-2 whitespace-pre-wrap max-h-32 overflow-y-auto font-sans">
                  {updateResult.release_notes.slice(0, 600)}
                </pre>
              )}

              <div className="flex flex-wrap items-center gap-2">
                <button
                  onClick={() => api.openExternalUrl(updateResult.release_url)}
                  className="sb-btn-secondary !h-7 text-[11px]"
                >
                  <ExternalLink className="w-3 h-3" />
                  {t(lang, "查看发布页", "Open Release")}
                </button>
                {updateResult.has_update && updateResult.nsis_download_url && (
                  <button
                    onClick={() => api.openExternalUrl(updateResult.nsis_download_url!)}
                    className="sb-btn-primary !h-7 text-[11px]"
                  >
                    <Download className="w-3 h-3" />
                    {t(lang, "下载 Setup 安装包", "Download Setup")}
                  </button>
                )}
                {updateResult.has_update && updateResult.msi_download_url && (
                  <button
                    onClick={() => api.openExternalUrl(updateResult.msi_download_url!)}
                    className="sb-btn-secondary !h-7 text-[11px]"
                  >
                    <Download className="w-3 h-3" />
                    {t(lang, "下载 MSI", "Download MSI")}
                  </button>
                )}
              </div>
            </div>
          )}
        </div>
      </section>
      </>
      )}
    </div>
  );
};
