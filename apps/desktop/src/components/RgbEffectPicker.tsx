import React from "react";
import { Check } from "lucide-react";
import { RGB_MODES, t } from "../lib/i18n";

export const RGB_COLOR_PRESETS = [
  "#10D998",
  "#0EA5E9",
  "#8B5CF6",
  "#E5484D",
  "#E5A00D",
  "#F4F4F5",
];

export function hexToRgb(hex: string): [number, number, number] {
  const c = hex.replace("#", "");
  return [
    parseInt(c.slice(0, 2), 16) || 0,
    parseInt(c.slice(2, 4), 16) || 0,
    parseInt(c.slice(4, 6), 16) || 0,
  ];
}

export function rgbToHex(r: number, g: number, b: number): string {
  const h = (v: number) =>
    Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, "0");
  return `#${h(r)}${h(g)}${h(b)}`.toUpperCase();
}

export interface RgbEffectPickerPatch {
  mode?: number;
  hex?: string;
  brightness?: number;
  speed?: number;
}

interface Props {
  lang: string;
  mode: number;
  hex: string;
  brightness: number;
  speed: number;
  onChange: (patch: RgbEffectPickerPatch) => void;
  compact?: boolean;
}

export const RgbEffectPicker: React.FC<Props> = ({
  lang,
  mode,
  hex,
  brightness,
  speed,
  onChange,
  compact = false,
}) => {
  const upperHex = hex.toUpperCase();

  return (
    <div className={compact ? "space-y-3" : "space-y-5"}>
      {/* Mode selector */}
      <div className="space-y-2">
        <span className="text-[11px] font-medium sb-text-2 block">
          {t(lang, "模式", "Mode")}
        </span>
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-1.5">
          {RGB_MODES.map((m) => {
            const active = mode === m.id;
            return (
              <button
                key={m.id}
                type="button"
                aria-pressed={active}
                onClick={() => onChange({ mode: m.id })}
                className={`${
                  compact ? "h-7 text-[11px]" : "h-8 text-[12px]"
                } px-2 rounded-lg font-medium transition-all cursor-pointer`}
                style={
                  active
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
                {t(lang, m.zh, m.en)}
              </button>
            );
          })}
        </div>
      </div>

      {/* Color presets & custom swatch */}
      <div className="space-y-2">
        <div className="flex items-center justify-between">
          <span className="text-[11px] font-medium sb-text-2">
            {t(lang, "颜色", "Color")}
          </span>
          <span className="sb-mono text-[11px] sb-muted">{upperHex}</span>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {RGB_COLOR_PRESETS.map((p) => {
            const active = upperHex === p.toUpperCase();
            const isLightSwatch = p === "#F4F4F5" || p === "#E5A00D";
            return (
              <button
                key={p}
                type="button"
                onClick={() => onChange({ hex: p })}
                className={`${
                  compact ? "w-7 h-7" : "w-8 h-8"
                } rounded-lg flex items-center justify-center transition-transform cursor-pointer hover:scale-105`}
                style={{
                  backgroundColor: p,
                  border: active
                    ? "2px solid var(--sb-text)"
                    : "1px solid var(--sb-border-strong)",
                  boxShadow: active ? `0 0 12px ${p}66` : "none",
                }}
                aria-label={p}
              >
                {active && (
                  <Check
                    className="w-3.5 h-3.5"
                    style={{ color: isLightSwatch ? "#090b0f" : "#ffffff" }}
                  />
                )}
              </button>
            );
          })}
          <span
            className="h-5 w-px mx-0.5"
            style={{ backgroundColor: "var(--sb-border)" }}
          />
          <label
            className={`${
              compact ? "h-7" : "h-8"
            } px-2.5 rounded-lg inline-flex items-center gap-2 cursor-pointer text-[11.5px] font-medium`}
            style={{
              backgroundColor: "var(--sb-panel-2)",
              border: "1px solid var(--sb-border)",
            }}
          >
            <span
              className="w-4 h-4 rounded"
              style={{
                backgroundColor: hex,
                border: "1px solid var(--sb-border-strong)",
              }}
            />
            <span className="sb-text-2">{t(lang, "自定义", "Custom")}</span>
            <input
              type="color"
              value={hex}
              onChange={(e) => onChange({ hex: e.target.value })}
              className="sr-only"
            />
          </label>
        </div>
      </div>

      {/* Brightness & Speed sliders */}
      <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
        <div className="space-y-1.5">
          <div className="flex justify-between text-[11px]">
            <span className="font-medium sb-text-2">
              {t(lang, "亮度", "Brightness")}
            </span>
            <span className="sb-mono sb-text-2">{brightness}%</span>
          </div>
          <input
            type="range"
            min={0}
            max={100}
            value={brightness}
            onChange={(e) => onChange({ brightness: Number(e.target.value) })}
            className="w-full"
          />
        </div>
        <div className="space-y-1.5">
          <div className="flex justify-between text-[11px]">
            <span className="font-medium sb-text-2">
              {t(lang, "速度", "Speed")}
            </span>
            <span className="sb-mono sb-text-2">{speed}</span>
          </div>
          <input
            type="range"
            min={1}
            max={100}
            value={speed}
            onChange={(e) => onChange({ speed: Number(e.target.value) })}
            className="w-full"
          />
        </div>
      </div>
    </div>
  );
};
