import React, { useId, useEffect, useRef, useState } from "react";
import { Check, History, Plus, Save, SlidersHorizontal, Trash2 } from "lucide-react";
import type { AppConfig, CurvePoint, EngineStatus, FanCurve } from "../lib/types";
import { formatTemp, t } from "../lib/i18n";
import { SelectField } from "./ui";
import { GearPresetsEditor } from "./GearPresetsEditor";
import { ThermalHistoryPanel } from "./ThermalHistoryPanel";

interface Props {
  config: AppConfig;
  status: EngineStatus;
  onSaveConfig: (cfg: AppConfig) => Promise<void>;
  onRefreshStatus?: () => Promise<void>;
}

const TEMP_MIN = 20;
const TEMP_MAX = 95;
const RPM_MIN = 800;
const RPM_MAX = 4000;

const SVG_W = 640;
const SVG_H = 310;
const PAD_L = 50;
const PAD_R = 24;
const PAD_T = 26;
const PAD_B = 38;

const toX = (temp: number) =>
  PAD_L + ((temp - TEMP_MIN) / (TEMP_MAX - TEMP_MIN)) * (SVG_W - PAD_L - PAD_R);
const toY = (rpm: number) =>
  SVG_H - PAD_B - ((rpm - RPM_MIN) / (RPM_MAX - RPM_MIN)) * (SVG_H - PAD_T - PAD_B);
const fromX = (x: number) =>
  Math.round(
    Math.min(
      TEMP_MAX,
      Math.max(
        TEMP_MIN,
        TEMP_MIN + ((x - PAD_L) / (SVG_W - PAD_L - PAD_R)) * (TEMP_MAX - TEMP_MIN),
      ),
    ),
  );
const fromY = (y: number) =>
  Math.round(
    Math.min(
      RPM_MAX,
      Math.max(
        RPM_MIN,
        RPM_MIN + ((SVG_H - PAD_B - y) / (SVG_H - PAD_T - PAD_B)) * (RPM_MAX - RPM_MIN),
      ),
    ) / 25,
  ) * 25;

function interpolateRpm(pts: CurvePoint[], temp: number): number {
  if (pts.length === 0) return 1200;
  if (temp <= pts[0].temp_c) return pts[0].rpm;
  const last = pts[pts.length - 1];
  if (temp >= last.temp_c) return last.rpm;
  for (let i = 0; i < pts.length - 1; i++) {
    const a = pts[i];
    const b = pts[i + 1];
    if (temp >= a.temp_c && temp <= b.temp_c) {
      const span = b.temp_c - a.temp_c;
      if (span <= 0) return b.rpm;
      const frac = (temp - a.temp_c) / span;
      return Math.round(a.rpm + (b.rpm - a.rpm) * frac);
    }
  }
  return last.rpm;
}

function pickCurveSensorTemp(
  source: FanCurve["sensor_source"],
  tel: EngineStatus["telemetry"],
): number | null {
  const cpu = tel?.cpu_temp_c ?? null;
  const gpu = tel?.gpu_temp_c ?? null;
  switch (source.type) {
    case "Cpu":
      return cpu ?? gpu;
    case "Gpu":
      return gpu ?? cpu;
    case "MaxCpuGpu":
      return cpu != null && gpu != null ? Math.max(cpu, gpu) : (cpu ?? gpu);
    case "Weighted":
      if (cpu != null && gpu != null) {
        const sum = Math.max(0.001, source.cpu_weight + source.gpu_weight);
        return (cpu * source.cpu_weight + gpu * source.gpu_weight) / sum;
      }
      return cpu ?? gpu;
  }
}

export const CoolingView: React.FC<Props> = ({
  config,
  status,
  onSaveConfig,
  onRefreshStatus,
}) => {
  const gradId = useId().replace(/:/g, "");
  const lang = config.general.language;
  const tempUnit = config.general.temp_unit;
  const [selectedId, setSelectedId] = useState<string>(config.curves[0]?.id ?? "");
  const [draft, setDraft] = useState<AppConfig>(config);
  const [draggingIdx, setDraggingIdx] = useState<number | null>(null);
  const [hoveredIdx, setHoveredIdx] = useState<number | null>(null);
  const [savedToast, setSavedToast] = useState(false);
  const [saveErr, setSaveErr] = useState<string | null>(null);
  const [subTab, setSubTab] = useState<"curves" | "history">("curves");
  const svgRef = useRef<SVGSVGElement | null>(null);
  const dirtyRef = useRef(false);

  const dirty = JSON.stringify(draft) !== JSON.stringify(config);
  dirtyRef.current = dirty;

  useEffect(() => {
    if (!dirtyRef.current) {
      setDraft(config);
    }
  }, [config]);

  const curve = draft.curves.find((c) => c.id === selectedId) ?? draft.curves[0];
  if (!curve) return null;

  const updateCurve = (fn: (c: FanCurve) => FanCurve) => {
    setDraft((prev) => ({
      ...prev,
      curves: prev.curves.map((c) => (c.id === curve.id ? fn(c) : c)),
    }));
  };

  const handleSave = async () => {
    setSaveErr(null);
    const devMinRpm = Math.min(RPM_MIN, status.device.capabilities?.min_rpm ?? RPM_MIN);
    const devMaxRpm = Math.max(RPM_MAX, status.device.capabilities?.max_rpm ?? RPM_MAX);
    const clampInt = (v: number, lo: number, hi: number, fallback: number) =>
      Math.round(Math.min(hi, Math.max(lo, Number.isFinite(v) ? v : fallback)));

    const sanitized: AppConfig = {
      ...draft,
      curves: draft.curves.map((c) => ({
        ...c,
        hysteresis_c: Math.min(10, Math.max(0, Number.isFinite(c.hysteresis_c) ? c.hysteresis_c : 3)),
        ramp_up_rpm_per_sec: clampInt(c.ramp_up_rpm_per_sec, 50, 2000, 350),
        ramp_down_rpm_per_sec: clampInt(c.ramp_down_rpm_per_sec, 50, 2000, 180),
        points: [...c.points]
          .map((p) => ({
            temp_c: clampInt(Number(p.temp_c), TEMP_MIN, TEMP_MAX, 50),
            rpm: clampInt(Number(p.rpm), Math.max(0, devMinRpm), Math.min(8000, devMaxRpm), 1600),
          }))
          .sort((a, b) => a.temp_c - b.temp_c),
      })),
    };
    try {
      await onSaveConfig(sanitized);
      setDraft(sanitized);
      setSavedToast(true);
      setTimeout(() => setSavedToast(false), 1800);
    } catch (e) {
      setSaveErr(e instanceof Error ? e.message : String(e));
    }
  };

  const handleAddCurve = () => {
    const id = `curve-${Date.now()}`;
    const newCurve: FanCurve = {
      id,
      name: t(lang, `自定义曲线 ${draft.curves.length + 1}`, `Custom ${draft.curves.length + 1}`),
      sensor_source: { type: "MaxCpuGpu" },
      hysteresis_c: 3,
      ramp_up_rpm_per_sec: 350,
      ramp_down_rpm_per_sec: 160,
      points: [
        { temp_c: 35, rpm: 1200 },
        { temp_c: 55, rpm: 1800 },
        { temp_c: 70, rpm: 2500 },
        { temp_c: 85, rpm: 3200 },
      ],
    };
    setDraft((prev) => ({ ...prev, curves: [...prev.curves, newCurve] }));
    setSelectedId(id);
  };

  const handleDeleteCurve = (id: string) => {
    if (draft.curves.length <= 1) return;
    const next = draft.curves.filter((c) => c.id !== id);
    const fallbackId = next[0].id;
    const remapAction = <T extends { cooling?: { kind: string; value?: unknown } | null }>(
      action: T,
    ): T =>
      action.cooling?.kind === "Curve" && action.cooling.value === id
        ? { ...action, cooling: { kind: "Curve", value: fallbackId } }
        : action;
    setDraft((prev) => ({
      ...prev,
      curves: next,
      ac_default: remapAction(prev.ac_default),
      battery_default: remapAction(prev.battery_default),
      rules: prev.rules.map((r) => ({ ...r, action: remapAction(r.action) })),
    }));
    setSelectedId(fallbackId);
  };

  const handlePointerMove = (e: React.PointerEvent<SVGSVGElement>) => {
    if (draggingIdx === null || !svgRef.current) return;
    const rect = svgRef.current.getBoundingClientRect();
    const sx = ((e.clientX - rect.left) / rect.width) * SVG_W;
    const sy = ((e.clientY - rect.top) / rect.height) * SVG_H;
    const temp_c = fromX(sx);
    const rpm = fromY(sy);
    updateCurve((c) => ({
      ...c,
      points: c.points.map((p, i) => (i === draggingIdx ? { temp_c, rpm } : p)),
    }));
  };

  const handlePointerUp = () => {
    if (draggingIdx !== null) {
      updateCurve((c) => ({
        ...c,
        points: [...c.points].sort((a, b) => a.temp_c - b.temp_c),
      }));
      setDraggingIdx(null);
    }
  };

  const sortedPts = [...curve.points].sort((a, b) => a.temp_c - b.temp_c);
  const pathPoints = [
    `${toX(TEMP_MIN).toFixed(1)},${toY(sortedPts[0]?.rpm ?? 1200).toFixed(1)}`,
    ...sortedPts.map((p) => `${toX(p.temp_c).toFixed(1)},${toY(p.rpm).toFixed(1)}`),
    `${toX(TEMP_MAX).toFixed(1)},${toY(sortedPts[sortedPts.length - 1]?.rpm ?? 2800).toFixed(1)}`,
  ].join(" ");
  const areaPoints = `${toX(TEMP_MIN)},${toY(RPM_MIN)} ${pathPoints} ${toX(TEMP_MAX)},${toY(RPM_MIN)}`;

  const isViewingActiveCurve =
    status.evaluation?.resolved_action.cooling?.kind === "Curve" &&
    status.evaluation.resolved_action.cooling.value === curve.id;
  const liveTemp =
    (isViewingActiveCurve ? status.active_curve_temp_c : null) ??
    pickCurveSensorTemp(curve.sensor_source, status.telemetry);
  const clampedLiveTemp =
    liveTemp != null ? Math.min(TEMP_MAX, Math.max(TEMP_MIN, liveTemp)) : null;
  const liveCurveRpm = liveTemp != null ? interpolateRpm(sortedPts, liveTemp) : null;
  const liveX = clampedLiveTemp != null ? toX(clampedLiveTemp) : 0;
  const liveY = liveCurveRpm != null ? toY(liveCurveRpm) : 0;

  const isDefaultAc =
    draft.ac_default.cooling?.kind === "Curve" &&
    draft.ac_default.cooling.value === curve.id;
  const isDefaultBattery =
    draft.battery_default.cooling?.kind === "Curve" &&
    draft.battery_default.cooling.value === curve.id;

  return (
    <div className="space-y-4">
      {/* Sub-view switcher */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div
          className="inline-flex items-center p-0.5 rounded-lg gap-0.5"
          style={{
            backgroundColor: "var(--sb-panel-2)",
            border: "1px solid var(--sb-border)",
          }}
        >
          {(
            [
              ["curves", t(lang, "温控曲线与档位", "Curves & Gears"), SlidersHorizontal],
              ["history", t(lang, "温度历史与会话报告", "Thermal History & Reports"), History],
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

        {subTab === "curves" && (
          <div className="flex items-center gap-3 text-[11px] sb-muted">
            <span className="inline-flex items-center gap-1.5">
              <span
                className="w-2 h-2 rounded-full"
                style={{ backgroundColor: "var(--sb-accent)" }}
              />
              {t(lang, "插电默认", "AC Default")}
            </span>
            <span className="inline-flex items-center gap-1.5">
              <span
                className="w-2 h-2 rounded-full"
                style={{ backgroundColor: "var(--sb-warn)" }}
              />
              {t(lang, "电池默认", "Battery Default")}
            </span>
          </div>
        )}
      </div>

      {subTab === "history" ? (
        <ThermalHistoryPanel
          lang={lang}
          tempUnit={tempUnit}
          maxRpm={status.device.capabilities?.max_rpm ?? 4000}
        />
      ) : (
        <>
          {/* Toolbar: curve tabs + actions */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-2">
              <div
                className="inline-flex flex-wrap items-center p-0.5 rounded-lg gap-0.5"
                style={{
                  backgroundColor: "var(--sb-panel-2)",
                  border: "1px solid var(--sb-border)",
                }}
              >
                {draft.curves.map((c) => {
                  const active = c.id === curve.id;
                  const isDef =
                    draft.ac_default.cooling?.kind === "Curve" &&
                    draft.ac_default.cooling.value === c.id;
                  const isDefBat =
                    draft.battery_default.cooling?.kind === "Curve" &&
                    draft.battery_default.cooling.value === c.id;
                  return (
                    <button
                      key={c.id}
                      type="button"
                      onClick={() => setSelectedId(c.id)}
                      className="h-7 px-3 rounded-md text-[12px] font-medium transition-colors cursor-pointer inline-flex items-center gap-1.5"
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
                              color: "var(--sb-text-2)",
                              border: "1px solid transparent",
                            }
                      }
                    >
                      <span>{c.name}</span>
                      {isDef && (
                        <span
                          className="w-1.5 h-1.5 rounded-full"
                          title={t(lang, "插电默认曲线", "AC default curve")}
                          style={{ backgroundColor: "var(--sb-accent)" }}
                        />
                      )}
                      {isDefBat && (
                        <span
                          className="w-1.5 h-1.5 rounded-full"
                          title={t(lang, "电池默认曲线", "Battery default curve")}
                          style={{ backgroundColor: "var(--sb-warn)" }}
                        />
                      )}
                    </button>
                  );
                })}
              </div>
              <button type="button" onClick={handleAddCurve} className="sb-btn-secondary !h-8">
                <Plus className="w-3.5 h-3.5" />
                {t(lang, "新建曲线", "New")}
              </button>
            </div>

            <div className="flex items-center gap-2.5">
              {dirty && !savedToast && (
                <span
                  className="inline-flex items-center gap-1.5 text-[11px] font-medium"
                  style={{ color: "var(--sb-warn)" }}
                >
                  <span
                    className="w-1.5 h-1.5 rounded-full"
                    style={{ backgroundColor: "var(--sb-warn)" }}
                  />
                  {t(lang, "有未保存修改", "Unsaved changes")}
                </span>
              )}
              <button
                type="button"
                onClick={handleSave}
                className={dirty || savedToast ? "sb-btn-primary !h-8" : "sb-btn-secondary !h-8"}
              >
                {savedToast ? <Check className="w-3.5 h-3.5" /> : <Save className="w-3.5 h-3.5" />}
                {savedToast ? t(lang, "已保存", "Saved") : t(lang, "保存配置", "Save")}
              </button>
            </div>
          </div>

          {saveErr && (
            <div
              role="alert"
              className="rounded-lg px-3.5 py-2 text-[12px]"
              style={{
                backgroundColor: "var(--sb-danger-soft)",
                border: "1px solid var(--sb-danger-border)",
                color: "var(--sb-danger)",
              }}
            >
              {t(lang, "保存曲线配置失败：", "Failed to save curve config: ")}
              {saveErr}
            </div>
          )}

          <div className="grid grid-cols-1 xl:grid-cols-3 gap-4">
            {/* Interactive SVG Graph */}
            <section className="xl:col-span-2 sb-surface p-5 space-y-4">
              <div className="flex flex-wrap items-center justify-between gap-2.5">
                <div className="flex flex-wrap items-center gap-2 min-w-0">
                  <input
                    value={curve.name}
                    onChange={(e) => updateCurve((c) => ({ ...c, name: e.target.value }))}
                    className="sb-input !w-48 !h-8 font-medium !text-[12.5px]"
                    aria-label={t(lang, "曲线名称", "Curve name")}
                  />
                  {isDefaultAc ? (
                    <span
                      className="text-[11px] h-7 px-2.5 rounded-md inline-flex items-center font-semibold"
                      style={{
                        backgroundColor: "var(--sb-accent-soft)",
                        color: "var(--sb-accent)",
                        border: "1px solid var(--sb-accent-border)",
                      }}
                    >
                      {t(lang, "插电默认", "AC Default")}
                    </span>
                  ) : (
                    <button
                      type="button"
                      onClick={() =>
                        setDraft((prev) => ({
                          ...prev,
                          ac_default: {
                            ...prev.ac_default,
                            cooling: { kind: "Curve", value: curve.id },
                          },
                        }))
                      }
                      className="sb-btn-secondary !h-7 text-[11px]"
                    >
                      {t(lang, "设为插电默认", "Set AC Default")}
                    </button>
                  )}
                  {isDefaultBattery ? (
                    <span
                      className="text-[11px] h-7 px-2.5 rounded-md inline-flex items-center font-semibold"
                      style={{
                        backgroundColor: "var(--sb-warn-soft)",
                        color: "var(--sb-warn)",
                        border: "1px solid var(--sb-warn-border)",
                      }}
                    >
                      {t(lang, "电池默认", "Battery Default")}
                    </span>
                  ) : (
                    <button
                      type="button"
                      onClick={() =>
                        setDraft((prev) => ({
                          ...prev,
                          battery_default: {
                            ...prev.battery_default,
                            cooling: { kind: "Curve", value: curve.id },
                          },
                        }))
                      }
                      className="sb-btn-secondary !h-7 text-[11px]"
                    >
                      {t(lang, "设为电池默认", "Set Battery Default")}
                    </button>
                  )}
                </div>

                {draft.curves.length > 1 && (
                  <button
                    type="button"
                    onClick={() => handleDeleteCurve(curve.id)}
                    className="sb-btn-ghost !h-7"
                    style={{ color: "var(--sb-danger)" }}
                    title={t(lang, "删除曲线", "Delete Curve")}
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                    {t(lang, "删除", "Delete")}
                  </button>
                )}
              </div>

              <div
                className="rounded-xl p-2"
                style={{
                  backgroundColor: "var(--sb-panel-2)",
                  border: "1px solid var(--sb-border)",
                }}
              >
                <svg
                  ref={svgRef}
                  viewBox={`0 0 ${SVG_W} ${SVG_H}`}
                  className="w-full h-auto select-none touch-none"
                  onPointerMove={handlePointerMove}
                  onPointerUp={handlePointerUp}
                  onPointerLeave={() => {
                    handlePointerUp();
                    setHoveredIdx(null);
                  }}
                >
                  <defs>
                    <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
                      <stop offset="0%" stopColor="var(--sb-accent)" stopOpacity="0.26" />
                      <stop offset="100%" stopColor="var(--sb-accent)" stopOpacity="0.01" />
                    </linearGradient>
                  </defs>

                  {/* High acoustic zone > 3000 RPM */}
                  <rect
                    x={PAD_L}
                    y={PAD_T}
                    width={SVG_W - PAD_L - PAD_R}
                    height={toY(3000) - PAD_T}
                    fill="var(--sb-danger-band)"
                    rx="4"
                  />
                  <line
                    x1={PAD_L}
                    y1={toY(3000)}
                    x2={SVG_W - PAD_R}
                    y2={toY(3000)}
                    stroke="var(--sb-danger)"
                    strokeOpacity="0.5"
                    strokeDasharray="4 4"
                  />
                  <rect
                    x={SVG_W - PAD_R - 134}
                    y={toY(3000) - 20}
                    width="128"
                    height="15"
                    rx="4"
                    fill="var(--sb-danger-soft)"
                    stroke="var(--sb-danger-border)"
                    strokeWidth="0.8"
                  />
                  <text
                    x={SVG_W - PAD_R - 70}
                    y={toY(3000) - 9.5}
                    textAnchor="middle"
                    fill="var(--sb-danger)"
                    fontSize="9.5"
                    fontWeight="600"
                  >
                    {t(lang, "高噪区 > 3000 RPM", "High > 3000 RPM")}
                  </text>

                  {/* Horizontal grid */}
                  {[1000, 1500, 2000, 2500, 3000, 3500, 4000].map((rpm) => (
                    <g key={rpm}>
                      <line
                        x1={PAD_L}
                        y1={toY(rpm)}
                        x2={SVG_W - PAD_R}
                        y2={toY(rpm)}
                        stroke="var(--sb-grid)"
                      />
                      <text
                        x={PAD_L - 8}
                        y={toY(rpm) + 3.5}
                        textAnchor="end"
                        fill="var(--sb-muted)"
                        fontSize="10"
                        className="sb-mono"
                      >
                        {rpm}
                      </text>
                    </g>
                  ))}

                  {/* Vertical grid */}
                  {[20, 30, 40, 50, 60, 70, 80, 90].map((temp) => (
                    <g key={temp}>
                      <line
                        x1={toX(temp)}
                        y1={PAD_T}
                        x2={toX(temp)}
                        y2={SVG_H - PAD_B}
                        stroke="var(--sb-grid)"
                      />
                      <text
                        x={toX(temp)}
                        y={SVG_H - PAD_B + 18}
                        textAnchor="middle"
                        fill="var(--sb-muted)"
                        fontSize="10"
                        className="sb-mono"
                      >
                        {formatTemp(temp, tempUnit)}
                      </text>
                    </g>
                  ))}

                  {/* Area & Curve */}
                  <polygon points={areaPoints} fill={`url(#${gradId})`} />
                  <polyline
                    points={pathPoints}
                    fill="none"
                    stroke="var(--sb-accent)"
                    strokeWidth="2.5"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />

                  {/* Live temperature vertical crosshair + curve operating dot */}
                  {liveTemp != null && liveCurveRpm != null && (
                    <g>
                      <line
                        x1={liveX}
                        y1={PAD_T}
                        x2={liveX}
                        y2={SVG_H - PAD_B}
                        stroke="var(--sb-cyan)"
                        strokeWidth="1.15"
                        strokeDasharray="3 3"
                        opacity="0.8"
                      />
                      <circle
                        cx={liveX}
                        cy={liveY}
                        r="8"
                        fill="var(--sb-cyan)"
                        opacity="0.2"
                      />
                      <circle
                        cx={liveX}
                        cy={liveY}
                        r="4"
                        fill="var(--sb-cyan)"
                        stroke="var(--sb-panel)"
                        strokeWidth="1.8"
                      />
                      <rect
                        x={Math.min(SVG_W - PAD_R - 92, Math.max(PAD_L, liveX - 46))}
                        y={PAD_T - 19}
                        width="92"
                        height="16"
                        rx="4"
                        fill="var(--sb-panel)"
                        stroke="var(--sb-cyan-border)"
                        strokeWidth="1"
                      />
                      <text
                        x={Math.min(SVG_W - PAD_R - 46, Math.max(PAD_L + 46, liveX))}
                        y={PAD_T - 8}
                        fill="var(--sb-cyan)"
                        fontSize="9.5"
                        fontWeight="600"
                        textAnchor="middle"
                        className="sb-mono"
                      >
                        {formatTemp(liveTemp, tempUnit)} · {liveCurveRpm}
                      </text>
                    </g>
                  )}

                  {/* Draggable anchor handles with large hit areas and clamped labels */}
                  {curve.points.map((pt, i) => {
                    const px = toX(pt.temp_c);
                    const py = toY(pt.rpm);
                    const active = draggingIdx === i || hoveredIdx === i;
                    const labelX = Math.min(SVG_W - PAD_R - 36, Math.max(PAD_L + 36, px));
                    const labelY = py - 15 < PAD_T + 10 ? py + 23 : py - 13;
                    return (
                      <g
                        key={i}
                        style={{ cursor: draggingIdx === i ? "grabbing" : "grab" }}
                        onPointerEnter={() => setHoveredIdx(i)}
                        onPointerLeave={() => setHoveredIdx(null)}
                        onPointerDown={(e) => {
                          e.currentTarget.setPointerCapture(e.pointerId);
                          setDraggingIdx(i);
                        }}
                      >
                        {/* Invisible larger hit target */}
                        <circle cx={px} cy={py} r="14" fill="transparent" />
                        {active && (
                          <circle
                            cx={px}
                            cy={py}
                            r="12"
                            fill="var(--sb-accent)"
                            opacity="0.2"
                          />
                        )}
                        <circle
                          cx={px}
                          cy={py}
                          r={active ? 8 : 6.5}
                          fill="var(--sb-panel)"
                          stroke="var(--sb-accent)"
                          strokeWidth="2.4"
                        />
                        <text
                          x={labelX}
                          y={labelY}
                          textAnchor="middle"
                          fill={active ? "var(--sb-accent)" : "var(--sb-text)"}
                          fontSize="10"
                          fontWeight="600"
                          className="sb-mono"
                        >
                          {formatTemp(pt.temp_c, tempUnit)} / {pt.rpm}
                        </text>
                      </g>
                    );
                  })}
                </svg>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] sb-muted">
                <span>
                  {t(
                    lang,
                    "拖动图中节点可直接调整温度与转速映射，松手后自动按温度排序。",
                    "Drag any node to adjust temperature-RPM mapping; nodes auto-sort on release.",
                  )}
                </span>
                {liveTemp != null && liveCurveRpm != null && (
                  <span className="sb-mono inline-flex items-center gap-1.5" style={{ color: "var(--sb-cyan)" }}>
                    <span className="w-1.5 h-1.5 rounded-full" style={{ backgroundColor: "var(--sb-cyan)" }} />
                    {t(lang, "当前工况：", "Live point: ")}
                    {formatTemp(liveTemp, tempUnit)} → {liveCurveRpm} RPM
                  </span>
                )}
              </div>
            </section>

            {/* Parameters & Anchor Table */}
            <section className="sb-surface p-5 space-y-5">
              <div className="space-y-4">
                <div className="sb-eyebrow">{t(lang, "传感与防抖参数", "Sensor & Damping")}</div>

                <div className="space-y-1.5">
                  <span className="text-[11.5px] font-medium sb-text-2 block">
                    {t(lang, "参考温度源", "Sensor Source")}
                  </span>
                  <SelectField
                    ariaLabel={t(lang, "参考温度源", "Sensor Source")}
                    value={curve.sensor_source.type}
                    options={[
                      { value: "MaxCpuGpu", label: t(lang, "CPU / GPU 较高值", "Higher of CPU / GPU") },
                      { value: "Cpu", label: "CPU" },
                      { value: "Gpu", label: "GPU (NVML)" },
                      { value: "Weighted", label: t(lang, "加权混合", "Weighted Blend") },
                    ]}
                    onChange={(ty) =>
                      updateCurve((c) => ({
                        ...c,
                        sensor_source:
                          ty === "Weighted"
                            ? { type: "Weighted", cpu_weight: 0.5, gpu_weight: 0.5 }
                            : { type: ty as "Cpu" | "Gpu" | "MaxCpuGpu" },
                      }))
                    }
                  />
                  {curve.sensor_source.type === "Weighted" && (
                    <div className="sb-inset p-3 space-y-1.5 mt-2">
                      <div className="flex justify-between text-[11px] sb-mono">
                        <span style={{ color: "var(--sb-accent)" }}>
                          CPU {Math.round(curve.sensor_source.cpu_weight * 100)}%
                        </span>
                        <span style={{ color: "var(--sb-cyan)" }}>
                          GPU {Math.round(curve.sensor_source.gpu_weight * 100)}%
                        </span>
                      </div>
                      <input
                        type="range"
                        min={0}
                        max={100}
                        step={5}
                        value={Math.round(curve.sensor_source.cpu_weight * 100)}
                        onChange={(e) => {
                          const cpuPct = Number(e.target.value);
                          updateCurve((c) => ({
                            ...c,
                            sensor_source: {
                              type: "Weighted",
                              cpu_weight: cpuPct / 100,
                              gpu_weight: (100 - cpuPct) / 100,
                            },
                          }));
                        }}
                        className="w-full"
                        aria-label={t(lang, "CPU / GPU 权重比例", "CPU / GPU Weight")}
                      />
                    </div>
                  )}
                </div>

                <div className="sb-inset p-3 space-y-1.5">
                  <div className="flex justify-between text-[11.5px]">
                    <span className="sb-text-2 font-medium">
                      {t(lang, "滞回防抖温差", "Hysteresis")}
                    </span>
                    <span className="sb-mono font-semibold">±{curve.hysteresis_c}°C</span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={10}
                    step={0.5}
                    value={curve.hysteresis_c}
                    onChange={(e) =>
                      updateCurve((c) => ({ ...c, hysteresis_c: Number(e.target.value) }))
                    }
                    className="w-full"
                  />
                </div>

                <div className="grid grid-cols-2 gap-3">
                  <label className="space-y-1">
                    <span className="text-[11px] sb-text-2 font-medium block">
                      {t(lang, "升速斜率 (RPM/s)", "Ramp Up (RPM/s)")}
                    </span>
                    <input
                      type="number"
                      min={50}
                      max={2000}
                      step={50}
                      value={curve.ramp_up_rpm_per_sec}
                      onChange={(e) =>
                        updateCurve((c) => ({
                          ...c,
                          ramp_up_rpm_per_sec: Number(e.target.value) || 100,
                        }))
                      }
                      className="sb-input sb-mono"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] sb-text-2 font-medium block">
                      {t(lang, "降速斜率 (RPM/s)", "Ramp Down (RPM/s)")}
                    </span>
                    <input
                      type="number"
                      min={50}
                      max={2000}
                      step={50}
                      value={curve.ramp_down_rpm_per_sec}
                      onChange={(e) =>
                        updateCurve((c) => ({
                          ...c,
                          ramp_down_rpm_per_sec: Number(e.target.value) || 100,
                        }))
                      }
                      className="sb-input sb-mono"
                    />
                  </label>
                </div>
              </div>

              <div
                className="pt-4 space-y-2.5"
                style={{ borderTop: "1px solid var(--sb-border)" }}
              >
                <div className="flex items-center justify-between">
                  <span className="sb-eyebrow">{t(lang, "控制节点列表", "Control Points")}</span>
                  <button
                    type="button"
                    onClick={() =>
                      updateCurve((c) => {
                        const s = [...c.points].sort((a, b) => a.temp_c - b.temp_c);
                        let bestTemp = 60;
                        let bestRpm = 2000;
                        let maxGap = -1;
                        for (let i = 0; i < s.length - 1; i++) {
                          const gap = s[i + 1].temp_c - s[i].temp_c;
                          if (gap > maxGap) {
                            maxGap = gap;
                            bestTemp = Math.round((s[i].temp_c + s[i + 1].temp_c) / 2);
                            bestRpm = Math.round((s[i].rpm + s[i + 1].rpm) / 2 / 25) * 25;
                          }
                        }
                        if (maxGap < 2 && s.length > 0) {
                          const last = s[s.length - 1];
                          const first = s[0];
                          if (TEMP_MAX - last.temp_c >= first.temp_c - TEMP_MIN) {
                            bestTemp = Math.min(TEMP_MAX, last.temp_c + 5);
                            bestRpm = Math.min(RPM_MAX, last.rpm + 200);
                          } else {
                            bestTemp = Math.max(TEMP_MIN, first.temp_c - 5);
                            bestRpm = Math.max(RPM_MIN, first.rpm - 200);
                          }
                        }
                        return {
                          ...c,
                          points: [
                            ...c.points,
                            { temp_c: bestTemp, rpm: bestRpm } as CurvePoint,
                          ].sort((a, b) => a.temp_c - b.temp_c),
                        };
                      })
                    }
                    className="sb-btn-ghost !h-6 text-[11px]"
                    style={{ color: "var(--sb-accent)" }}
                  >
                    <Plus className="w-3 h-3" />
                    {t(lang, "添加", "Add")}
                  </button>
                </div>
                <div className="grid grid-cols-[68px_20px_1fr_30px_24px] gap-1.5 text-[10.5px] sb-muted px-0.5">
                  <span>{t(lang, "温度", "Temp")}</span>
                  <span />
                  <span>{t(lang, "转速", "Speed")}</span>
                  <span />
                  <span />
                </div>
                <div className="space-y-1.5 max-h-[212px] overflow-y-auto pr-1">
                  {curve.points.map((pt, i) => (
                    <div
                      key={i}
                      className="grid grid-cols-[68px_20px_1fr_30px_24px] gap-1.5 items-center text-[12px]"
                    >
                      <input
                        type="number"
                        min={TEMP_MIN}
                        max={TEMP_MAX}
                        value={pt.temp_c}
                        onChange={(e) =>
                          updateCurve((c) => ({
                            ...c,
                            points: c.points.map((p, idx) =>
                              idx === i ? { ...p, temp_c: Number(e.target.value) } : p,
                            ),
                          }))
                        }
                        className="sb-input !h-8 sb-mono !text-[12px]"
                        aria-label={`Point ${i + 1} temp`}
                      />
                      <span className="sb-muted text-[11px] text-center">→</span>
                      <input
                        type="number"
                        min={RPM_MIN}
                        max={RPM_MAX}
                        step={50}
                        value={pt.rpm}
                        onChange={(e) =>
                          updateCurve((c) => ({
                            ...c,
                            points: c.points.map((p, idx) =>
                              idx === i ? { ...p, rpm: Number(e.target.value) } : p,
                            ),
                          }))
                        }
                        className="sb-input !h-8 sb-mono !text-[12px]"
                        aria-label={`Point ${i + 1} RPM`}
                      />
                      <span className="sb-muted text-[10px] text-center">RPM</span>
                      <button
                        type="button"
                        disabled={curve.points.length <= 2}
                        onClick={() =>
                          updateCurve((c) => ({
                            ...c,
                            points: c.points.filter((_, idx) => idx !== i),
                          }))
                        }
                        className="w-6 h-6 rounded-md inline-flex items-center justify-center sb-muted hover:bg-[var(--sb-danger-soft)] disabled:opacity-20 cursor-pointer transition-colors"
                        style={{ color: curve.points.length > 2 ? "var(--sb-danger)" : undefined }}
                        aria-label={`Remove point ${i + 1}`}
                      >
                        ×
                      </button>
                    </div>
                  ))}
                </div>
              </div>
            </section>
          </div>

          {/* Per-Brand & Customizable Gear RPM Presets */}
          <GearPresetsEditor
            config={config}
            status={status}
            onSaveConfig={onSaveConfig}
            onSynced={onRefreshStatus}
          />
        </>
      )}
    </div>
  );
};
