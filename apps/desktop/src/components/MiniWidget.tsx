import React, { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Maximize2, X } from "lucide-react";
import { api, isTauri } from "../lib/api";
import { formatTemp } from "../lib/i18n";
import type { AppConfig, EngineStatus, GearPreset } from "../lib/types";

const FALLBACK_GEARS: GearPreset[] = [
  { gear: 1, label_zh: "低噪", label_en: "Quiet", rpm: 1200 },
  { gear: 2, label_zh: "平衡", label_en: "Balanced", rpm: 2134 },
  { gear: 3, label_zh: "强效", label_en: "High", rpm: 3067 },
  { gear: 4, label_zh: "超频", label_en: "Max", rpm: 3534 },
];

function getTempColor(tempC: number | null | undefined, kind: "cpu" | "gpu"): string {
  if (tempC == null) return "var(--sb-muted)";
  if (kind === "cpu") {
    if (tempC >= 85) return "var(--sb-danger)";
    if (tempC >= 72) return "var(--sb-warn)";
    return "var(--sb-accent)";
  }
  if (tempC >= 80) return "var(--sb-danger)";
  if (tempC >= 70) return "var(--sb-warn)";
  return "var(--sb-cyan)";
}

export const MiniWidget: React.FC = () => {
  const [status, setStatus] = useState<EngineStatus | null>(null);
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [visible, setVisible] = useState<boolean>(true);
  const wheelLockRef = useRef<number>(0);

  const pollStatus = useCallback(async () => {
    try {
      const s = await api.getStatus();
      setStatus(s);
    } catch {
      // ignore transient poll errors
    }
  }, []);

  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    let unlisten: (() => void) | undefined;
    listen<boolean>("widget-visibility", (ev) => {
      if (active) setVisible(Boolean(ev.payload));
    })
      .then((fn) => {
        if (active) {
          unlisten = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (!visible) return;
    void pollStatus();
    void api.getConfig().then(setConfig).catch(() => {});
    const stTimer = setInterval(() => {
      void pollStatus();
    }, 600);
    const cfgTimer = setInterval(() => {
      void api.getConfig().then(setConfig).catch(() => {});
    }, 3000);
    return () => {
      clearInterval(stTimer);
      clearInterval(cfgTimer);
    };
  }, [visible, pollStatus]);

  const theme = config?.general.theme ?? "dark";
  const tempUnit = config?.general.temp_unit ?? "C";
  const lang = config?.general.language ?? "zh-CN";

  useEffect(() => {
    document.documentElement.classList.toggle("theme-light", theme === "light");
  }, [theme]);

  const connected = status?.device.connected ?? false;
  const rpm = status?.device.current_rpm ?? null;
  const maxRpm = status?.device.capabilities?.max_rpm ?? 4000;
  const rpmRatio = rpm != null ? rpm / Math.max(1000, maxRpm) : 0;
  const rpmColor = !connected
    ? "var(--sb-muted)"
    : rpmRatio >= 0.8
      ? "var(--sb-danger)"
      : rpmRatio >= 0.625
        ? "var(--sb-warn)"
        : "var(--sb-accent)";

  const gears = status?.effective_gears?.length
    ? status.effective_gears
    : status?.device.capabilities?.gears?.length
      ? status.device.capabilities.gears
      : FALLBACK_GEARS;
  const supportsFanOff = status?.device.capabilities?.supports_fan_off !== false;

  const ev = status?.evaluation;
  const activeMode: "auto" | "fixed" | "off" | number = !ev?.manual_override_active
    ? "auto"
    : ev.resolved_action.cooling?.kind === "Gear"
      ? ev.resolved_action.cooling.value
      : ev.resolved_action.cooling?.kind === "FanOff"
        ? "off"
        : ev.resolved_action.cooling?.kind === "FixedRpm"
          ? "fixed"
          : "auto";

  const applyGear = async (mode: "auto" | "off" | number) => {
    if (mode === "auto") {
      await api.applyOverride({ clear: true });
    } else if (mode === "off") {
      await api.applyOverride({
        mode: "until_rule_change",
        action: {
          cooling: { kind: "FanOff" },
          max_rpm_cap: null,
          rgb_switch: null,
          rgb_effect: null,
          lcd_switch: null,
        },
      });
    } else {
      await api.applyOverride({
        mode: "until_rule_change",
        action: {
          cooling: { kind: "Gear", value: mode },
          max_rpm_cap: null,
          rgb_switch: null,
          rgb_effect: null,
          lcd_switch: null,
        },
      });
    }
    await pollStatus();
  };

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (Math.abs(e.deltaY) < 1) return;
    const now = Date.now();
    if (now - wheelLockRef.current < 180) return;
    wheelLockRef.current = now;
    const cycle: Array<"off" | "auto" | number> = supportsFanOff
      ? ["off", "auto", ...gears.map((g) => g.gear)]
      : ["auto", ...gears.map((g) => g.gear)];
    const curIdx = activeMode === "fixed" ? cycle.indexOf("auto") : cycle.indexOf(activeMode);
    const baseIdx = curIdx === -1 ? (supportsFanOff ? 1 : 0) : curIdx;
    const dir = e.deltaY < 0 ? 1 : -1;
    const nextIdx = Math.max(0, Math.min(cycle.length - 1, baseIdx + dir));
    if (nextIdx !== baseIdx) {
      void applyGear(cycle[nextIdx]);
    }
  };

  const cpuTempColor = getTempColor(status?.telemetry?.cpu_temp_c, "cpu");
  const gpuTempColor = getTempColor(status?.telemetry?.gpu_temp_c, "gpu");
  const colCount = 1 + gears.length + (supportsFanOff ? 1 : 0);

  return (
    <div
      onWheel={handleWheel}
      className={`relative w-screen h-screen overflow-hidden flex flex-col justify-between p-2.5 pt-3 select-none ${
        theme === "light" ? "theme-light" : ""
      }`}
      style={{
        backgroundColor: "var(--sb-panel)",
        color: "var(--sb-text)",
        border: "1px solid var(--sb-border-strong)",
      }}
    >
      {/* Top thermal/RPM status strip */}
      <span
        aria-hidden="true"
        className="absolute top-0 left-0 right-0 h-[2.5px] transition-colors pointer-events-none"
        style={{ backgroundColor: rpmColor }}
      />

      {/* Draggable header */}
      <div
        data-tauri-drag-region
        className="flex items-center justify-between gap-2 cursor-move"
      >
        <div className="flex items-center gap-1.5 min-w-0 pointer-events-none">
          <span
            className="w-1.5 h-1.5 rounded-full shrink-0"
            style={{ backgroundColor: connected ? "var(--sb-accent)" : "var(--sb-danger)" }}
          />
          <span
            className="text-[11px] font-semibold truncate"
            style={{ color: "var(--sb-text-2)" }}
          >
            {ev?.manual_override_active
              ? lang === "en-US"
                ? "Manual"
                : "手动"
              : ev?.winning_rule_name ?? (lang === "en-US" ? "Auto" : "默认")}
          </span>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          <button
            type="button"
            onClick={() => void api.showMainWindow()}
            className="w-5 h-5 rounded inline-flex items-center justify-center hover:bg-[var(--sb-panel-2)] opacity-75 hover:opacity-100 cursor-pointer transition-colors"
            style={{ color: "var(--sb-text-2)" }}
            title={lang === "en-US" ? "Open Main Window" : "打开主界面"}
            aria-label={lang === "en-US" ? "Open Main Window" : "打开主界面"}
          >
            <Maximize2 className="w-3 h-3" />
          </button>
          <button
            type="button"
            onClick={() => void api.toggleMiniWidget(false)}
            className="w-5 h-5 rounded inline-flex items-center justify-center hover:bg-[var(--sb-panel-2)] opacity-75 hover:opacity-100 cursor-pointer transition-colors"
            style={{ color: "var(--sb-text-2)" }}
            title={lang === "en-US" ? "Hide Widget" : "隐藏悬浮窗"}
            aria-label={lang === "en-US" ? "Hide Widget" : "隐藏悬浮窗"}
          >
            <X className="w-3 h-3" />
          </button>
        </div>
      </div>

      {/* Telemetry readout */}
      <div
        data-tauri-drag-region
        className="flex items-baseline justify-between gap-2 py-0.5 cursor-move"
      >
        <div className="flex items-baseline gap-2.5 text-[11px] sb-mono pointer-events-none">
          <span className="inline-flex items-baseline gap-1">
            <span className="sb-muted text-[9.5px]">CPU</span>
            <strong className="text-[12.5px]" style={{ color: cpuTempColor }}>
              {formatTemp(status?.telemetry?.cpu_temp_c, tempUnit)}
            </strong>
          </span>
          <span className="inline-flex items-baseline gap-1">
            <span className="sb-muted text-[9.5px]">GPU</span>
            <strong className="text-[12.5px]" style={{ color: gpuTempColor }}>
              {formatTemp(status?.telemetry?.gpu_temp_c, tempUnit)}
            </strong>
          </span>
        </div>
        <div className="sb-mono flex items-baseline gap-0.5 pointer-events-none">
          <span className="text-[20px] font-bold leading-none" style={{ color: rpmColor }}>
            {connected && rpm != null ? rpm : "--"}
          </span>
          <span className="text-[9.5px] sb-muted">RPM</span>
        </div>
      </div>

      {/* Quick gear buttons */}
      <div
        className="grid gap-1"
        style={{ gridTemplateColumns: `repeat(${colCount}, minmax(0, 1fr))` }}
      >
        <button
          type="button"
          aria-pressed={activeMode === "auto"}
          aria-label={lang === "en-US" ? "Auto Mode" : "自动规则模式"}
          title={lang === "en-US" ? "Auto Mode" : "自动规则模式"}
          onClick={() => void applyGear("auto")}
          className="h-6 rounded-md text-[11px] font-semibold sb-mono cursor-pointer transition-colors hover:bg-[var(--sb-panel-hover)]"
          style={
            activeMode === "auto"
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
          {lang === "en-US" ? "A" : "自"}
        </button>

        {gears.map((gp, idx) => {
          const active = activeMode === gp.gear;
          const isMax = idx === gears.length - 1 && gears.length >= 4;
          const tip =
            lang === "en-US"
              ? `Gear ${gp.gear} ${gp.label_en} (${gp.rpm} RPM)`
              : `${gp.gear}档 ${gp.label_zh} (${gp.rpm} RPM)`;
          return (
            <button
              key={gp.gear}
              type="button"
              aria-pressed={active}
              aria-label={tip}
              title={tip}
              onClick={() => void applyGear(gp.gear)}
              className="h-6 rounded-md text-[11px] font-semibold sb-mono cursor-pointer transition-colors hover:bg-[var(--sb-panel-hover)]"
              style={
                active
                  ? {
                      backgroundColor: isMax ? "var(--sb-danger-soft)" : "var(--sb-accent-soft)",
                      color: isMax ? "var(--sb-danger)" : "var(--sb-accent)",
                      border: `1px solid ${
                        isMax ? "var(--sb-danger-border)" : "var(--sb-accent-border)"
                      }`,
                    }
                  : {
                      backgroundColor: "var(--sb-panel-2)",
                      color: "var(--sb-text-2)",
                      border: "1px solid var(--sb-border)",
                    }
              }
            >
              {gp.gear}
            </button>
          );
        })}

        {supportsFanOff && (
          <button
            type="button"
            aria-pressed={activeMode === "off"}
            aria-label={lang === "en-US" ? "Fan Off (0 RPM)" : "停转 (0 RPM)"}
            title={lang === "en-US" ? "Fan Off (0 RPM)" : "停转 (0 RPM)"}
            onClick={() => void applyGear("off")}
            className="h-6 rounded-md text-[11px] font-semibold sb-mono cursor-pointer transition-colors hover:bg-[var(--sb-panel-hover)]"
            style={
              activeMode === "off"
                ? {
                    backgroundColor: "var(--sb-panel-hover)",
                    color: "var(--sb-text)",
                    border: "1px solid var(--sb-border-strong)",
                  }
                : {
                    backgroundColor: "var(--sb-panel-2)",
                    color: "var(--sb-text-2)",
                    border: "1px solid var(--sb-border)",
                  }
            }
          >
            {lang === "en-US" ? "Off" : "停"}
          </button>
        )}
      </div>
    </div>
  );
};
