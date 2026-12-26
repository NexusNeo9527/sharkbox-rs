import React, { useEffect, useRef, useState } from "react";
import { Check, Plus, Save, Trash2 } from "lucide-react";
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
const SVG_H = 300;
const PAD_L = 50;
const PAD_R = 22;
const PAD_T = 22;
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

export const CoolingView: React.FC<Props> = ({ config, status, onSaveConfig, onRefreshStatus }) => {
  const lang = config.general.language;
  const tempUnit = config.general.temp_unit;
  const [selectedId, setSelectedId] = useState<string>(config.curves[0]?.id ?? "");
  const [draft, setDraft] = useState<AppConfig>(config);
  const [draggingIdx, setDraggingIdx] = useState<number | null>(null);
  const [savedToast, setSavedToast] = useState(false);
  const [subTab, setSubTab] = useState<"curves" | "history">("curves");
  const svgRef = useRef<SVGSVGElement | null>(null);

  useEffect(() => {
    setDraft(config);
  }, [config]);

  const dirty = JSON.stringify(draft) !== JSON.stringify(config);
  const curve = draft.curves.find((c) => c.id === selectedId) ?? draft.curves[0];
  if (!curve) return null;

  const updateCurve = (fn: (c: FanCurve) => FanCurve) => {
    setDraft((prev) => ({
      ...prev,
      curves: prev.curves.map((c) => (c.id === curve.id ? fn(c) : c)),
    }));
  };

  const handleSave = async () => {
    await onSaveConfig(draft);
    setSavedToast(true);
    setTimeout(() => setSavedToast(false), 1800);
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
    setDraft((prev) => ({ ...prev, curves: next }));
    setSelectedId(next[0].id);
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

  const liveTemp =
    status.active_curve_temp_c ??
    status.telemetry?.gpu_temp_c ??
    status.telemetry?.cpu_temp_c ??
    null;

  const isDefaultAc =
    draft.ac_default.cooling?.kind === "Curve" &&
    draft.ac_default.cooling.value === curve.id;
  const isDefaultBattery =
    draft.battery_default.cooling?.kind === "Curve" &&
    draft.battery_default.cooling.value === curve.id;

  return (
    <div className="space-y-4">
      {/* Sub-view switcher */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div
          className="inline-flex items-center p-0.5 rounded-md gap-0.5"
          style={{ backgroundColor: "var(--sb-panel-2)", border: "1px solid var(--sb-border)" }}
        >
          {(
            [
              ["curves", t(lang, "温控曲线与档位", "Curves & Gears")],
              ["history", t(lang, "温度历史与会话报告", "Thermal History & Reports")],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              onClick={() => setSubTab(id)}
              className="h-7 px-3 rounded text-[12px] font-medium cursor-pointer transition-colors"
              style={
                subTab === id
                  ? {
                      backgroundColor: "var(--sb-panel)",
                      color: "var(--sb-text)",
                      border: "1px solid var(--sb-border-strong)",
                    }
                  : { color: "var(--sb-text-2)", border: "1px solid transparent" }
              }
            >
              {label}
            </button>
          ))}
        </div>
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
        <div className="flex flex-wrap items-center gap-1.5">
          <div
            className="inline-flex flex-wrap items-center p-0.5 rounded-md gap-0.5"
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
                  onClick={() => setSelectedId(c.id)}
                  className="h-7 px-3 rounded text-[12px] font-medium transition-colors cursor-pointer inline-flex items-center gap-1.5"
                  style={
                    active
                      ? {
                          backgroundColor: "var(--sb-panel)",
                          color: "var(--sb-text)",
                          border: "1px solid var(--sb-border-strong)",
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
          <button onClick={handleAddCurve} className="sb-btn-secondary">
            <Plus className="w-3.5 h-3.5" />
            {t(lang, "新建曲线", "New")}
          </button>
        </div>

        <div className="flex items-center gap-2.5">
          {dirty && !savedToast && (
            <span className="text-[11px]" style={{ color: "var(--sb-warn)" }}>
              {t(lang, "有未保存修改", "Unsaved changes")}
            </span>
          )}
          <button
            onClick={handleSave}
            className={dirty || savedToast ? "sb-btn-primary" : "sb-btn-secondary"}
          >
            {savedToast ? <Check className="w-3.5 h-3.5" /> : <Save className="w-3.5 h-3.5" />}
            {savedToast ? t(lang, "已保存", "Saved") : t(lang, "保存配置", "Save")}
          </button>
        </div>
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-3 gap-4">
        {/* Interactive SVG Graph */}
        <section className="xl:col-span-2 sb-surface p-5 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2.5 min-w-0">
              <input
                value={curve.name}
                onChange={(e) => updateCurve((c) => ({ ...c, name: e.target.value }))}
                className="sb-input !w-48 font-medium"
                aria-label={t(lang, "曲线名称", "Curve name")}
              />
              {isDefaultAc ? (
                <span
                  className="text-[11px] h-6 px-2 rounded inline-flex items-center font-medium"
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
                  className="text-[11px] h-6 px-2 rounded inline-flex items-center font-medium"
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

          <svg
            ref={svgRef}
            viewBox={`0 0 ${SVG_W} ${SVG_H}`}
            className="w-full h-auto select-none touch-none"
            onPointerMove={handlePointerMove}
            onPointerUp={handlePointerUp}
            onPointerLeave={handlePointerUp}
          >
            {/* High acoustic zone > 3000 RPM */}
            <rect
              x={PAD_L}
              y={PAD_T}
              width={SVG_W - PAD_L - PAD_R}
              height={toY(3000) - PAD_T}
              fill="var(--sb-danger-band)"
            />
            <line
              x1={PAD_L}
              y1={toY(3000)}
              x2={SVG_W - PAD_R}
              y2={toY(3000)}
              stroke="var(--sb-danger)"
              strokeOpacity="0.45"
              strokeDasharray="4 4"
            />
            <text
              x={SVG_W - PAD_R - 6}
              y={toY(3000) - 6}
              textAnchor="end"
              fill="var(--sb-danger)"
              fontSize="10"
              opacity="0.85"
            >
              {t(lang, "高噪区 > 3000 RPM", "High Acoustic > 3000 RPM")}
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

            {/* Live temperature vertical crosshair */}
            {liveTemp != null && (
              <g>
                <line
                  x1={toX(Math.min(TEMP_MAX, Math.max(TEMP_MIN, liveTemp)))}
                  y1={PAD_T}
                  x2={toX(Math.min(TEMP_MAX, Math.max(TEMP_MIN, liveTemp)))}
                  y2={SVG_H - PAD_B}
                  stroke="var(--sb-text-2)"
                  strokeWidth="1"
                  strokeDasharray="3 3"
                />
                <text
                  x={toX(Math.min(TEMP_MAX, Math.max(TEMP_MIN, liveTemp))) + 5}
                  y={PAD_T + 12}
                  fill="var(--sb-text)"
                  fontSize="10"
                  fontWeight="600"
                  className="sb-mono"
                >
                  {formatTemp(liveTemp, tempUnit)}
                </text>
              </g>
            )}

            {/* Area & Curve */}
            <polygon points={areaPoints} fill="var(--sb-chart-fill)" />
            <polyline
              points={pathPoints}
              fill="none"
              stroke="var(--sb-accent)"
              strokeWidth="2.25"
              strokeLinecap="round"
              strokeLinejoin="round"
            />

            {/* Draggable anchor handles */}
            {curve.points.map((pt, i) => (
              <g
                key={i}
                style={{ cursor: "grab" }}
                onPointerDown={(e) => {
                  e.currentTarget.setPointerCapture(e.pointerId);
                  setDraggingIdx(i);
                }}
              >
                <circle
                  cx={toX(pt.temp_c)}
                  cy={toY(pt.rpm)}
                  r={draggingIdx === i ? 9 : 7}
                  fill="var(--sb-panel)"
                  stroke="var(--sb-accent)"
                  strokeWidth="2.25"
                />
                <text
                  x={toX(pt.temp_c)}
                  y={toY(pt.rpm) - 13}
                  textAnchor="middle"
                  fill="var(--sb-text)"
                  fontSize="10"
                  fontWeight="500"
                  className="sb-mono"
                >
                  {formatTemp(pt.temp_c, tempUnit)} / {pt.rpm}
                </text>
              </g>
            ))}
          </svg>

          <p className="text-[11px] sb-muted">
            {t(
              lang,
              "拖动图中节点可直接调整温度与转速映射，松手后自动按温度排序。",
              "Drag any node to adjust temperature-RPM mapping; nodes auto-sort on release.",
            )}
          </p>
        </section>

        {/* Parameters & Anchor Table */}
        <section className="sb-surface p-5 space-y-4">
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
              <div className="sb-inset p-2.5 space-y-1.5 mt-2">
                <div className="flex justify-between text-[11px] sb-mono">
                  <span className="sb-text-2">
                    CPU {Math.round(curve.sensor_source.cpu_weight * 100)}%
                  </span>
                  <span className="sb-text-2">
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

          <div className="space-y-1.5">
            <div className="flex justify-between text-[11px]">
              <span className="sb-text-2 font-medium">
                {t(lang, "滞回防抖温差", "Hysteresis")}
              </span>
              <span className="sb-mono font-medium">±{curve.hysteresis_c}°C</span>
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

          <div
            className="pt-3 space-y-2"
            style={{ borderTop: "1px solid var(--sb-border)" }}
          >
            <div className="flex items-center justify-between">
              <span className="text-[11px] font-medium sb-text-2">
                {t(lang, "节点列表", "Control Points")}
              </span>
              <button
                onClick={() =>
                  updateCurve((c) => ({
                    ...c,
                    points: [
                      ...c.points,
                      { temp_c: 75, rpm: 2600 } as CurvePoint,
                    ].sort((a, b) => a.temp_c - b.temp_c),
                  }))
                }
                className="sb-btn-ghost !h-6 text-[11px]"
                style={{ color: "var(--sb-accent)" }}
              >
                <Plus className="w-3 h-3" />
                {t(lang, "添加", "Add")}
              </button>
            </div>
            <div className="grid grid-cols-[72px_24px_1fr_32px_24px] gap-1.5 text-[10.5px] sb-muted px-0.5">
              <span>{t(lang, "温度", "Temp")}</span>
              <span />
              <span>{t(lang, "转速", "Speed")}</span>
              <span />
              <span />
            </div>
            <div className="space-y-1.5 max-h-[210px] overflow-y-auto pr-1">
              {curve.points.map((pt, i) => (
                <div
                  key={i}
                  className="grid grid-cols-[72px_24px_1fr_32px_24px] gap-1.5 items-center text-[12px]"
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
                  />
                  <span className="sb-muted text-[10px] text-center">RPM</span>
                  <button
                    disabled={curve.points.length <= 2}
                    onClick={() =>
                      updateCurve((c) => ({
                        ...c,
                        points: c.points.filter((_, idx) => idx !== i),
                      }))
                    }
                    className="w-6 h-6 rounded inline-flex items-center justify-center sb-muted hover:opacity-80 disabled:opacity-20 cursor-pointer"
                    style={{ color: curve.points.length > 2 ? "var(--sb-danger)" : undefined }}
                    aria-label="Remove point"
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
