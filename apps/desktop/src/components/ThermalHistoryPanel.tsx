import React, { useCallback, useEffect, useMemo, useState } from "react";
import { Download, Play, Square, Trash2 } from "lucide-react";
import { api } from "../lib/api";
import { formatTemp, t } from "../lib/i18n";
import type { ThermalHistoryResponse, ThermalSample, ThermalSessionReport } from "../lib/types";

interface Props {
  lang: string;
  tempUnit: string;
  maxRpm?: number;
}

function fmtTime(ms: number): string {
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}:${String(
    d.getSeconds(),
  ).padStart(2, "0")}`;
}

function fmtDuration(secs: number): string {
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return m > 0 ? `${m}m ${s}s` : `${s}s`;
}

function toDisplayTemp(c: number | null, unit: string): number | null {
  if (c == null) return null;
  return unit === "F" ? (c * 9) / 5 + 32 : c;
}

function fmtDelta(a: number | null, b: number | null, unit: string, suffix: string): string {
  if (a == null || b == null) return "--";
  const va = suffix === "RPM" ? a : (toDisplayTemp(a, unit) ?? a);
  const vb = suffix === "RPM" ? b : (toDisplayTemp(b, unit) ?? b);
  const diff = vb - va;
  const sign = diff > 0 ? "+" : "";
  const val = suffix === "RPM" ? Math.round(diff) : diff.toFixed(1);
  return `${sign}${val}${suffix}`;
}

function MiniSessionChart({ samples, maxRpm }: { samples: ThermalSample[]; maxRpm: number }) {
  if (samples.length < 2) {
    return <div className="w-24 h-7 rounded" style={{ backgroundColor: "var(--sb-panel-2)" }} />;
  }
  const w = 96;
  const h = 28;
  const toLine = (vals: (number | null)[], min: number, max: number) => {
    const pts: string[] = [];
    vals.forEach((v, i) => {
      if (v == null) return;
      const x = (i / Math.max(1, vals.length - 1)) * w;
      const y = h - 2 - Math.min(1, Math.max(0, (v - min) / Math.max(1, max - min))) * (h - 4);
      pts.push(`${x.toFixed(1)},${y.toFixed(1)}`);
    });
    return pts.join(" ");
  };
  return (
    <svg width={w} height={h} viewBox={`0 0 ${w} ${h}`} className="shrink-0 rounded" style={{ backgroundColor: "var(--sb-panel-2)" }}>
      <polyline fill="none" stroke="var(--sb-accent)" strokeOpacity="0.35" strokeWidth="1" points={toLine(samples.map((s) => s.rpm), 0, maxRpm)} />
      <polyline fill="none" stroke="#0EA5E9" strokeWidth="1.2" points={toLine(samples.map((s) => s.gpu_temp_c), 25, 100)} />
      <polyline fill="none" stroke="var(--sb-accent)" strokeWidth="1.4" points={toLine(samples.map((s) => s.cpu_temp_c), 25, 100)} />
    </svg>
  );
}

export const ThermalHistoryPanel: React.FC<Props> = ({ lang, tempUnit, maxRpm = 4000 }) => {
  const [windowMins, setWindowMins] = useState<5 | 15 | 30>(15);
  const [data, setData] = useState<ThermalHistoryResponse>({
    samples: [],
    active_session: null,
    sessions: [],
  });
  const [sessionLabel, setSessionLabel] = useState("");
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);

  const poll = useCallback(async () => {
    try {
      const res = await api.getThermalHistory(windowMins);
      setData(res);
    } catch {
      // ignore transient error
    }
  }, [windowMins]);

  useEffect(() => {
    void poll();
    const tmr = setInterval(poll, 2000);
    return () => clearInterval(tmr);
  }, [poll]);

  const handleToggleManual = async () => {
    setBusy(true);
    try {
      const res = await api.toggleManualSession(sessionLabel.trim() || undefined);
      setData(res);
      if (res.active_session == null) {
        setSessionLabel("");
      }
    } finally {
      setBusy(false);
    }
  };

  const handleClearSessions = async () => {
    await api.clearThermalSessions();
    setSelectedIds([]);
    await poll();
  };

  const handleExportSessions = () => {
    const blob = new Blob([JSON.stringify(data.sessions, null, 2)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "sharkbox-thermal-sessions.json";
    a.click();
    URL.revokeObjectURL(url);
  };

  const toggleSelect = (id: string) => {
    setSelectedIds((prev) => {
      if (prev.includes(id)) return prev.filter((x) => x !== id);
      if (prev.length >= 2) return [prev[1], id];
      return [...prev, id];
    });
  };

  const comparePair = useMemo<[ThermalSessionReport, ThermalSessionReport] | null>(() => {
    if (selectedIds.length !== 2) return null;
    const a = data.sessions.find((s) => s.id === selectedIds[0]);
    const b = data.sessions.find((s) => s.id === selectedIds[1]);
    return a && b ? [a, b] : null;
  }, [selectedIds, data.sessions]);

  const W = 720;
  const H = 220;
  const PL = 42;
  const PR = 48;
  const PT = 16;
  const PB = 28;
  const samples = data.samples;

  const tempMin = 20;
  const tempMax = 100;
  const xAt = (i: number) => PL + (i / Math.max(1, samples.length - 1)) * (W - PL - PR);
  const yTemp = (c: number) => H - PB - Math.min(1, Math.max(0, (c - tempMin) / (tempMax - tempMin))) * (H - PT - PB);
  const yRpm = (r: number) => H - PB - Math.min(1, Math.max(0, r / Math.max(1000, maxRpm))) * (H - PT - PB);

  const buildPath = (fn: (s: ThermalSample) => number | null, yFn: (v: number) => number) => {
    let d = "";
    let penDown = false;
    samples.forEach((s, i) => {
      const v = fn(s);
      if (v == null) {
        penDown = false;
        return;
      }
      d += `${penDown ? "L" : "M"}${xAt(i).toFixed(1)},${yFn(v).toFixed(1)} `;
      penDown = true;
    });
    return d.trim();
  };

  const cpuPath = buildPath((s) => s.cpu_temp_c, yTemp);
  const gpuPath = buildPath((s) => s.gpu_temp_c, yTemp);
  const rpmAreaPath = useMemo(() => {
    if (samples.length < 2) return "";
    let firstIdx = -1;
    let lastIdx = -1;
    const pts: string[] = [];
    samples.forEach((s, i) => {
      if (s.rpm != null) {
        if (firstIdx === -1) firstIdx = i;
        lastIdx = i;
        pts.push(`${xAt(i).toFixed(1)},${yRpm(s.rpm).toFixed(1)}`);
      }
    });
    if (pts.length < 2 || firstIdx === -1 || lastIdx === -1) return "";
    const firstX = xAt(firstIdx).toFixed(1);
    const lastX = xAt(lastIdx).toFixed(1);
    const baseY = (H - PB).toFixed(1);
    return `M ${firstX},${baseY} L ${pts.join(" L ")} L ${lastX},${baseY} Z`;
  }, [samples, maxRpm]);

  const hovered = hoverIdx != null && samples[hoverIdx] ? samples[hoverIdx] : null;
  const tempUnitSym = tempUnit === "F" ? "°F" : "°C";

  return (
    <div className="space-y-4">
      {/* Rolling thermal history chart */}
      <section className="sb-surface p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-3">
            <h2 className="text-[13px] font-semibold">
              {t(lang, "历史温度与转速回看", "Thermal & RPM History")}
            </h2>
            <div className="flex items-center gap-3 text-[11px] sb-muted">
              <span className="inline-flex items-center gap-1">
                <span className="w-2.5 h-0.5 rounded" style={{ backgroundColor: "var(--sb-accent)" }} />
                CPU
              </span>
              <span className="inline-flex items-center gap-1">
                <span className="w-2.5 h-0.5 rounded" style={{ backgroundColor: "#0EA5E9" }} />
                GPU
              </span>
              <span className="inline-flex items-center gap-1">
                <span className="w-2.5 h-2 rounded-sm opacity-30" style={{ backgroundColor: "var(--sb-accent)" }} />
                RPM
              </span>
            </div>
          </div>

          <div
            className="inline-flex items-center p-0.5 rounded-md"
            style={{ backgroundColor: "var(--sb-panel-2)", border: "1px solid var(--sb-border)" }}
          >
            {([5, 15, 30] as const).map((m) => (
              <button
                key={m}
                onClick={() => setWindowMins(m)}
                className="px-2.5 h-6 rounded text-[11px] font-medium cursor-pointer"
                style={
                  windowMins === m
                    ? {
                        backgroundColor: "var(--sb-panel)",
                        color: "var(--sb-text)",
                        border: "1px solid var(--sb-border-strong)",
                      }
                    : { color: "var(--sb-muted)", border: "1px solid transparent" }
                }
              >
                {t(lang, `${m} 分钟`, `${m}m`)}
              </button>
            ))}
          </div>
        </div>

        <div className="relative">
          <svg
            viewBox={`0 0 ${W} ${H}`}
            className="w-full h-[220px] select-none"
            onPointerMove={(e) => {
              if (samples.length < 2) return;
              const rect = e.currentTarget.getBoundingClientRect();
              const sx = ((e.clientX - rect.left) / rect.width) * W;
              const frac = Math.min(1, Math.max(0, (sx - PL) / (W - PL - PR)));
              setHoverIdx(Math.round(frac * (samples.length - 1)));
            }}
            onPointerLeave={() => setHoverIdx(null)}
          >
            {[20, 40, 60, 80, 100].map((tc) => (
              <g key={tc}>
                <line
                  x1={PL}
                  y1={yTemp(tc)}
                  x2={W - PR}
                  y2={yTemp(tc)}
                  stroke="var(--sb-grid)"
                  strokeDasharray="3 3"
                />
                <text
                  x={PL - 6}
                  y={yTemp(tc) + 3}
                  textAnchor="end"
                  fontSize="9.5"
                  fill="var(--sb-muted)"
                  className="sb-mono"
                >
                  {tempUnit === "F" ? `${Math.round((tc * 9) / 5 + 32)}°` : `${tc}°`}
                </text>
              </g>
            ))}
            {[0, 0.5, 1].map((f) => {
              const r = Math.round(maxRpm * f);
              return (
                <text
                  key={f}
                  x={W - PR + 6}
                  y={yRpm(r) + 3}
                  textAnchor="start"
                  fontSize="9.5"
                  fill="var(--sb-muted)"
                  className="sb-mono"
                >
                  {r}
                </text>
              );
            })}

            {rpmAreaPath && <path d={rpmAreaPath} fill="var(--sb-accent)" opacity="0.1" />}
            {gpuPath && <path d={gpuPath} fill="none" stroke="#0EA5E9" strokeWidth="1.8" />}
            {cpuPath && <path d={cpuPath} fill="none" stroke="var(--sb-accent)" strokeWidth="2" />}

            {hovered && hoverIdx != null && (
              <line
                x1={xAt(hoverIdx)}
                y1={PT}
                x2={xAt(hoverIdx)}
                y2={H - PB}
                stroke="var(--sb-border-strong)"
                strokeWidth="1"
              />
            )}

            {samples.length >= 2 && (
              <>
                <text x={PL} y={H - 8} fontSize="9.5" fill="var(--sb-muted)" className="sb-mono">
                  {fmtTime(samples[0].timestamp_ms)}
                </text>
                <text x={W - PR} y={H - 8} textAnchor="end" fontSize="9.5" fill="var(--sb-muted)" className="sb-mono">
                  {fmtTime(samples[samples.length - 1].timestamp_ms)}
                </text>
              </>
            )}
          </svg>

          {hovered && (
            <div
              className="pointer-events-none absolute top-2 left-12 px-2.5 py-1.5 rounded text-[11px] sb-mono flex flex-wrap items-center gap-3"
              style={{
                backgroundColor: "var(--sb-panel)",
                border: "1px solid var(--sb-border-strong)",
              }}
            >
              <span className="sb-muted">{fmtTime(hovered.timestamp_ms)}</span>
              <span style={{ color: "var(--sb-accent)" }}>
                CPU {formatTemp(hovered.cpu_temp_c, tempUnit)}
              </span>
              <span style={{ color: "#0EA5E9" }}>
                GPU {formatTemp(hovered.gpu_temp_c, tempUnit)}
              </span>
              <span>{hovered.rpm != null ? `${hovered.rpm} RPM` : "-- RPM"}</span>
              {hovered.active_rule && (
                <span className="font-sans sb-text-2 max-w-[180px] truncate">
                  {hovered.active_rule}
                </span>
              )}
            </div>
          )}

          {samples.length < 2 && (
            <div className="absolute inset-0 flex items-center justify-center text-[12px] sb-muted pointer-events-none">
              {t(lang, "正在采集温度历史数据，请稍候...", "Collecting thermal history samples...")}
            </div>
          )}
        </div>
      </section>

      {/* Session Reports & Comparison */}
      <section className="sb-surface p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-[13px] font-semibold">
              {t(lang, "游戏会话压温报告", "Game Session Thermal Reports")}
            </h2>
            <p className="text-[11px] sb-muted mt-0.5">
              {t(
                lang,
                "规则命中时自动记录；也可手动录制对比 2 档 vs 3 档压温效果（勾选两条记录即可对比）。",
                "Auto-records during active rules, or record manually to compare two sessions side by side.",
              )}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {!data.active_session?.manual && (
              <input
                value={sessionLabel}
                onChange={(e) => setSessionLabel(e.target.value)}
                placeholder={t(lang, "标签，如 2档测试", "Label, e.g. Gear 2 test")}
                className="sb-input !h-8 !w-[148px] !text-[12px]"
              />
            )}
            <button
              onClick={handleToggleManual}
              disabled={busy}
              className={data.active_session?.manual ? "sb-btn-secondary !h-8" : "sb-btn-primary !h-8"}
            >
              {data.active_session?.manual ? (
                <>
                  <Square className="w-3 h-3" />
                  {t(lang, "结束记录", "Stop")}
                </>
              ) : (
                <>
                  <Play className="w-3 h-3" />
                  {t(lang, "开始手动记录", "Record Session")}
                </>
              )}
            </button>
            <button
              onClick={handleExportSessions}
              disabled={data.sessions.length === 0}
              className="sb-btn-secondary !h-8 disabled:opacity-40"
            >
              <Download className="w-3.5 h-3.5" />
              {t(lang, "导出", "Export")}
            </button>
            <button
              onClick={handleClearSessions}
              disabled={data.sessions.length === 0}
              className="sb-btn-secondary !h-8 disabled:opacity-40"
            >
              <Trash2 className="w-3.5 h-3.5" />
              {t(lang, "清空", "Clear")}
            </button>
          </div>
        </div>

        {/* Live active session */}
        {data.active_session && (
          <div
            className="rounded-md p-3 flex flex-wrap items-center justify-between gap-3 text-[12px]"
            style={{
              backgroundColor: "var(--sb-accent-soft)",
              border: "1px solid var(--sb-accent-border)",
            }}
          >
            <div className="flex items-center gap-2 min-w-0">
              <span className="w-2 h-2 rounded-full animate-pulse shrink-0" style={{ backgroundColor: "var(--sb-accent)" }} />
              <span className="font-medium truncate">{data.active_session.rule_name}</span>
              <span className="sb-mono text-[11px] sb-text-2">{data.active_session.cooling_label}</span>
              <span className="sb-mono text-[11px] sb-muted">{fmtDuration(data.active_session.duration_secs)}</span>
            </div>
            <div className="flex flex-wrap items-center gap-3 sb-mono text-[11.5px]">
              <span>
                CPU {formatTemp(data.active_session.avg_cpu_temp_c, tempUnit)} / {formatTemp(data.active_session.max_cpu_temp_c, tempUnit)}
              </span>
              <span>
                GPU {formatTemp(data.active_session.avg_gpu_temp_c, tempUnit)} / {formatTemp(data.active_session.max_gpu_temp_c, tempUnit)}
              </span>
              <span>{data.active_session.avg_rpm ?? "--"} RPM</span>
            </div>
          </div>
        )}

        {/* Side-by-side comparison */}
        {comparePair && (
          <div
            className="rounded-md p-3 space-y-2 text-[11.5px]"
            style={{
              backgroundColor: "var(--sb-panel-2)",
              border: "1px solid var(--sb-border-strong)",
            }}
          >
            <div className="flex flex-wrap items-center justify-between gap-2 font-medium">
              <span>
                {t(lang, "对比：", "Compare: ")}
                <span className="sb-text-2">{comparePair[0].rule_name}</span>
                <span className="sb-muted mx-1.5">vs</span>
                <span>{comparePair[1].rule_name}</span>
              </span>
              <span className="sb-muted text-[10.5px]">
                {t(lang, "负值代表降温", "Negative = cooler")}
              </span>
            </div>
            <div className="grid grid-cols-2 sm:grid-cols-5 gap-2 sb-mono">
              {[
                [t(lang, "Δ CPU 均温", "Δ CPU Avg"), fmtDelta(comparePair[0].avg_cpu_temp_c, comparePair[1].avg_cpu_temp_c, tempUnit, tempUnitSym)],
                [t(lang, "Δ CPU 峰值", "Δ CPU Max"), fmtDelta(comparePair[0].max_cpu_temp_c, comparePair[1].max_cpu_temp_c, tempUnit, tempUnitSym)],
                [t(lang, "Δ GPU 均温", "Δ GPU Avg"), fmtDelta(comparePair[0].avg_gpu_temp_c, comparePair[1].avg_gpu_temp_c, tempUnit, tempUnitSym)],
                [t(lang, "Δ GPU 峰值", "Δ GPU Max"), fmtDelta(comparePair[0].max_gpu_temp_c, comparePair[1].max_gpu_temp_c, tempUnit, tempUnitSym)],
                [t(lang, "Δ 平均转速", "Δ Avg RPM"), fmtDelta(comparePair[0].avg_rpm, comparePair[1].avg_rpm, tempUnit, "RPM")],
              ].map(([lbl, val]) => (
                <div key={lbl} className="rounded px-2.5 py-1.5" style={{ backgroundColor: "var(--sb-panel)", border: "1px solid var(--sb-border)" }}>
                  <div className="text-[10px] sb-muted font-sans">{lbl}</div>
                  <div className="font-semibold mt-0.5">{val}</div>
                </div>
              ))}
            </div>
          </div>
        )}

        {/* Session list */}
        {data.sessions.length > 0 ? (
          <div className="divide-y divide-[var(--sb-border)] rounded-md border border-[var(--sb-border)] overflow-hidden">
            {data.sessions.map((s) => {
              const checked = selectedIds.includes(s.id);
              return (
                <label
                  key={s.id}
                  className="px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-3 cursor-pointer text-[12px]"
                  style={{ backgroundColor: checked ? "var(--sb-accent-soft)" : "var(--sb-panel)" }}
                >
                  <div className="flex items-center gap-2.5 min-w-0">
                    <input
                      type="checkbox"
                      checked={checked}
                      onChange={() => toggleSelect(s.id)}
                      className="accent-[var(--sb-accent)]"
                    />
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="font-medium truncate">{s.rule_name}</span>
                        <span className="text-[10px] px-1.5 py-0.5 rounded sb-mono sb-text-2" style={{ backgroundColor: "var(--sb-panel-2)", border: "1px solid var(--sb-border)" }}>
                          {s.cooling_label}
                        </span>
                        {s.manual && (
                          <span className="text-[10px] px-1.5 py-0.5 rounded sb-muted" style={{ backgroundColor: "var(--sb-panel-2)" }}>
                            {t(lang, "手动", "Manual")}
                          </span>
                        )}
                      </div>
                      <div className="text-[10.5px] sb-mono sb-muted mt-0.5">
                        {fmtTime(s.started_ms)} · {fmtDuration(s.duration_secs)} · {s.sample_count} pts
                      </div>
                    </div>
                  </div>
                  <div className="flex items-center gap-3">
                    <div className="sb-mono text-[11px] flex flex-wrap items-center gap-3">
                      <span style={{ color: "var(--sb-accent)" }}>
                        CPU {formatTemp(s.avg_cpu_temp_c, tempUnit)} / {formatTemp(s.max_cpu_temp_c, tempUnit)}
                      </span>
                      <span style={{ color: "#0EA5E9" }}>
                        GPU {formatTemp(s.avg_gpu_temp_c, tempUnit)} / {formatTemp(s.max_gpu_temp_c, tempUnit)}
                      </span>
                      <span className="sb-text-2">{s.avg_rpm ?? "--"} RPM</span>
                    </div>
                    <MiniSessionChart samples={s.samples} maxRpm={maxRpm} />
                  </div>
                </label>
              );
            })}
          </div>
        ) : (
          <div className="sb-inset p-4 text-center text-[12px] sb-muted">
            {t(
              lang,
              "暂无会话报告。运行游戏触发规则满 10 秒后会自动生成，也可点击上方「开始手动记录」。",
              "No session reports yet. Play a game matching a rule (>10s) or click Record Session.",
            )}
          </div>
        )}
      </section>
    </div>
  );
};
