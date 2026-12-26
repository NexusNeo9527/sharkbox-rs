import React, { useId, useState } from "react";
import {
  BatteryCharging,
  BatteryMedium,
  Cpu,
  HardDrive,
  Info,
  MemoryStick,
  Network,
  RefreshCw,
  ShieldAlert,
  Thermometer,
} from "lucide-react";
import type { EngineStatus, OverrideRequest } from "../lib/types";
import { formatSensorSource, formatTemp, GEAR_RPMS, t } from "../lib/i18n";

interface Props {
  status: EngineStatus;
  lang: string;
  tempUnit: string;
  historyCpu: number[];
  historyGpu: number[];
  historyRpm: number[];
  onOverride: (req: OverrideRequest) => Promise<void>;
  onReconnect: () => Promise<void>;
  onStopConflicts: () => Promise<void>;
  onOpenSettings: () => void;
}

function Sparkline({
  data,
  max,
  stroke,
  height = 40,
}: {
  data: number[];
  max: number;
  stroke: string;
  height?: number;
}) {
  const gradId = useId().replace(/:/g, "");
  const w = 220;
  const h = height;
  if (data.length < 2) {
    return (
      <svg
        viewBox={`0 0 ${w} ${h}`}
        preserveAspectRatio="none"
        className="w-full"
        style={{ height }}
      >
        <line
          x1="0"
          y1={h / 2}
          x2={w}
          y2={h / 2}
          stroke="var(--sb-grid)"
          strokeDasharray="3 3"
          vectorEffect="non-scaling-stroke"
        />
        <line
          x1="0"
          y1={h - 2}
          x2={w}
          y2={h - 2}
          stroke="var(--sb-border-strong)"
          strokeWidth="1.25"
          strokeDasharray="2 3"
          vectorEffect="non-scaling-stroke"
        />
      </svg>
    );
  }
  const pts = data.map((v, i) => {
    const x = (i / Math.max(1, data.length - 1)) * w;
    const y = h - Math.min(1, Math.max(0, v / max)) * (h - 6) - 3;
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  const area = `0,${h} ${pts.join(" ")} ${w},${h}`;
  return (
    <svg
      viewBox={`0 0 ${w} ${h}`}
      preserveAspectRatio="none"
      className="w-full overflow-visible"
      style={{ height }}
    >
      <defs>
        <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={stroke} stopOpacity="0.16" />
          <stop offset="100%" stopColor={stroke} stopOpacity="0" />
        </linearGradient>
      </defs>
      <line
        x1="0"
        y1={h / 2}
        x2={w}
        y2={h / 2}
        stroke="var(--sb-grid)"
        strokeDasharray="3 3"
        vectorEffect="non-scaling-stroke"
      />
      <polygon points={area} fill={`url(#${gradId})`} />
      <polyline
        points={pts.join(" ")}
        fill="none"
        stroke={stroke}
        strokeWidth="1.6"
        strokeLinecap="round"
        strokeLinejoin="round"
        vectorEffect="non-scaling-stroke"
      />
    </svg>
  );
}

function TachometerDial({
  rpm,
  targetRpm,
  connected,
  lang,
}: {
  rpm: number;
  targetRpm: number | null;
  connected: boolean;
  lang: string;
}) {
  const maxRpm = 4000;
  const pct = Math.min(1, Math.max(0, rpm / maxRpm));
  const cx = 94;
  const cy = 92;
  const r = 72;
  const startAngle = 140;
  const sweep = 260;

  const toXY = (deg: number, radius = r) => {
    const rad = (deg * Math.PI) / 180;
    return [cx + radius * Math.cos(rad), cy + radius * Math.sin(rad)];
  };

  const arcPath = (frac: number) => {
    const f = Math.min(1, Math.max(0.002, frac));
    const end = startAngle + sweep * f;
    const [x1, y1] = toXY(startAngle);
    const [x2, y2] = toXY(end);
    const large = sweep * f > 180 ? 1 : 0;
    return `M ${x1.toFixed(1)} ${y1.toFixed(1)} A ${r} ${r} 0 ${large} 1 ${x2.toFixed(1)} ${y2.toFixed(1)}`;
  };

  const ticks = Array.from({ length: 9 }, (_, i) => {
    const frac = i / 8;
    const deg = startAngle + sweep * frac;
    const isMajor = i % 2 === 0;
    const [x1, y1] = toXY(deg, r - (isMajor ? 13 : 9));
    const [x2, y2] = toXY(deg, r - 4);
    const reached = connected && frac <= pct + 0.001;
    return { x1, y1, x2, y2, isMajor, reached, i };
  });

  const strokeColor =
    rpm >= 3200
      ? "var(--sb-danger)"
      : rpm >= 2600
        ? "var(--sb-warn)"
        : "var(--sb-accent)";

  return (
    <div className="relative w-[188px] h-[168px] shrink-0 flex items-center justify-center">
      <svg viewBox="0 0 188 168" className="w-full h-full">
        {/* Calibrated radial ticks */}
        {ticks.map((tk) => (
          <line
            key={tk.i}
            x1={tk.x1}
            y1={tk.y1}
            x2={tk.x2}
            y2={tk.y2}
            stroke={tk.reached ? strokeColor : "var(--sb-border-strong)"}
            strokeWidth={tk.isMajor ? 1.5 : 1}
            strokeLinecap="round"
            opacity={tk.reached ? 0.9 : 0.65}
          />
        ))}
        {/* Base track */}
        <path
          d={arcPath(1)}
          fill="none"
          stroke="var(--sb-track)"
          strokeWidth="6"
          strokeLinecap="round"
        />
        {/* Active arc */}
        {connected && (
          <path
            d={arcPath(pct)}
            fill="none"
            stroke={strokeColor}
            strokeWidth="6"
            strokeLinecap="round"
            style={{
              transition: "stroke-dashoffset 220ms ease, stroke 200ms ease",
            }}
          />
        )}
        {/* Scale end labels */}
        <text
          x="33"
          y="156"
          fill="var(--sb-muted)"
          fontSize="9"
          textAnchor="middle"
          className="sb-mono"
        >
          0
        </text>
        <text
          x="155"
          y="156"
          fill="var(--sb-muted)"
          fontSize="9"
          textAnchor="middle"
          className="sb-mono"
        >
          4K
        </text>
      </svg>

      <div className="absolute inset-0 flex flex-col items-center justify-center pt-1">
        <span className="sb-mono text-[30px] font-semibold tracking-tight leading-none">
          {connected ? rpm : "--"}
        </span>
        <span className="text-[11px] sb-muted mt-1.5 uppercase tracking-wider">
          RPM
        </span>
        {connected && targetRpm != null && (
          <span className="sb-mono text-[10px] sb-text-2 mt-1">
            {t(lang, "目标", "TGT")} {targetRpm}
          </span>
        )}
      </div>
    </div>
  );
}

export const DashboardView: React.FC<Props> = ({
  status,
  lang,
  tempUnit,
  historyCpu,
  historyGpu,
  historyRpm,
  onOverride,
  onReconnect,
  onStopConflicts,
  onOpenSettings,
}) => {
  const [overrideMode, setOverrideMode] = useState<
    "permanent" | "minutes" | "until_rule_change"
  >("until_rule_change");
  const [busy, setBusy] = useState(false);

  const dev = status.device;
  const tel = status.telemetry;
  const ev = status.evaluation;

  const handleQuickGear = async (gear: number | "auto" | "off") => {
    setBusy(true);
    try {
      if (gear === "auto") {
        await onOverride({ clear: true });
      } else if (gear === "off") {
        await onOverride({
          mode: overrideMode,
          minutes: 30,
          action: {
            cooling: { kind: "FanOff" },
            max_rpm_cap: null,
            rgb_switch: null,
            rgb_effect: null,
            lcd_switch: null,
          },
        });
      } else {
        await onOverride({
          mode: overrideMode,
          minutes: 30,
          action: {
            cooling: { kind: "Gear", value: gear },
            max_rpm_cap: null,
            rgb_switch: null,
            rgb_effect: null,
            lcd_switch: null,
          },
        });
      }
    } finally {
      setBusy(false);
    }
  };

  const memPct = Math.min(100, Math.max(0, tel?.mem_usage_pct ?? 0));
  const diskPct = Math.min(100, Math.max(0, tel?.disk_usage_pct ?? 0));

  return (
    <div className="space-y-4">
      {/* Official service conflict notice */}
      {status.conflicts.length > 0 && (
        <div
          className="rounded-lg px-4 py-3 flex flex-wrap items-center justify-between gap-3"
          style={{
            backgroundColor: "var(--sb-warn-soft)",
            border: "1px solid var(--sb-warn-border)",
          }}
        >
          <div className="flex items-center gap-2.5 min-w-0">
            <ShieldAlert className="w-4 h-4 shrink-0" style={{ color: "var(--sb-warn)" }} />
            <div className="text-[12px] min-w-0">
              <span className="font-semibold" style={{ color: "var(--sb-text)" }}>
                {t(lang, "官方服务正在占用蓝牙通道：", "Official service holds BLE lock: ")}
              </span>
              <span className="sb-mono sb-text-2">
                {status.conflicts.map((c) => `${c.name} (${c.pid})`).join(", ")}
              </span>
            </div>
          </div>
          <button
            onClick={onStopConflicts}
            className="sb-btn-secondary !h-7 !px-3 text-[11px]"
          >
            {t(lang, "释放占用并重连", "Release & Reconnect")}
          </button>
        </div>
      )}

      {/* Primary Cooler Instrument Panel */}
      <section className="sb-surface p-5 flex flex-col lg:flex-row items-center gap-6">
        <TachometerDial
          rpm={dev.current_rpm ?? 0}
          targetRpm={status.target_rpm}
          connected={dev.connected}
          lang={lang}
        />

        <div className="flex-1 w-full min-w-0 space-y-4">
          {/* Device header */}
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="space-y-1 min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h2 className="text-[16px] font-semibold tracking-tight">
                  {dev.transport?.device_name ||
                    (dev.model === "Brb03"
                      ? "BS BRB03 Cooler"
                      : "BS BRB02 Cooler Pro")}
                </h2>
                <span
                  className="inline-flex items-center gap-1.5 h-5 px-2 rounded text-[11px] font-medium"
                  style={
                    dev.connected
                      ? {
                          backgroundColor: "var(--sb-accent-soft)",
                          color: "var(--sb-accent)",
                          border: "1px solid var(--sb-accent-border)",
                        }
                      : {
                          backgroundColor: "var(--sb-danger-soft)",
                          color: "var(--sb-danger)",
                          border: "1px solid var(--sb-danger-border)",
                        }
                  }
                >
                  <span
                    className="w-1.5 h-1.5 rounded-full"
                    style={{
                      backgroundColor: dev.connected ? "var(--sb-accent)" : "var(--sb-danger)",
                    }}
                  />
                  {dev.connected
                    ? t(lang, "已连接", "Connected")
                    : t(lang, "未连接", "Offline")}
                </span>
                {dev.connected && (
                  <span
                    className="sb-mono text-[11px] h-5 px-1.5 inline-flex items-center rounded sb-text-2"
                    title={
                      dev.transport?.usb_vid != null && dev.transport?.usb_pid != null
                        ? `VID 0x${dev.transport.usb_vid.toString(16).toUpperCase()} / PID 0x${dev.transport.usb_pid.toString(16).toUpperCase()}`
                        : dev.transport?.service_uuid
                    }
                    style={{
                      backgroundColor: "var(--sb-panel-2)",
                      border: "1px solid var(--sb-border)",
                    }}
                  >
                    {dev.transport_kind === "Usb" ? "USB" : "BLE"}
                  </span>
                )}
                {dev.firmware_version && (
                  <span
                    className="sb-mono text-[11px] h-5 px-1.5 inline-flex items-center rounded sb-text-2"
                    style={{
                      backgroundColor: "var(--sb-panel-2)",
                      border: "1px solid var(--sb-border)",
                    }}
                  >
                    FW {dev.firmware_version}
                  </span>
                )}
              </div>
              <p className="text-[12px] sb-text-2 truncate">
                {ev?.summary ?? t(lang, "等待控制引擎就绪", "Waiting for control engine")}
                {ev?.manual_override_active && (
                  <span
                    className="ml-2 text-[11px] font-medium px-1.5 py-0.5 rounded"
                    style={{
                      backgroundColor: "var(--sb-warn-soft)",
                      color: "var(--sb-warn)",
                    }}
                  >
                    {t(lang, "手动接管", "Override")}
                  </span>
                )}
              </p>
            </div>

            <button
              onClick={onReconnect}
              className="sb-btn-secondary !h-8"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              {t(lang, "重新连接", "Reconnect")}
            </button>
          </div>

          {/* Quick Fan Override bar */}
          <div className="space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
              <span className="sb-text-2 font-medium">
                {t(lang, "散热档位", "Fan Mode")}
              </span>
              <div
                className="inline-flex items-center p-0.5 rounded-md"
                style={{
                  backgroundColor: "var(--sb-panel-2)",
                  border: "1px solid var(--sb-border)",
                }}
              >
                {(
                  [
                    ["until_rule_change", t(lang, "至规则变化", "Until change")],
                    ["minutes", t(lang, "30 分钟", "30m")],
                    ["permanent", t(lang, "永久", "Permanent")],
                  ] as const
                ).map(([m, label]) => {
                  const active = overrideMode === m;
                  return (
                    <button
                      key={m}
                      onClick={() => setOverrideMode(m)}
                      className="px-2 h-6 rounded text-[11px] font-medium transition-colors cursor-pointer"
                      style={
                        active
                          ? {
                              backgroundColor: "var(--sb-panel)",
                              color: "var(--sb-text)",
                              border: "1px solid var(--sb-border-strong)",
                            }
                          : {
                              backgroundColor: "transparent",
                              color: "var(--sb-muted)",
                              border: "1px solid transparent",
                            }
                      }
                    >
                      {label}
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="grid grid-cols-3 sm:grid-cols-6 gap-1.5">
              <button
                disabled={busy}
                onClick={() => handleQuickGear("auto")}
                className="h-[46px] px-2 rounded-md text-left flex flex-col justify-center transition-colors cursor-pointer disabled:opacity-50"
                style={
                  !ev?.manual_override_active
                    ? {
                        backgroundColor: "var(--sb-accent-soft)",
                        border: "1px solid var(--sb-accent-border)",
                        color: "var(--sb-text)",
                      }
                    : {
                        backgroundColor: "var(--sb-panel-2)",
                        border: "1px solid var(--sb-border)",
                        color: "var(--sb-text-2)",
                      }
                }
              >
                <span className="text-[12px] font-medium leading-tight">
                  {t(lang, "自动", "Auto")}
                </span>
                <span className="sb-mono text-[10px] sb-muted mt-0.5">
                  {t(lang, "规则调度", "Rules")}
                </span>
              </button>

              {[1, 2, 3, 4].map((g) => {
                const isActive =
                  ev?.manual_override_active &&
                  ev.resolved_action.cooling?.kind === "Gear" &&
                  ev.resolved_action.cooling.value === g;
                const namesZh = ["", "低噪", "平衡", "强效", "超频"];
                const namesEn = ["", "Quiet", "Balanced", "High", "Max"];
                const activeColor =
                  g === 4 ? "var(--sb-danger)" : "var(--sb-accent)";
                const activeBg =
                  g === 4 ? "var(--sb-danger-soft)" : "var(--sb-accent-soft)";
                const activeBorder =
                  g === 4 ? "var(--sb-danger-border)" : "var(--sb-accent-border)";
                return (
                  <button
                    key={g}
                    disabled={busy}
                    onClick={() => handleQuickGear(g)}
                    className="h-[46px] px-2 rounded-md text-left flex flex-col justify-center transition-colors cursor-pointer disabled:opacity-50"
                    style={
                      isActive
                        ? {
                            backgroundColor: activeBg,
                            border: `1px solid ${activeBorder}`,
                            color: "var(--sb-text)",
                          }
                        : {
                            backgroundColor: "var(--sb-panel-2)",
                            border: "1px solid var(--sb-border)",
                            color: "var(--sb-text-2)",
                          }
                    }
                  >
                    <span className="text-[12px] font-medium leading-tight flex items-center justify-between">
                      <span>{g} {t(lang, namesZh[g], namesEn[g])}</span>
                      {isActive && (
                        <span
                          className="w-1.5 h-1.5 rounded-full"
                          style={{ backgroundColor: activeColor }}
                        />
                      )}
                    </span>
                    <span className="sb-mono text-[10px] sb-muted mt-0.5">
                      {GEAR_RPMS[g]}
                    </span>
                  </button>
                );
              })}

              <button
                disabled={busy}
                onClick={() => handleQuickGear("off")}
                className="h-[46px] px-2 rounded-md text-left flex flex-col justify-center transition-colors cursor-pointer disabled:opacity-50"
                style={
                  ev?.manual_override_active &&
                  ev.resolved_action.cooling?.kind === "FanOff"
                    ? {
                        backgroundColor: "var(--sb-panel-hover)",
                        border: "1px solid var(--sb-border-strong)",
                        color: "var(--sb-text)",
                      }
                    : {
                        backgroundColor: "var(--sb-panel-2)",
                        border: "1px solid var(--sb-border)",
                        color: "var(--sb-text-2)",
                      }
                }
              >
                <span className="text-[12px] font-medium leading-tight">
                  {t(lang, "停转", "Off")}
                </span>
                <span className="sb-mono text-[10px] sb-muted mt-0.5">0</span>
              </button>
            </div>
          </div>

          {/* RPM trend sparkline */}
          <div
            className="pt-2.5 flex flex-col gap-1"
            style={{ borderTop: "1px solid var(--sb-border)" }}
          >
            <div className="flex items-center justify-between text-[10px] sb-muted">
              <span>{t(lang, "转速趋势 (近 60 秒)", "RPM Trend (60s)")}</span>
              <span className="sb-mono">0 – 4000 RPM</span>
            </div>
            <Sparkline
              data={historyRpm}
              max={4000}
              stroke="var(--sb-accent)"
              height={36}
            />
          </div>
        </div>
      </section>

      {/* Thermal Cards: CPU & GPU */}
      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        <section className="sb-surface p-4 space-y-3">
          <div className="flex items-center justify-between">
            <span className="inline-flex items-center gap-2 text-[12px] font-medium sb-text-2">
              <Cpu className="w-3.5 h-3.5" style={{ color: "var(--sb-muted)" }} />
              CPU
            </span>
            <span
              className="text-[10.5px] px-1.5 py-0.5 rounded sb-muted"
              style={{
                backgroundColor: "var(--sb-panel-2)",
                border: "1px solid var(--sb-border)",
              }}
            >
              {formatSensorSource(tel?.cpu_temp_source, lang)}
            </span>
          </div>
          <div className="flex items-baseline justify-between">
            <span className="sb-mono text-[26px] font-semibold tracking-tight leading-none">
              {tel ? `${tel.cpu_load_pct.toFixed(1)}%` : "--"}
            </span>
            <span className="inline-flex items-center gap-1 sb-mono text-[14px] font-medium sb-text-2">
              <Thermometer className="w-3.5 h-3.5" style={{ color: "var(--sb-muted)" }} />
              {formatTemp(tel?.cpu_temp_c, tempUnit)}
            </span>
          </div>
          <Sparkline
            data={historyCpu}
            max={100}
            stroke="var(--sb-text-2)"
            height={38}
          />
        </section>

        <section className="sb-surface p-4 space-y-3">
          <div className="flex items-center justify-between gap-2">
            <span className="inline-flex items-center gap-2 text-[12px] font-medium sb-text-2">
              <Thermometer className="w-3.5 h-3.5" style={{ color: "var(--sb-muted)" }} />
              GPU
            </span>
            <span
              className="sb-mono text-[10px] px-1.5 py-0.5 rounded sb-muted truncate max-w-[200px]"
              style={{
                backgroundColor: "var(--sb-panel-2)",
                border: "1px solid var(--sb-border)",
              }}
            >
              {tel?.gpu_name?.replace("NVIDIA GeForce ", "") ?? "N/A"}
            </span>
          </div>
          <div className="flex items-baseline justify-between">
            <span className="sb-mono text-[26px] font-semibold tracking-tight leading-none">
              {tel?.gpu_load_pct != null ? `${tel.gpu_load_pct.toFixed(0)}%` : "--"}
            </span>
            <span
              className="inline-flex items-center gap-1 sb-mono text-[14px] font-medium"
              style={{
                color:
                  (tel?.gpu_temp_c ?? 0) >= 80
                    ? "var(--sb-danger)"
                    : (tel?.gpu_temp_c ?? 0) >= 70
                      ? "var(--sb-warn)"
                      : "var(--sb-accent)",
              }}
            >
              <Thermometer className="w-3.5 h-3.5" />
              {formatTemp(tel?.gpu_temp_c, tempUnit)}
            </span>
          </div>
          <Sparkline
            data={historyGpu}
            max={100}
            stroke="var(--sb-accent)"
            height={38}
          />
        </section>
      </div>

      {/* Unified System Metrics Strip */}
      <section className="sb-surface grid grid-cols-1 md:grid-cols-3 divide-y md:divide-y-0 md:divide-x divide-[var(--sb-border)]">
        {/* Memory */}
        <div className="p-4 space-y-2.5">
          <div className="flex items-center justify-between text-[12px]">
            <span className="inline-flex items-center gap-1.5 font-medium sb-text-2">
              <MemoryStick className="w-3.5 h-3.5" style={{ color: "var(--sb-muted)" }} />
              {t(lang, "内存", "Memory")}
            </span>
            <span className="sb-mono text-[12px]">
              {tel
                ? `${tel.mem_used_gb.toFixed(1)} / ${tel.mem_total_gb.toFixed(1)} GB`
                : "--"}
            </span>
          </div>
          <div
            className="h-1 rounded-full overflow-hidden"
            style={{ backgroundColor: "var(--sb-track)" }}
          >
            <div
              className="h-full rounded-full transition-all duration-300"
              style={{
                width: `${memPct}%`,
                backgroundColor: memPct >= 88 ? "var(--sb-warn)" : "var(--sb-accent)",
              }}
            />
          </div>
          <div className="text-[11px] sb-muted sb-mono">
            {tel ? `${memPct.toFixed(0)}% ${t(lang, "已使用", "used")}` : "--"}
          </div>
        </div>

        {/* Disk */}
        <div className="p-4 space-y-2.5">
          <div className="flex items-center justify-between text-[12px]">
            <span className="inline-flex items-center gap-1.5 font-medium sb-text-2">
              <HardDrive className="w-3.5 h-3.5" style={{ color: "var(--sb-muted)" }} />
              {t(lang, "磁盘", "Storage")}
            </span>
            <span className="sb-mono text-[12px]">
              {tel
                ? `${tel.disk_used_gb.toFixed(0)} / ${tel.disk_total_gb.toFixed(0)} GB`
                : "--"}
            </span>
          </div>
          <div
            className="h-1 rounded-full overflow-hidden"
            style={{ backgroundColor: "var(--sb-track)" }}
          >
            <div
              className="h-full rounded-full transition-all duration-300"
              style={{
                width: `${diskPct}%`,
                backgroundColor: "var(--sb-text-2)",
              }}
            />
          </div>
          <div className="text-[11px] sb-muted sb-mono">
            {tel ? `${diskPct.toFixed(0)}% ${t(lang, "已占用", "allocated")}` : "--"}
          </div>
        </div>

        {/* Network & Power */}
        <div className="p-4 space-y-2.5">
          <div className="flex items-center justify-between text-[12px]">
            <span className="inline-flex items-center gap-1.5 font-medium sb-text-2">
              <Network className="w-3.5 h-3.5" style={{ color: "var(--sb-muted)" }} />
              {t(lang, "网络与电源", "Net & Power")}
            </span>
            <span className="inline-flex items-center gap-1 text-[11px] sb-text-2">
              {tel?.power.on_ac ? (
                <BatteryCharging className="w-3.5 h-3.5" style={{ color: "var(--sb-accent)" }} />
              ) : (
                <BatteryMedium className="w-3.5 h-3.5" style={{ color: "var(--sb-warn)" }} />
              )}
              <span className="sb-mono">
                {tel?.power.on_ac
                  ? `AC${tel.power.battery_pct != null ? ` · ${tel.power.battery_pct}%` : ""}`
                  : tel?.power.battery_pct != null
                    ? `${tel.power.battery_pct}%`
                    : t(lang, "电池", "Battery")}
              </span>
            </span>
          </div>
          <div className="flex items-center gap-4 sb-mono text-[12px]">
            <span style={{ color: "var(--sb-text)" }}>
              ↓ {tel ? `${tel.net_rx_kbps.toFixed(1)}` : "--"}
              <span className="sb-muted text-[10px] ml-0.5">KB/s</span>
            </span>
            <span className="sb-text-2">
              ↑ {tel ? `${tel.net_tx_kbps.toFixed(1)}` : "--"}
              <span className="sb-muted text-[10px] ml-0.5">KB/s</span>
            </span>
          </div>
          <div className="text-[11px] sb-muted">
            {tel?.power.on_ac
              ? t(lang, "交流电源供电中", "Connected to AC power")
              : t(lang, "正在使用电池供电", "Running on battery")}
          </div>
        </div>
      </section>

      {/* Subtle sensor hint when CPU temp source is not configured */}
      {tel && tel.cpu_temp_c == null && (
        <div
          className="rounded-lg px-4 py-2.5 flex flex-wrap items-center justify-between gap-2 text-[12px]"
          style={{
            backgroundColor: "var(--sb-panel)",
            border: "1px solid var(--sb-border)",
          }}
        >
          <span className="inline-flex items-center gap-2 sb-text-2">
            <Info className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--sb-muted)" }} />
            {t(
              lang,
              "未检测到 HWiNFO64 共享内存或 LHM 接口，温控曲线当前仅依据 GPU 温度运行。",
              "No HWiNFO64 shared memory or LHM endpoint found; curves currently use GPU temperature.",
            )}
          </span>
          <button
            onClick={onOpenSettings}
            className="sb-btn-ghost !h-6 text-[11px]"
            style={{ color: "var(--sb-accent)" }}
          >
            {t(lang, "前往设置", "Configure")}
          </button>
        </div>
      )}
    </div>
  );
};
