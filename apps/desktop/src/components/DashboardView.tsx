import React, { useEffect, useId, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  BatteryCharging,
  BatteryMedium,
  ChevronRight,
  Cpu,
  HardDrive,
  Info,
  MemoryStick,
  Network,
  RefreshCw,
  Search,
  Shield,
  ShieldAlert,
  SlidersHorizontal,
  Thermometer,
} from "lucide-react";
import type { AppConfig, EngineStatus, GearPreset, OverrideRequest } from "../lib/types";
import { isTauri } from "../lib/api";
import { formatGearSource, formatSensorSource, formatTemp, t } from "../lib/i18n";
import { GearPresetsEditor } from "./GearPresetsEditor";

const DEFAULT_GEARS: GearPreset[] = [
  { gear: 1, label_zh: "低噪", label_en: "Quiet", rpm: 1200 },
  { gear: 2, label_zh: "平衡", label_en: "Balanced", rpm: 2134 },
  { gear: 3, label_zh: "强效", label_en: "High", rpm: 3067 },
  { gear: 4, label_zh: "超频", label_en: "Max", rpm: 3534 },
];

interface Props {
  status: EngineStatus;
  config: AppConfig;
  lang: string;
  tempUnit: string;
  historyCpu: number[];
  historyGpu: number[];
  historyCpuTemp?: number[];
  historyGpuTemp?: number[];
  historyRpm: number[];
  reconnecting?: boolean;
  conflictErr?: string | null;
  onDismissConflictErr?: () => void;
  onSaveConfig: (cfg: AppConfig) => Promise<void>;
  onRefreshStatus: () => Promise<void>;
  onOverride: (req: OverrideRequest) => Promise<void>;
  onReconnect: () => Promise<void>;
  onStopConflicts: () => Promise<void>;
  onOpenSettings: () => void;
  onOpenDeviceDiscovery: () => void;
  onNavigateTab: (tab: "cooling" | "rules") => void;
  onRestartAsAdmin: () => Promise<{ ok: boolean }>;
}

function useAnimatedNumber(target: number, enabled: boolean): number {
  const [value, setValue] = useState(target);
  const valueRef = useRef(target);
  const targetRef = useRef(target);
  targetRef.current = target;

  useEffect(() => {
    const prefersReduced =
      typeof window !== "undefined" &&
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    if (!enabled || prefersReduced) {
      valueRef.current = target;
      setValue(target);
      return;
    }

    let rafId = 0;
    let lastTime = performance.now();

    const step = (now: number) => {
      const dt = Math.min(0.1, Math.max(0.001, (now - lastTime) / 1000));
      lastTime = now;
      const diff = targetRef.current - valueRef.current;
      if (Math.abs(diff) < 0.5) {
        valueRef.current = targetRef.current;
        setValue(targetRef.current);
        return;
      }
      const k = 1 - Math.exp(-dt * 9);
      valueRef.current += diff * k;
      setValue(valueRef.current);
      rafId = requestAnimationFrame(step);
    };

    if (Math.abs(target - valueRef.current) >= 0.5) {
      rafId = requestAnimationFrame(step);
    }
    return () => {
      if (rafId) cancelAnimationFrame(rafId);
    };
  }, [target, enabled]);

  return value;
}

function buildSmoothPath(coords: [number, number][]): string {
  if (coords.length === 0) return "";
  if (coords.length === 1) return `M ${coords[0][0].toFixed(1)} ${coords[0][1].toFixed(1)}`;
  let d = `M ${coords[0][0].toFixed(1)} ${coords[0][1].toFixed(1)}`;
  for (let i = 0; i < coords.length - 1; i++) {
    const p0 = coords[Math.max(0, i - 1)];
    const p1 = coords[i];
    const p2 = coords[i + 1];
    const p3 = coords[Math.min(coords.length - 1, i + 2)];
    const c1x = p1[0] + (p2[0] - p0[0]) / 6;
    const c1y = p1[1] + (p2[1] - p0[1]) / 6;
    const c2x = p2[0] - (p3[0] - p1[0]) / 6;
    const c2y = p2[1] - (p3[1] - p1[1]) / 6;
    d += ` C ${c1x.toFixed(1)} ${c1y.toFixed(1)}, ${c2x.toFixed(1)} ${c2y.toFixed(1)}, ${p2[0].toFixed(1)} ${p2[1].toFixed(1)}`;
  }
  return d;
}

function getThermalMeta(
  tempC: number | null | undefined,
  kind: "cpu" | "gpu",
  lang: string,
): { color: string; bg: string; border: string; label: string } {
  if (tempC == null) {
    return {
      color: "var(--sb-muted)",
      bg: "var(--sb-panel-2)",
      border: "var(--sb-border)",
      label: t(lang, "无数据", "N/A"),
    };
  }
  const high = kind === "cpu" ? 85 : 80;
  const warm = kind === "cpu" ? 72 : 70;
  const cool = kind === "cpu" ? 50 : 48;
  if (tempC >= high) {
    return {
      color: "var(--sb-danger)",
      bg: "var(--sb-danger-soft)",
      border: "var(--sb-danger-border)",
      label: t(lang, "高温", "Hot"),
    };
  }
  if (tempC >= warm) {
    return {
      color: "var(--sb-warn)",
      bg: "var(--sb-warn-soft)",
      border: "var(--sb-warn-border)",
      label: t(lang, "偏高", "Warm"),
    };
  }
  if (tempC <= cool) {
    return {
      color: kind === "gpu" ? "var(--sb-cyan)" : "var(--sb-accent)",
      bg: kind === "gpu" ? "var(--sb-cyan-soft)" : "var(--sb-accent-soft)",
      border: kind === "gpu" ? "var(--sb-cyan-border)" : "var(--sb-accent-border)",
      label: t(lang, "凉爽", "Cool"),
    };
  }
  return {
    color: kind === "gpu" ? "var(--sb-cyan)" : "var(--sb-accent)",
    bg: kind === "gpu" ? "var(--sb-cyan-soft)" : "var(--sb-accent-soft)",
    border: kind === "gpu" ? "var(--sb-cyan-border)" : "var(--sb-accent-border)",
    label: t(lang, "正常", "Normal"),
  };
}

function Sparkline({
  data,
  max,
  stroke,
  height = 42,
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
  const padX = 4;
  const coords: [number, number][] = data.map((v, i) => {
    const x = padX + (i / Math.max(1, data.length - 1)) * (w - padX * 2);
    const y = h - Math.min(1, Math.max(0, v / max)) * (h - 8) - 4;
    return [x, y];
  });
  const linePath = buildSmoothPath(coords);
  const first = coords[0];
  const last = coords[coords.length - 1];
  const areaPath = `${linePath} L ${last[0].toFixed(1)} ${h} L ${first[0].toFixed(1)} ${h} Z`;

  return (
    <div className="relative w-full" style={{ height }}>
      <svg
        viewBox={`0 0 ${w} ${h}`}
        preserveAspectRatio="none"
        className="w-full h-full overflow-visible"
      >
        <defs>
          <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor={stroke} stopOpacity="0.26" />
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
        <path d={areaPath} fill={`url(#${gradId})`} />
        <path
          d={linePath}
          fill="none"
          stroke={stroke}
          strokeWidth="1.85"
          strokeLinecap="round"
          strokeLinejoin="round"
          vectorEffect="non-scaling-stroke"
        />
      </svg>
      <span
        className="pointer-events-none absolute w-2.5 h-2.5 -translate-x-1/2 -translate-y-1/2"
        style={{
          left: `${(last[0] / w) * 100}%`,
          top: `${(last[1] / h) * 100}%`,
        }}
      >
        <span
          className="sb-pulse-ring absolute inset-0 rounded-full"
          style={{ backgroundColor: stroke }}
        />
        <span
          className="absolute inset-[1.5px] rounded-full"
          style={{
            backgroundColor: stroke,
            boxShadow: `0 0 8px ${stroke}`,
          }}
        />
      </span>
    </div>
  );
}

function FanRotorIcon({ rpm, color }: { rpm: number; color: string }) {
  const paused = rpm <= 50;
  const duration = paused
    ? 1.8
    : Math.max(0.24, Math.min(1.8, 1300 / Math.max(400, rpm)));
  return (
    <svg
      width="14"
      height="14"
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
      className={`sb-fan-rotor shrink-0 ${paused ? "is-paused" : ""}`}
      style={{ ["--fan-duration" as string]: `${duration.toFixed(2)}s` }}
    >
      <circle cx="12" cy="12" r="2.2" fill={color} />
      {[0, 72, 144, 216, 288].map((deg) => (
        <path
          key={deg}
          d="M12 9.8C12.2 6.8 14.3 4.3 16.5 4.4C17.4 4.4 17.7 5.5 16.9 6.6C15.8 8 14.3 9.2 13.3 10.3"
          fill={color}
          opacity="0.92"
          transform={`rotate(${deg} 12 12)`}
        />
      ))}
    </svg>
  );
}

function TachometerDial({
  rpm,
  targetRpm,
  maxRpm = 4000,
  connected,
  lang,
}: {
  rpm: number;
  targetRpm: number | null;
  maxRpm?: number;
  connected: boolean;
  lang: string;
}) {
  const glowId = useId().replace(/:/g, "");
  const effectiveMax = Math.max(1000, maxRpm);
  const displayRpm = useAnimatedNumber(connected ? rpm : 0, connected);
  const displayPct = Math.min(1, Math.max(0, displayRpm / effectiveMax));
  const targetPct =
    targetRpm != null ? Math.min(1, Math.max(0, targetRpm / effectiveMax)) : null;

  const cx = 110;
  const cy = 108;
  const r = 80;
  const startAngle = 140;
  const sweep = 260;

  const toXY = (deg: number, radius = r) => {
    const rad = (deg * Math.PI) / 180;
    return [cx + radius * Math.cos(rad), cy + radius * Math.sin(rad)];
  };

  const fullArcPath = (() => {
    const [x1, y1] = toXY(startAngle);
    const [x2, y2] = toXY(startAngle + sweep);
    return `M ${x1.toFixed(2)} ${y1.toFixed(2)} A ${r} ${r} 0 1 1 ${x2.toFixed(2)} ${y2.toFixed(2)}`;
  })();

  const arcSegmentPath = (fromFrac: number, toFrac: number) => {
    const a = Math.min(fromFrac, toFrac);
    const b = Math.max(fromFrac, toFrac);
    if (b - a < 0.004) return "";
    const startDeg = startAngle + sweep * a;
    const endDeg = startAngle + sweep * b;
    const [x1, y1] = toXY(startDeg);
    const [x2, y2] = toXY(endDeg);
    const large = endDeg - startDeg > 180 ? 1 : 0;
    return `M ${x1.toFixed(2)} ${y1.toFixed(2)} A ${r} ${r} 0 ${large} 1 ${x2.toFixed(2)} ${y2.toFixed(2)}`;
  };

  const ticks = Array.from({ length: 41 }, (_, i) => {
    const frac = i / 40;
    const deg = startAngle + sweep * frac;
    const isMajor = i % 10 === 0;
    const isMid = !isMajor && i % 5 === 0;
    const innerR = r - (isMajor ? 16 : isMid ? 12 : 9);
    const outerR = r - 6;
    const [x1, y1] = toXY(deg, innerR);
    const [x2, y2] = toXY(deg, outerR);
    const reached = connected && frac <= displayPct + 0.004;
    const tickColor =
      frac >= 0.8
        ? "var(--sb-danger)"
        : frac >= 0.625
          ? "var(--sb-warn)"
          : "var(--sb-accent)";
    return { x1, y1, x2, y2, isMajor, isMid, reached, tickColor, i };
  });

  const fmtK = (v: number) =>
    v === 0 ? "0" : v % 1000 === 0 ? `${v / 1000}K` : `${(v / 1000).toFixed(1)}K`;
  const majorLabels = [
    { frac: 0, text: "0" },
    { frac: 0.25, text: fmtK(Math.round(effectiveMax * 0.25)) },
    { frac: 0.5, text: fmtK(Math.round(effectiveMax * 0.5)) },
    { frac: 0.75, text: fmtK(Math.round(effectiveMax * 0.75)) },
    { frac: 1, text: fmtK(effectiveMax) },
  ];

  const zoneColor =
    displayPct >= 0.8
      ? "var(--sb-danger)"
      : displayPct >= 0.625
        ? "var(--sb-warn)"
        : "var(--sb-accent)";

  const rampingDelta =
    connected && targetRpm != null ? targetRpm - Math.round(displayRpm) : 0;
  const isRamping = Math.abs(rampingDelta) > 60;
  const displayDeg = startAngle + sweep * displayPct;
  const targetDeg = targetPct != null ? startAngle + sweep * targetPct : startAngle;

  const segAccent = connected && displayPct > 0.002 ? arcSegmentPath(0, Math.min(displayPct, 0.625)) : "";
  const segWarn = connected && displayPct > 0.625 ? arcSegmentPath(0.625, Math.min(displayPct, 0.8)) : "";
  const segDanger = connected && displayPct > 0.8 ? arcSegmentPath(0.8, displayPct) : "";

  return (
    <div
      role="meter"
      aria-valuemin={0}
      aria-valuemax={effectiveMax}
      aria-valuenow={connected ? Math.round(displayRpm) : 0}
      aria-label={t(lang, "散热器风扇转速 (RPM)", "Cooler fan speed RPM")}
      className="relative w-[224px] h-[206px] shrink-0 flex items-center justify-center select-none"
    >
      <svg viewBox="0 0 220 202" className="w-full h-full overflow-visible">
        <defs>
          <radialGradient id={glowId} cx="50%" cy="46%" r="54%">
            <stop offset="0%" stopColor={zoneColor} stopOpacity="0.22" />
            <stop offset="60%" stopColor={zoneColor} stopOpacity="0.06" />
            <stop offset="100%" stopColor={zoneColor} stopOpacity="0" />
          </radialGradient>
        </defs>

        {/* Outer machined bezel ring */}
        <circle
          cx={cx}
          cy={cy}
          r={r + 12}
          fill="none"
          stroke="var(--sb-border)"
          strokeWidth="1"
        />
        <circle
          cx={cx}
          cy={cy}
          r={r + 9}
          fill="none"
          stroke="var(--sb-border)"
          strokeWidth="0.6"
          strokeDasharray="2 4"
          opacity="0.7"
        />

        {/* Inner recessed dial plate */}
        <circle
          cx={cx}
          cy={cy}
          r={r - 19}
          fill="var(--sb-panel-2)"
          stroke="var(--sb-border-strong)"
          strokeWidth="0.9"
        />
        <circle
          cx={cx}
          cy={cy}
          r={r - 24}
          fill="none"
          stroke="var(--sb-border)"
          strokeWidth="0.6"
          opacity="0.65"
        />
        {connected && (
          <circle
            className="sb-dial-glow"
            cx={cx}
            cy={cy}
            r={r - 20}
            fill={`url(#${glowId})`}
          />
        )}

        {/* 41 calibrated radial ticks */}
        {ticks.map((tk) => (
          <line
            key={tk.i}
            x1={tk.x1}
            y1={tk.y1}
            x2={tk.x2}
            y2={tk.y2}
            stroke={tk.reached ? tk.tickColor : "var(--sb-border-strong)"}
            strokeWidth={tk.isMajor ? 1.8 : tk.isMid ? 1.3 : 0.9}
            strokeLinecap="round"
            opacity={tk.reached ? 0.98 : tk.isMajor ? 0.78 : 0.38}
          />
        ))}

        {/* Major scale labels */}
        {majorLabels.map((lbl) => {
          const deg = startAngle + sweep * lbl.frac;
          const [lx, ly] = toXY(deg, r + 21);
          return (
            <text
              key={lbl.text}
              x={lx.toFixed(1)}
              y={(ly + 3).toFixed(1)}
              fill="var(--sb-muted)"
              fontSize="8.5"
              fontWeight="500"
              textAnchor="middle"
              className="sb-mono"
            >
              {lbl.text}
            </text>
          );
        })}

        {/* Base track */}
        <path
          d={fullArcPath}
          fill="none"
          stroke="var(--sb-track)"
          strokeWidth="7.5"
          strokeLinecap="round"
        />

        {/* Target delta dashed arc while ramping */}
        {isRamping && targetPct != null && (
          <path
            d={arcSegmentPath(displayPct, targetPct)}
            fill="none"
            stroke={zoneColor}
            strokeWidth="2.5"
            strokeDasharray="3.5 4"
            strokeLinecap="round"
            opacity="0.72"
          />
        )}

        {/* Soft bounded glow under active segmented arcs */}
        {segAccent && (
          <path
            d={segAccent}
            fill="none"
            stroke="var(--sb-accent)"
            strokeWidth="12.5"
            strokeLinecap="round"
            opacity="0.22"
          />
        )}
        {segWarn && (
          <path
            d={segWarn}
            fill="none"
            stroke="var(--sb-warn)"
            strokeWidth="12.5"
            strokeLinecap="round"
            opacity="0.22"
          />
        )}
        {segDanger && (
          <path
            d={segDanger}
            fill="none"
            stroke="var(--sb-danger)"
            strokeWidth="12.5"
            strokeLinecap="round"
            opacity="0.22"
          />
        )}

        {/* Active segmented progress arcs matching calibrated tick thresholds */}
        {segAccent && (
          <path
            d={segAccent}
            fill="none"
            stroke="var(--sb-accent)"
            strokeWidth="7.5"
            strokeLinecap="round"
          />
        )}
        {segWarn && (
          <path
            d={segWarn}
            fill="none"
            stroke="var(--sb-warn)"
            strokeWidth="7.5"
            strokeLinecap="round"
          />
        )}
        {segDanger && (
          <path
            d={segDanger}
            fill="none"
            stroke="var(--sb-danger)"
            strokeWidth="7.5"
            strokeLinecap="round"
          />
        )}

        {/* Animated target caret on outer rim */}
        {connected && targetPct != null && (
          <g
            className="sb-dial-rotate"
            style={{ transform: `rotate(${targetDeg - 90}deg)` }}
          >
            <polygon
              points={`${cx},${cy + r + 5.5} ${cx - 4},${cy + r + 11.5} ${cx + 4},${cy + r + 11.5}`}
              fill={zoneColor}
              opacity="0.95"
            />
          </g>
        )}

        {/* Precision leading-edge pointer & dot */}
        {connected && (
          <g
            style={{
              transformOrigin: `${cx}px ${cy}px`,
              transform: `rotate(${displayDeg - 90}deg)`,
            }}
          >
            <line
              x1={cx}
              y1={cy + r - 18}
              x2={cx}
              y2={cy + r - 7}
              stroke={zoneColor}
              strokeWidth="2.1"
              strokeLinecap="round"
              opacity="0.88"
            />
            <circle cx={cx} cy={cy + r} r="6" fill={zoneColor} opacity="0.28" />
            <circle
              cx={cx}
              cy={cy + r}
              r="3.4"
              fill="var(--sb-panel)"
              stroke={zoneColor}
              strokeWidth="2"
            />
          </g>
        )}
      </svg>

      {/* Center readout */}
      <div className="absolute inset-0 flex flex-col items-center justify-center pb-1">
        <span className="sb-mono text-[34px] font-bold tracking-tight leading-none">
          {connected ? Math.round(displayRpm) : "--"}
        </span>
        <div className="flex items-center gap-1.5 mt-1.5">
          <FanRotorIcon
            rpm={connected ? displayRpm : 0}
            color={connected ? zoneColor : "var(--sb-muted)"}
          />
          <span className="text-[10.5px] font-semibold sb-muted uppercase tracking-wider">
            RPM
          </span>
        </div>
        {connected && targetRpm != null && (
          <span
            className="mt-2 inline-flex items-center gap-1 h-[20px] px-2.5 rounded-full sb-mono text-[10px] font-semibold"
            style={{
              backgroundColor: isRamping ? "var(--sb-panel)" : "var(--sb-panel-2)",
              border: `1px solid ${isRamping ? "var(--sb-border-strong)" : "var(--sb-border)"}`,
              color: isRamping ? zoneColor : "var(--sb-text-2)",
            }}
          >
            {isRamping &&
              (rampingDelta > 0 ? (
                <ArrowUp className="w-2.5 h-2.5" />
              ) : (
                <ArrowDown className="w-2.5 h-2.5" />
              ))}
            {t(lang, "目标", "TGT")} {targetRpm}
          </span>
        )}
      </div>
    </div>
  );
}

export const DashboardView: React.FC<Props> = ({
  status,
  config,
  lang,
  tempUnit,
  historyCpu,
  historyGpu,
  historyCpuTemp = [],
  historyGpuTemp = [],
  historyRpm,
  reconnecting = false,
  conflictErr = null,
  onDismissConflictErr,
  onSaveConfig,
  onRefreshStatus,
  onOverride,
  onReconnect,
  onStopConflicts,
  onOpenSettings,
  onOpenDeviceDiscovery,
  onNavigateTab,
  onRestartAsAdmin,
}) => {
  const [overrideMode, setOverrideMode] = useState<
    "permanent" | "minutes" | "until_rule_change"
  >("until_rule_change");
  const [elevating, setElevating] = useState(false);
  const [customRpm, setCustomRpm] = useState<number>(2000);
  const [customDragging, setCustomDragging] = useState(false);
  const customDraggingRef = useRef(false);
  const [showGearEditor, setShowGearEditor] = useState(false);

  const dev = status.device;
  const caps = dev.capabilities;
  const gears = status.effective_gears?.length
    ? status.effective_gears
    : caps?.gears?.length
      ? caps.gears
      : DEFAULT_GEARS;
  const minRpm = caps?.min_rpm ?? 800;
  const maxRpm = caps?.max_rpm ?? 4000;
  const supportsStepless = caps?.supports_stepless_rpm ?? true;
  const supportsFanOff = caps?.supports_fan_off !== false;
  const tel = status.telemetry;
  const ev = status.evaluation;

  const isFixedRpmActive =
    ev?.manual_override_active && ev.resolved_action.cooling?.kind === "FixedRpm";
  const activeFixedRpm = isFixedRpmActive
    ? (ev?.resolved_action.cooling as { kind: "FixedRpm"; value: number }).value
    : null;
  const displaySliderRpm = customDragging
    ? customRpm
    : activeFixedRpm ?? status.target_rpm ?? customRpm;

  const visibleConflicts = status.conflicts.filter(
    (c) => !dev.connected || !c.name.toLowerCase().includes("blacksharkservice"),
  );

  const handleCustomRpmCommit = async (rpm: number) => {
    setCustomRpm(rpm);
    await onOverride({
      mode: overrideMode,
      minutes: 30,
      action: {
        cooling: { kind: "FixedRpm", value: rpm },
        max_rpm_cap: null,
        rgb_switch: null,
        rgb_effect: null,
        lcd_switch: null,
      },
    });
  };

  const handleQuickGear = async (gear: number | "auto" | "off") => {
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
  };

  const memPct = Math.min(100, Math.max(0, tel?.mem_usage_pct ?? 0));
  const diskPct = Math.min(100, Math.max(0, tel?.disk_usage_pct ?? 0));
  const cpuLoadPct = Math.min(100, Math.max(0, tel?.cpu_load_pct ?? 0));
  const gpuLoadPct = Math.min(100, Math.max(0, tel?.gpu_load_pct ?? 0));
  const cpuMeta = getThermalMeta(tel?.cpu_temp_c, "cpu", lang);
  const gpuMeta = getThermalMeta(tel?.gpu_temp_c, "gpu", lang);

  return (
    <div className="space-y-4">
      {/* Official service conflict notice */}
      {visibleConflicts.length > 0 && (
        <div
          className="rounded-xl px-4 py-3 flex flex-wrap items-center justify-between gap-3"
          style={{
            backgroundColor: "var(--sb-warn-soft)",
            border: "1px solid var(--sb-warn-border)",
          }}
        >
          <div className="flex items-center gap-2.5 min-w-0">
            <span
              className="w-7 h-7 rounded-lg inline-flex items-center justify-center shrink-0"
              style={{
                backgroundColor: "var(--sb-panel)",
                border: "1px solid var(--sb-warn-border)",
                color: "var(--sb-warn)",
              }}
            >
              <ShieldAlert className="w-4 h-4" />
            </span>
            <div className="text-[12px] min-w-0">
              <span className="font-semibold" style={{ color: "var(--sb-text)" }}>
                {t(lang, "官方服务正在占用蓝牙通道：", "Official service holds BLE lock: ")}
              </span>
              <span className="sb-mono sb-text-2">
                {visibleConflicts.map((c) => `${c.name} (${c.pid})`).join(", ")}
              </span>
            </div>
          </div>
          <button
            type="button"
            disabled={reconnecting}
            onClick={onStopConflicts}
            className="sb-btn-secondary !h-8 !px-3 text-[11.5px]"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${reconnecting ? "animate-spin" : ""}`} />
            {t(lang, "释放占用并重连", "Release & Reconnect")}
          </button>
        </div>
      )}

      {conflictErr && (
        <div
          role="alert"
          className="rounded-xl px-4 py-2.5 flex items-center justify-between gap-3 text-[12px]"
          style={{
            backgroundColor: "var(--sb-danger-soft)",
            border: "1px solid var(--sb-danger-border)",
            color: "var(--sb-danger)",
          }}
        >
          <span className="min-w-0 truncate">
            {t(lang, "释放占用失败：", "Failed to release conflict: ")}
            {conflictErr}
          </span>
          {onDismissConflictErr && (
            <button
              type="button"
              onClick={onDismissConflictErr}
              className="text-[11px] font-medium px-2 h-6 rounded hover:opacity-80 cursor-pointer shrink-0"
            >
              {t(lang, "关闭", "Dismiss")}
            </button>
          )}
        </div>
      )}

      {!dev.connected && dev.last_error && (
        <div
          className="rounded-xl px-4 py-2.5 text-[12px] sb-text-2"
          style={{
            backgroundColor: "var(--sb-panel-2)",
            border: "1px solid var(--sb-border)",
          }}
        >
          <span className="font-semibold" style={{ color: "var(--sb-warn)" }}>
            {t(lang, "上次连接异常：", "Last connection error: ")}
          </span>
          <span className="sb-mono">{dev.last_error}</span>
        </div>
      )}

      {/* Primary Cooler Instrument Hero Panel */}
      <section className="sb-surface-hero p-5 flex flex-col lg:flex-row items-center gap-6">
        <TachometerDial
          rpm={dev.current_rpm ?? 0}
          targetRpm={status.target_rpm}
          maxRpm={maxRpm}
          connected={dev.connected}
          lang={lang}
        />

        <div className="flex-1 w-full min-w-0 space-y-4">
          {/* Device header */}
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="space-y-2 min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h2 className="text-[17px] font-semibold tracking-tight">
                  {dev.transport?.device_name ||
                    (dev.model === "Brb03"
                      ? "BS BRB03 Cooler"
                      : dev.model === "GenericJieLi"
                        ? "Generic JieLi Cooler"
                        : dev.model === "Brb02"
                          ? "BS BRB02 Cooler Pro"
                          : t(lang, "智能散热器（未连接）", "Smart Cooler (Offline)"))}
                </h2>
                {dev.connected &&
                  dev.brand &&
                  !(dev.transport?.device_name ?? "")
                    .toLowerCase()
                    .includes(dev.brand.toLowerCase()) && (
                    <span
                      className="text-[10.5px] font-medium h-5 px-2 inline-flex items-center rounded-md sb-text-2"
                      style={{
                        backgroundColor: "var(--sb-panel-2)",
                        border: "1px solid var(--sb-border)",
                      }}
                    >
                      {dev.brand}
                    </span>
                  )}
                <span
                  className="inline-flex items-center gap-1.5 h-5 px-2 rounded-md text-[10.5px] font-semibold"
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
                  <span className="relative flex w-1.5 h-1.5">
                    {dev.connected && (
                      <span
                        className="sb-pulse-ring absolute inset-0 rounded-full"
                        style={{ backgroundColor: "var(--sb-accent)" }}
                      />
                    )}
                    <span
                      className="relative inline-flex w-1.5 h-1.5 rounded-full"
                      style={{
                        backgroundColor: dev.connected ? "var(--sb-accent)" : "var(--sb-danger)",
                      }}
                    />
                  </span>
                  {dev.connected
                    ? t(lang, "已连接", "Connected")
                    : t(lang, "未连接", "Offline")}
                </span>
                {dev.connected && (
                  <span
                    className="sb-mono text-[10.5px] h-5 px-1.5 inline-flex items-center rounded-md sb-text-2"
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
                    className="sb-mono text-[10.5px] h-5 px-1.5 inline-flex items-center rounded-md sb-text-2"
                    style={{
                      backgroundColor: "var(--sb-panel-2)",
                      border: "1px solid var(--sb-border)",
                    }}
                  >
                    FW {dev.firmware_version}
                  </span>
                )}
              </div>

              <div className="flex flex-wrap items-center gap-2 text-[12px]">
                <button
                  type="button"
                  onClick={() => onNavigateTab(ev?.winning_rule_id ? "rules" : "cooling")}
                  className="inline-flex items-center gap-1.5 h-6 pl-2.5 pr-1.5 rounded-full sb-text-2 hover:text-[var(--sb-text)] cursor-pointer transition-colors max-w-full"
                  style={{
                    backgroundColor: "var(--sb-panel-2)",
                    border: "1px solid var(--sb-border)",
                  }}
                  title={t(
                    lang,
                    ev?.winning_rule_id
                      ? "点击前往「程序规则」编辑命中规则"
                      : "点击前往「温控曲线」调整默认策略",
                    ev?.winning_rule_id
                      ? "Click to edit matched rule in App Rules"
                      : "Click to adjust default curve in Fan Curves",
                  )}
                >
                  <span className="truncate">
                    {ev?.summary ?? t(lang, "等待控制引擎就绪", "Waiting for control engine")}
                  </span>
                  <ChevronRight className="w-3.5 h-3.5 shrink-0 opacity-65" />
                </button>
                {ev?.manual_override_active && (
                  <span
                    className="text-[10.5px] font-semibold h-6 px-2 inline-flex items-center rounded-full"
                    style={{
                      backgroundColor: "var(--sb-warn-soft)",
                      color: "var(--sb-warn)",
                      border: "1px solid var(--sb-warn-border)",
                    }}
                  >
                    {t(lang, "手动接管", "Override")}
                  </span>
                )}
              </div>
            </div>

            <div className="flex items-center gap-2 shrink-0">
              <button
                type="button"
                onClick={onOpenDeviceDiscovery}
                className="sb-btn-secondary !h-8"
              >
                <Search className="w-3.5 h-3.5" />
                {t(lang, "切换 / 扫描", "Scan")}
              </button>
              <button
                type="button"
                disabled={reconnecting}
                onClick={onReconnect}
                className="sb-btn-secondary !h-8"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${reconnecting ? "animate-spin" : ""}`} />
                {reconnecting
                  ? t(lang, "连接中...", "Connecting...")
                  : t(lang, "重新连接", "Reconnect")}
              </button>
            </div>
          </div>

          {/* Quick Fan Override bar */}
          <div className="space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
              <div className="flex items-center gap-2">
                <span className="sb-eyebrow">
                  {t(lang, "散热档位", "Fan Mode")}
                </span>
                <span
                  className="text-[10px] px-1.5 h-4.5 inline-flex items-center rounded sb-muted"
                  style={{
                    backgroundColor: "var(--sb-panel-2)",
                    border: "1px solid var(--sb-border)",
                  }}
                >
                  {formatGearSource(status.gear_source, lang)}
                </span>
                <button
                  type="button"
                  onClick={() => setShowGearEditor((v) => !v)}
                  aria-expanded={showGearEditor}
                  className="inline-flex items-center gap-1 text-[10.5px] font-medium px-2 h-5 rounded-md cursor-pointer transition-colors"
                  style={
                    showGearEditor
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
                >
                  <SlidersHorizontal className="w-2.5 h-2.5" />
                  {t(lang, "自定义档位", "Customize Gears")}
                </button>
              </div>
              <div
                className="inline-flex items-center p-0.5 rounded-lg"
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
                      type="button"
                      aria-pressed={active}
                      onClick={() => setOverrideMode(m)}
                      className="px-2.5 h-6 rounded-md text-[11px] font-medium transition-colors cursor-pointer"
                      style={
                        active
                          ? {
                              backgroundColor: "var(--sb-panel)",
                              color: "var(--sb-text)",
                              border: "1px solid var(--sb-border-strong)",
                              boxShadow: "inset 0 1px 0 var(--sb-specular)",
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

            <div
              className={`grid grid-cols-3 gap-2 ${
                supportsFanOff ? "sm:grid-cols-6" : "sm:grid-cols-5"
              }`}
            >
              <button
                type="button"
                aria-pressed={!ev?.manual_override_active}
                onClick={() => handleQuickGear("auto")}
                className="sb-gear-btn relative overflow-hidden h-[56px] px-2.5 rounded-[10px] text-left flex flex-col justify-center cursor-pointer"
                style={
                  !ev?.manual_override_active
                    ? {
                        backgroundColor: "var(--sb-accent-soft)",
                        border: "1px solid var(--sb-accent-border)",
                        boxShadow: "0 0 16px -4px var(--sb-accent-glow)",
                        color: "var(--sb-text)",
                      }
                    : {
                        backgroundColor: "var(--sb-panel-2)",
                        border: "1px solid var(--sb-border)",
                        color: "var(--sb-text-2)",
                      }
                }
              >
                <span
                  className="absolute top-0 left-0 right-0 h-[2.5px]"
                  style={{
                    backgroundColor: !ev?.manual_override_active
                      ? "var(--sb-accent)"
                      : "transparent",
                  }}
                />
                <span className="text-[12.5px] font-semibold leading-tight">
                  {t(lang, "自动", "Auto")}
                </span>
                <span className="sb-mono text-[10px] sb-muted mt-1">
                  {t(lang, "规则调度", "Rules")}
                </span>
              </button>

              {gears.map((gp) => {
                const g = gp.gear;
                const isActive =
                  ev?.manual_override_active &&
                  ev.resolved_action.cooling?.kind === "Gear" &&
                  ev.resolved_action.cooling.value === g;
                const isMax = g === gears[gears.length - 1]?.gear && gears.length >= 4;
                const activeColor = isMax ? "var(--sb-danger)" : "var(--sb-accent)";
                const activeBg = isMax ? "var(--sb-danger-soft)" : "var(--sb-accent-soft)";
                const activeBorder = isMax ? "var(--sb-danger-border)" : "var(--sb-accent-border)";
                const activeGlow = isMax
                  ? "0 0 16px -4px var(--sb-danger-glow)"
                  : "0 0 16px -4px var(--sb-accent-glow)";
                return (
                  <button
                    key={g}
                    type="button"
                    aria-pressed={isActive}
                    onClick={() => handleQuickGear(g)}
                    className="sb-gear-btn relative overflow-hidden h-[56px] px-2.5 rounded-[10px] text-left flex flex-col justify-center cursor-pointer"
                    style={
                      isActive
                        ? {
                            backgroundColor: activeBg,
                            border: `1px solid ${activeBorder}`,
                            boxShadow: activeGlow,
                            color: "var(--sb-text)",
                          }
                        : {
                            backgroundColor: "var(--sb-panel-2)",
                            border: "1px solid var(--sb-border)",
                            color: "var(--sb-text-2)",
                          }
                    }
                  >
                    <span
                      className="absolute top-0 left-0 right-0 h-[2.5px]"
                      style={{
                        backgroundColor: isActive ? activeColor : "transparent",
                      }}
                    />
                    <span className="text-[12.5px] font-semibold leading-tight flex items-center justify-between gap-1">
                      <span className="truncate">
                        {g} {t(lang, gp.label_zh, gp.label_en)}
                      </span>
                      {isActive && (
                        <span
                          className="w-1.5 h-1.5 rounded-full shrink-0"
                          style={{ backgroundColor: activeColor }}
                        />
                      )}
                    </span>
                    <span className="sb-mono text-[10px] sb-muted mt-1">
                      {gp.rpm} RPM
                    </span>
                  </button>
                );
              })}

              {supportsFanOff && (
                <button
                  type="button"
                  aria-pressed={
                    ev?.manual_override_active && ev.resolved_action.cooling?.kind === "FanOff"
                  }
                  onClick={() => handleQuickGear("off")}
                  className="sb-gear-btn relative overflow-hidden h-[56px] px-2.5 rounded-[10px] text-left flex flex-col justify-center cursor-pointer"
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
                  <span
                    className="absolute top-0 left-0 right-0 h-[2.5px]"
                    style={{
                      backgroundColor:
                        ev?.manual_override_active &&
                        ev.resolved_action.cooling?.kind === "FanOff"
                          ? "var(--sb-muted)"
                          : "transparent",
                    }}
                  />
                  <span className="text-[12.5px] font-semibold leading-tight">
                    {t(lang, "停转", "Off")}
                  </span>
                  <span className="sb-mono text-[10px] sb-muted mt-1">0 RPM</span>
                </button>
              )}
            </div>

            {/* Inline gear RPM customization drawer */}
            {showGearEditor && (
              <GearPresetsEditor
                config={config}
                status={status}
                onSaveConfig={onSaveConfig}
                onSynced={onRefreshStatus}
                compact
              />
            )}

            {/* Custom stepless RPM slider */}
            {supportsStepless && (
              <div
                className="sb-inset px-3.5 py-2 flex items-center gap-3 text-[11.5px]"
                style={
                  isFixedRpmActive
                    ? {
                        backgroundColor: "var(--sb-accent-soft)",
                        border: "1px solid var(--sb-accent-border)",
                      }
                    : undefined
                }
              >
                <span className="sb-text-2 font-medium shrink-0">
                  {t(lang, "自定义转速", "Custom RPM")}
                </span>
                <input
                  type="range"
                  min={minRpm}
                  max={maxRpm}
                  step={50}
                  value={Math.min(maxRpm, Math.max(minRpm, displaySliderRpm))}
                  onPointerDown={(e) => {
                    try {
                      e.currentTarget.setPointerCapture(e.pointerId);
                    } catch {
                      // ignore if unsupported
                    }
                    customDraggingRef.current = true;
                    setCustomDragging(true);
                  }}
                  onChange={(e) => {
                    const val = Number(e.target.value);
                    setCustomRpm(val);
                    if (!customDraggingRef.current) {
                      void handleCustomRpmCommit(val);
                    }
                  }}
                  onPointerUp={(e) => {
                    if (!customDraggingRef.current) return;
                    const val = Number((e.target as HTMLInputElement).value);
                    customDraggingRef.current = false;
                    setCustomDragging(false);
                    void handleCustomRpmCommit(val);
                  }}
                  onPointerCancel={() => {
                    customDraggingRef.current = false;
                    setCustomDragging(false);
                  }}
                  className="flex-1 min-w-0"
                  aria-label={t(lang, "自定义转速滑块", "Custom RPM slider")}
                />
                <span
                  className="sb-mono font-semibold text-[11.5px] px-2 h-6 inline-flex items-center rounded-md shrink-0"
                  style={{
                    backgroundColor: "var(--sb-panel)",
                    border: `1px solid ${isFixedRpmActive ? "var(--sb-accent-border)" : "var(--sb-border)"}`,
                    color: isFixedRpmActive ? "var(--sb-accent)" : "var(--sb-text)",
                  }}
                >
                  {Math.round(
                    isFixedRpmActive || customDragging
                      ? displaySliderRpm
                      : Math.min(maxRpm, Math.max(minRpm, displaySliderRpm)),
                  )}{" "}
                  RPM
                </span>
              </div>
            )}
          </div>

          {/* RPM trend sparkline */}
          <div
            className="pt-2.5 flex flex-col gap-1.5"
            style={{ borderTop: "1px solid var(--sb-border)" }}
          >
            <div className="flex items-center justify-between text-[10.5px] sb-muted">
              <span>{t(lang, "转速趋势 (近 60 秒)", "RPM Trend (60s)")}</span>
              <span className="sb-mono">0 – {maxRpm} RPM</span>
            </div>
            <Sparkline
              data={historyRpm}
              max={maxRpm}
              stroke="var(--sb-accent)"
              height={40}
            />
          </div>
        </div>
      </section>

      {/* Thermal Cards: CPU & GPU (Temperature elevated as co-hero) */}
      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        {/* CPU Card */}
        <section className="sb-surface p-4 space-y-3.5">
          <div className="flex items-center justify-between gap-2">
            <span className="inline-flex items-center gap-2.5 text-[13px] font-semibold">
              <span
                className="sb-icon-badge"
                style={{
                  color: "var(--sb-accent)",
                  backgroundColor: "var(--sb-accent-soft)",
                  borderColor: "var(--sb-accent-border)",
                }}
              >
                <Cpu className="w-3.5 h-3.5" />
              </span>
              CPU
            </span>
            <span
              className="text-[10.5px] font-medium px-2 py-0.5 rounded-md sb-muted"
              style={{
                backgroundColor: "var(--sb-panel-2)",
                border: "1px solid var(--sb-border)",
              }}
            >
              {formatSensorSource(tel?.cpu_temp_source, lang)}
            </span>
          </div>

          <div className="flex items-end justify-between gap-4">
            <div className="space-y-1">
              <div className="flex items-center gap-2">
                <span
                  className="sb-mono text-[30px] font-bold tracking-tight leading-none"
                  style={{ color: cpuMeta.color }}
                >
                  {formatTemp(tel?.cpu_temp_c, tempUnit)}
                </span>
                <span
                  className="text-[10.5px] font-semibold px-1.5 h-5 inline-flex items-center rounded-md"
                  style={{
                    backgroundColor: cpuMeta.bg,
                    color: cpuMeta.color,
                    border: `1px solid ${cpuMeta.border}`,
                  }}
                >
                  {cpuMeta.label}
                </span>
              </div>
              <span className="text-[11px] sb-muted block">
                {t(lang, "封装温度", "Package Temp")}
              </span>
            </div>

            <div className="text-right space-y-1.5 min-w-[116px]">
              <div className="sb-mono text-[18px] font-semibold tracking-tight leading-none">
                {tel ? `${tel.cpu_load_pct.toFixed(1)}%` : "--"}
              </div>
              <div
                className="h-1.5 rounded-full overflow-hidden"
                style={{ backgroundColor: "var(--sb-track)" }}
              >
                <div
                  className="h-full rounded-full transition-all duration-300"
                  style={{
                    width: `${cpuLoadPct}%`,
                    backgroundColor: "var(--sb-accent)",
                  }}
                />
              </div>
              <span className="text-[10.5px] sb-muted block">
                {t(lang, "占用率", "Load")}
              </span>
            </div>
          </div>

          <div className="space-y-1">
            <div className="flex items-center justify-between text-[10px] sb-muted">
              <span>
                {historyCpuTemp.length >= 2
                  ? t(lang, "温度趋势 (近 60 秒)", "Temp Trend (60s)")
                  : t(lang, "占用率趋势 (近 60 秒)", "Load Trend (60s)")}
              </span>
              <span className="sb-mono">
                {historyCpuTemp.length >= 2
                  ? `0 – ${formatTemp(105, tempUnit)}`
                  : "0 – 100%"}
              </span>
            </div>
            <Sparkline
              data={historyCpuTemp.length >= 2 ? historyCpuTemp : historyCpu}
              max={historyCpuTemp.length >= 2 ? 105 : 100}
              stroke={historyCpuTemp.length >= 2 ? cpuMeta.color : "var(--sb-accent)"}
              height={42}
            />
          </div>
        </section>

        {/* GPU Card */}
        <section className="sb-surface p-4 space-y-3.5">
          <div className="flex items-center justify-between gap-2">
            <span className="inline-flex items-center gap-2.5 text-[13px] font-semibold">
              <span
                className="sb-icon-badge"
                style={{
                  color: "var(--sb-cyan)",
                  backgroundColor: "var(--sb-cyan-soft)",
                  borderColor: "var(--sb-cyan-border)",
                }}
              >
                <Thermometer className="w-3.5 h-3.5" />
              </span>
              GPU
            </span>
            <span
              className="sb-mono text-[10.5px] px-2 py-0.5 rounded-md sb-muted truncate max-w-[220px]"
              style={{
                backgroundColor: "var(--sb-panel-2)",
                border: "1px solid var(--sb-border)",
              }}
            >
              {tel?.gpu_name?.replace("NVIDIA GeForce ", "") ?? "N/A"}
            </span>
          </div>

          <div className="flex items-end justify-between gap-4">
            <div className="space-y-1">
              <div className="flex items-center gap-2">
                <span
                  className="sb-mono text-[30px] font-bold tracking-tight leading-none"
                  style={{ color: gpuMeta.color }}
                >
                  {formatTemp(tel?.gpu_temp_c, tempUnit)}
                </span>
                <span
                  className="text-[10.5px] font-semibold px-1.5 h-5 inline-flex items-center rounded-md"
                  style={{
                    backgroundColor: gpuMeta.bg,
                    color: gpuMeta.color,
                    border: `1px solid ${gpuMeta.border}`,
                  }}
                >
                  {gpuMeta.label}
                </span>
              </div>
              <span className="text-[11px] sb-muted block">
                {t(lang, "核心温度", "Core Temp")}
              </span>
            </div>

            <div className="text-right space-y-1.5 min-w-[116px]">
              <div className="sb-mono text-[18px] font-semibold tracking-tight leading-none">
                {tel?.gpu_load_pct != null ? `${tel.gpu_load_pct.toFixed(0)}%` : "--"}
              </div>
              <div
                className="h-1.5 rounded-full overflow-hidden"
                style={{ backgroundColor: "var(--sb-track)" }}
              >
                <div
                  className="h-full rounded-full transition-all duration-300"
                  style={{
                    width: `${gpuLoadPct}%`,
                    backgroundColor: "var(--sb-cyan)",
                  }}
                />
              </div>
              <span className="text-[10.5px] sb-muted block">
                {t(lang, "占用率", "Load")}
              </span>
            </div>
          </div>

          <div className="space-y-1">
            <div className="flex items-center justify-between text-[10px] sb-muted">
              <span>
                {historyGpuTemp.length >= 2
                  ? t(lang, "温度趋势 (近 60 秒)", "Temp Trend (60s)")
                  : t(lang, "占用率趋势 (近 60 秒)", "Load Trend (60s)")}
              </span>
              <span className="sb-mono">
                {historyGpuTemp.length >= 2
                  ? `0 – ${formatTemp(105, tempUnit)}`
                  : "0 – 100%"}
              </span>
            </div>
            <Sparkline
              data={historyGpuTemp.length >= 2 ? historyGpuTemp : historyGpu}
              max={historyGpuTemp.length >= 2 ? 105 : 100}
              stroke={historyGpuTemp.length >= 2 ? gpuMeta.color : "var(--sb-cyan)"}
              height={42}
            />
          </div>
        </section>
      </div>

      {/* Unified System Metrics Strip */}
      <section className="sb-surface grid grid-cols-1 md:grid-cols-3 divide-y md:divide-y-0 md:divide-x divide-[var(--sb-border)] overflow-hidden">
        {/* Memory */}
        <div className="p-4 space-y-3">
          <div className="flex items-center justify-between gap-2 text-[12px]">
            <span className="inline-flex items-center gap-2 font-semibold sb-text-2">
              <span className="sb-icon-badge !w-6 !h-6 !rounded-md">
                <MemoryStick className="w-3.5 h-3.5" />
              </span>
              {t(lang, "内存", "Memory")}
            </span>
            <span className="sb-mono text-[12.5px] font-semibold">
              {tel
                ? `${tel.mem_used_gb.toFixed(1)} / ${tel.mem_total_gb.toFixed(1)} GB`
                : "--"}
            </span>
          </div>
          <div
            className="h-1.5 rounded-full overflow-hidden"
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
          <div className="flex items-center justify-between text-[11px] sb-muted">
            <span className="sb-mono">
              {tel ? `${memPct.toFixed(0)}% ${t(lang, "已使用", "used")}` : "--"}
            </span>
            {tel && (
              <span className="sb-mono">
                {Math.max(0, tel.mem_total_gb - tel.mem_used_gb).toFixed(1)} GB {t(lang, "可用", "free")}
              </span>
            )}
          </div>
        </div>

        {/* Disk */}
        <div className="p-4 space-y-3">
          <div className="flex items-center justify-between gap-2 text-[12px]">
            <span className="inline-flex items-center gap-2 font-semibold sb-text-2">
              <span className="sb-icon-badge !w-6 !h-6 !rounded-md">
                <HardDrive className="w-3.5 h-3.5" />
              </span>
              {t(lang, "磁盘", "Storage")}
            </span>
            <span className="sb-mono text-[12.5px] font-semibold">
              {tel
                ? `${tel.disk_used_gb.toFixed(0)} / ${tel.disk_total_gb.toFixed(0)} GB`
                : "--"}
            </span>
          </div>
          <div
            className="h-1.5 rounded-full overflow-hidden"
            style={{ backgroundColor: "var(--sb-track)" }}
          >
            <div
              className="h-full rounded-full transition-all duration-300"
              style={{
                width: `${diskPct}%`,
                backgroundColor: diskPct >= 90 ? "var(--sb-warn)" : "var(--sb-text-2)",
              }}
            />
          </div>
          <div className="flex items-center justify-between text-[11px] sb-muted">
            <span className="sb-mono">
              {tel ? `${diskPct.toFixed(0)}% ${t(lang, "已占用", "allocated")}` : "--"}
            </span>
            {tel && (
              <span className="sb-mono">
                {Math.max(0, tel.disk_total_gb - tel.disk_used_gb).toFixed(0)} GB {t(lang, "剩余", "free")}
              </span>
            )}
          </div>
        </div>

        {/* Network & Power */}
        <div className="p-4 space-y-3">
          <div className="flex items-center justify-between gap-2 text-[12px]">
            <span className="inline-flex items-center gap-2 font-semibold sb-text-2">
              <span className="sb-icon-badge !w-6 !h-6 !rounded-md">
                <Network className="w-3.5 h-3.5" />
              </span>
              {t(lang, "网络与电源", "Net & Power")}
            </span>
            <span
              className="inline-flex items-center gap-1 text-[10.5px] font-semibold px-2 h-5 rounded-md"
              style={
                tel?.power.on_ac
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
              {tel?.power.on_ac ? (
                <BatteryCharging className="w-3 h-3" />
              ) : (
                <BatteryMedium className="w-3 h-3" />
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
          <div className="flex items-center gap-4 sb-mono text-[13px] font-semibold">
            <span style={{ color: "var(--sb-text)" }}>
              ↓ {tel ? `${tel.net_rx_kbps.toFixed(1)}` : "--"}
              <span className="sb-muted text-[10px] font-normal ml-0.5">KB/s</span>
            </span>
            <span className="sb-text-2">
              ↑ {tel ? `${tel.net_tx_kbps.toFixed(1)}` : "--"}
              <span className="sb-muted text-[10px] font-normal ml-0.5">KB/s</span>
            </span>
          </div>
          <div className="text-[11px] sb-muted">
            {tel?.power.on_ac
              ? t(lang, "交流电源供电中", "Connected to AC power")
              : t(lang, "正在使用电池供电", "Running on battery")}
          </div>
        </div>
      </section>

      {/* Subtle sensor hint when CPU package temp source is unavailable or ACPI fallback */}
      {tel && (tel.cpu_temp_c == null || tel.cpu_temp_source === "Windows ACPI") && (
        <div
          className="rounded-xl px-4 py-3 flex flex-wrap items-center justify-between gap-3 text-[12px]"
          style={{
            backgroundColor: "var(--sb-panel)",
            border: "1px solid var(--sb-border)",
          }}
        >
          <span className="inline-flex items-center gap-2.5 sb-text-2 min-w-0">
            <span className="sb-icon-badge !w-6 !h-6 !rounded-md shrink-0">
              <Info className="w-3.5 h-3.5" />
            </span>
            <span className="leading-snug">
              {tel.cpu_temp_c == null
                ? t(
                    lang,
                    "未检测到 HWiNFO64 共享内存或 LHM 接口，温控曲线当前仅依据 GPU 温度运行。",
                    "No HWiNFO64 shared memory or LHM endpoint found; curves currently use GPU temperature.",
                  )
                : t(
                    lang,
                    "当前显示为 Windows ACPI 温区兜底值（部分机型读数固定或变化缓慢）；如需精确 CPU 封装温度，请开启 HWiNFO64 共享内存、LHM 或以管理员身份运行。",
                    "Showing Windows ACPI thermal zone fallback (some laptops report a static zone); enable HWiNFO64 Shared Memory, LHM, or run as Administrator for exact CPU package temp.",
                  )}
            </span>
          </span>
          <div className="flex items-center gap-2 shrink-0">
            {!status.is_elevated && isTauri() && (
              <button
                type="button"
                disabled={elevating}
                onClick={async () => {
                  setElevating(true);
                  try {
                    await onRestartAsAdmin();
                  } catch {
                    // User cancelled UAC or launch failed; keep running smoothly
                  } finally {
                    setElevating(false);
                  }
                }}
                className="sb-btn-secondary !h-7 !px-2.5 text-[11px]"
              >
                <Shield className="w-3 h-3" style={{ color: "var(--sb-accent)" }} />
                {t(lang, "以管理员身份重启", "Restart as Admin")}
              </button>
            )}
            <button
              type="button"
              onClick={onOpenSettings}
              className="sb-btn-ghost !h-7 text-[11.5px]"
              style={{ color: "var(--sb-accent)" }}
            >
              {t(lang, "前往设置", "Configure")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
};
