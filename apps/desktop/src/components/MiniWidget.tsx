import React, { useCallback, useEffect, useRef, useState } from "react";
import { Maximize2, X } from "lucide-react";
import { api } from "../lib/api";
import { formatTemp } from "../lib/i18n";
import type { AppConfig, EngineStatus } from "../lib/types";

const GEAR_CYCLE: Array<"auto" | 1 | 2 | 3 | 4> = ["auto", 1, 2, 3, 4];

export const MiniWidget: React.FC = () => {
  const [status, setStatus] = useState<EngineStatus | null>(null);
  const [config, setConfig] = useState<AppConfig | null>(null);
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
    void pollStatus();
    void api.getConfig().then(setConfig).catch(() => {});
    const stTimer = setInterval(pollStatus, 600);
    const cfgTimer = setInterval(() => {
      void api.getConfig().then(setConfig).catch(() => {});
    }, 3000);
    return () => {
      clearInterval(stTimer);
      clearInterval(cfgTimer);
    };
  }, [pollStatus]);

  const theme = config?.general.theme ?? "dark";
  const tempUnit = config?.general.temp_unit ?? "C";
  const lang = config?.general.language ?? "zh-CN";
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

  const ev = status?.evaluation;
  const activeMode: "auto" | 1 | 2 | 3 | 4 | "off" = !ev?.manual_override_active
    ? "auto"
    : ev.resolved_action.cooling?.kind === "Gear"
      ? (ev.resolved_action.cooling.value as 1 | 2 | 3 | 4)
      : ev.resolved_action.cooling?.kind === "FanOff"
        ? "off"
        : "auto";

  const applyGear = async (mode: "auto" | 1 | 2 | 3 | 4 | "off") => {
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
    const now = Date.now();
    if (now - wheelLockRef.current < 180) return;
    wheelLockRef.current = now;
    const curIdx = GEAR_CYCLE.indexOf(activeMode === "off" ? "auto" : activeMode);
    const dir = e.deltaY < 0 ? 1 : -1;
    const nextIdx = Math.max(0, Math.min(GEAR_CYCLE.length - 1, (curIdx === -1 ? 0 : curIdx) + dir));
    if (nextIdx !== curIdx) {
      void applyGear(GEAR_CYCLE[nextIdx]);
    }
  };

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
        className="absolute top-0 left-0 right-0 h-[2.5px] transition-colors"
        style={{ backgroundColor: rpmColor }}
      />

      {/* Draggable header */}
      <div
        data-tauri-drag-region
        className="flex items-center justify-between gap-2 cursor-move"
      >
        <div data-tauri-drag-region className="flex items-center gap-1.5 min-w-0">
          <span
            className="w-1.5 h-1.5 rounded-full shrink-0"
            style={{ backgroundColor: connected ? "var(--sb-accent)" : "var(--sb-danger)" }}
          />
          <span
            data-tauri-drag-region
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
        <div data-tauri-drag-region className="flex items-baseline gap-2.5 text-[11px] sb-mono">
          <span data-tauri-drag-region className="inline-flex items-baseline gap-1">
            <span className="sb-muted text-[9.5px]">CPU</span>
            <strong className="text-[12.5px]" style={{ color: "var(--sb-accent)" }}>
              {formatTemp(status?.telemetry?.cpu_temp_c, tempUnit)}
            </strong>
          </span>
          <span data-tauri-drag-region className="inline-flex items-baseline gap-1">
            <span className="sb-muted text-[9.5px]">GPU</span>
            <strong className="text-[12.5px]" style={{ color: "var(--sb-cyan)" }}>
              {formatTemp(status?.telemetry?.gpu_temp_c, tempUnit)}
            </strong>
          </span>
        </div>
        <div data-tauri-drag-region className="sb-mono flex items-baseline gap-0.5">
          <span className="text-[20px] font-bold leading-none" style={{ color: rpmColor }}>
            {connected && rpm != null ? rpm : "--"}
          </span>
          <span className="text-[9.5px] sb-muted">RPM</span>
        </div>
      </div>

      {/* Quick gear buttons */}
      <div className="grid grid-cols-6 gap-1">
        {(
          [
            ["auto", lang === "en-US" ? "A" : "自"],
            [1, "1"],
            [2, "2"],
            [3, "3"],
            [4, "4"],
            ["off", lang === "en-US" ? "Off" : "停"],
          ] as const
        ).map(([val, label]) => {
          const active = activeMode === val;
          return (
            <button
              key={String(val)}
              type="button"
              aria-pressed={active}
              onClick={() => void applyGear(val)}
              className="h-6 rounded-md text-[11px] font-semibold sb-mono cursor-pointer transition-colors hover:brightness-105"
              style={
                active
                  ? {
                      backgroundColor:
                        val === 4 ? "var(--sb-danger-soft)" : "var(--sb-accent-soft)",
                      color: val === 4 ? "var(--sb-danger)" : "var(--sb-accent)",
                      border: `1px solid ${
                        val === 4 ? "var(--sb-danger-border)" : "var(--sb-accent-border)"
                      }`,
                    }
                  : {
                      backgroundColor: "var(--sb-panel-2)",
                      color: "var(--sb-text-2)",
                      border: "1px solid var(--sb-border)",
                    }
              }
            >
              {label}
            </button>
          );
        })}
      </div>
    </div>
  );
};
