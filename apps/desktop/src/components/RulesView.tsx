import React, { useEffect, useMemo, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  BatteryMedium,
  Check,
  ChevronDown,
  ChevronUp,
  FolderOpen,
  FolderPlus,
  Moon,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Search,
  Share2,
  Trash2,
  Upload,
  X,
  Zap,
} from "lucide-react";
import type {
  AppConfig,
  CoolingAction,
  EngineStatus,
  MatchScope,
  PowerCondition,
  PriorityRule,
  RgbEffectConfig,
  RuleCombineMode,
  RuleEvaluationResult,
  RunningProcess,
  SimulationInput,
} from "../lib/types";
import { api, isTauri } from "../lib/api";
import {
  formatCoolingAction,
  formatRgbAction,
  formatRuleTraceStatus,
  t,
} from "../lib/i18n";
import { Modal, SelectField, Switch } from "./ui";
import { hexToRgb, RgbEffectPicker, rgbToHex } from "./RgbEffectPicker";
import { JsonShareModal } from "./JsonShareModal";

function defaultRgbEffect(): RgbEffectConfig {
  return {
    mode: 1,
    sub_mode: 1,
    param: 2750,
    brightness: 80,
    speed: 20,
    r: 0x10,
    g: 0xd9,
    b: 0x98,
  };
}

function RgbBadge({
  sw,
  eff,
  lang,
}: {
  sw: boolean | null | undefined;
  eff: RgbEffectConfig | null | undefined;
  lang: string;
}) {
  const info = formatRgbAction(sw, eff, lang);
  if (!info) return null;
  return (
    <span
      className="inline-flex items-center gap-1 text-[10.5px] px-1.5 h-5 rounded w-fit"
      style={{
        backgroundColor: "var(--sb-panel-2)",
        color: sw === false ? "var(--sb-muted)" : "var(--sb-text-2)",
        border: "1px solid var(--sb-border)",
      }}
    >
      {info.hex && (
        <span
          className="w-2 h-2 rounded-full shrink-0"
          style={{ backgroundColor: info.hex }}
        />
      )}
      <span className="truncate">{info.label}</span>
    </span>
  );
}

interface Props {
  config: AppConfig;
  status: EngineStatus;
  onSaveConfig: (cfg: AppConfig) => Promise<void>;
}

type DiagTab = "live" | "history" | "simulate";

function makeEmptyRule(priority = 600, lang = "zh-CN"): PriorityRule {
  return {
    id: `rule-${Date.now()}`,
    name: t(lang, "新建场景规则", "New App Rule"),
    enabled: true,
    priority,
    combine_mode: "Exclusive",
    matchers: {
      process_names: [],
      exclude_process_names: [],
      path_globs: [],
      window_title_contains: [],
      scope: "Running",
      power: "Any",
      time_window: null,
      min_temp_c: null,
    },
    action: {
      cooling: { kind: "Gear", value: 3 },
      max_rpm_cap: null,
      rgb_switch: null,
      rgb_effect: null,
      lcd_switch: null,
    },
    enter_delay_secs: 2,
    exit_hold_secs: 20,
  };
}

function StatusPill({ status, timer, lang }: { status: string; timer: number | null; lang: string }) {
  let label = t(lang, "未命中", "Idle");
  let bg = "var(--sb-panel-2)";
  let color = "var(--sb-muted)";
  let border = "var(--sb-border)";

  if (status === "Active") {
    label = t(lang, "生效中", "Active");
    bg = "var(--sb-accent-soft)";
    color = "var(--sb-accent)";
    border = "var(--sb-accent-border)";
  } else if (status === "PendingEnter") {
    label = t(lang, "防抖中", "Pending");
    bg = "var(--sb-warn-soft)";
    color = "var(--sb-warn)";
    border = "var(--sb-warn-border)";
  } else if (status === "CoolingDown") {
    label = t(lang, "余热保持", "Cooldown");
    bg = "var(--sb-panel-2)";
    color = "var(--sb-text-2)";
    border = "var(--sb-border-strong)";
  } else if (status === "Disabled") {
    label = t(lang, "已禁用", "Disabled");
  }

  return (
    <span
      className="inline-flex items-center h-5 px-1.5 rounded text-[10px] font-medium sb-mono"
      style={{ backgroundColor: bg, color, border: `1px solid ${border}` }}
    >
      {label}
      {timer != null ? ` ${timer}s` : ""}
    </span>
  );
}

export const RulesView: React.FC<Props> = ({ config, status, onSaveConfig }) => {
  const lang = config.general.language;
  const [editing, setEditing] = useState<PriorityRule | null>(null);
  const [procInputText, setProcInputText] = useState("");
  const [globInputText, setGlobInputText] = useState("");
  const [excludeInputText, setExcludeInputText] = useState("");
  const [titleInputText, setTitleInputText] = useState("");
  const [showAdvancedMatchers, setShowAdvancedMatchers] = useState(false);
  const [ruleErr, setRuleErr] = useState<string | null>(null);
  const [procModalOpen, setProcModalOpen] = useState(false);
  const [procPickerMode, setProcPickerMode] = useState<"create" | "attach">("create");
  const [procLoading, setProcLoading] = useState(false);
  const [procs, setProcs] = useState<RunningProcess[]>([]);
  const [procQuery, setProcQuery] = useState("");
  const [gameModalOpen, setGameModalOpen] = useState(false);
  const [gamePickerMode, setGamePickerMode] = useState<"create" | "attach">("create");
  const [gameDirs, setGameDirs] = useState<string[]>([]);
  const [diagTab, setDiagTab] = useState<DiagTab>("live");
  const [shareRule, setShareRule] = useState<PriorityRule | null>(null);
  const [importModalOpen, setImportModalOpen] = useState(false);
  const [importJsonText, setImportJsonText] = useState("");
  const [importErr, setImportErr] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  useEffect(() => {
    if (!confirmDeleteId) return;
    const tmr = setTimeout(() => setConfirmDeleteId(null), 3000);
    return () => clearTimeout(tmr);
  }, [confirmDeleteId]);

  const [sim, setSim] = useState<SimulationInput>({
    process_names: ["Cyberpunk2077.exe"],
    exe_paths: ["D:\\Steam\\steamapps\\common\\Cyberpunk 2077\\Cyberpunk2077.exe"],
    window_title: "",
    is_fullscreen: true,
    on_ac: true,
    cpu_temp_c: 72,
    gpu_temp_c: 74,
    hour: 15,
    minute: 0,
  });
  const [simProcText, setSimProcText] = useState("Cyberpunk2077.exe");
  const [simPathText, setSimPathText] = useState(
    "D:\\Steam\\steamapps\\common\\Cyberpunk 2077\\Cyberpunk2077.exe",
  );
  const [simResult, setSimResult] = useState<RuleEvaluationResult | null>(null);

  useEffect(() => {
    setSimResult(null);
  }, [config.rules, config.ac_default, config.battery_default]);

  useEffect(() => {
    if (editing) {
      const m = editing.matchers;
      setProcInputText(m.process_names.join(", "));
      setGlobInputText(m.path_globs.join(", "));
      setExcludeInputText((m.exclude_process_names ?? []).join(", "));
      setTitleInputText((m.window_title_contains ?? []).join(", "));
      setShowAdvancedMatchers(
        (m.exclude_process_names?.length ?? 0) > 0 ||
          (m.window_title_contains?.length ?? 0) > 0 ||
          m.min_temp_c != null ||
          m.time_window != null,
      );
    }
    // Sync only when switching to a different rule object/id.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [editing?.id]);

  const sortedRules = useMemo(
    () => [...config.rules].sort((a, b) => b.priority - a.priority),
    [config.rules],
  );

  const traceMap = useMemo(() => {
    const m = new Map<
      string,
      NonNullable<typeof status.evaluation>["traces"][number]
    >();
    status.evaluation?.traces.forEach((tr) => m.set(tr.rule_id, tr));
    return m;
  }, [status.evaluation]);

  const saveRules = async (rules: PriorityRule[]) => {
    setRuleErr(null);
    try {
      await onSaveConfig({ ...config, rules });
    } catch (e) {
      setRuleErr(e instanceof Error ? e.message : String(e));
    }
  };

  const defaultGears = status.effective_gears?.length
    ? status.effective_gears
    : status.device.capabilities?.gears?.length
      ? status.device.capabilities.gears
      : [
          { gear: 1, label_zh: "低噪", label_en: "Quiet", rpm: 1200 },
          { gear: 2, label_zh: "平衡", label_en: "Balanced", rpm: 2134 },
          { gear: 3, label_zh: "强效", label_en: "High", rpm: 3067 },
          { gear: 4, label_zh: "超频", label_en: "Max", rpm: 3534 },
        ];

  const defaultOptions = useMemo(() => {
    const opts = [
      ...defaultGears.map((g) => ({
        value: `gear:${g.gear}`,
        label: t(
          lang,
          `${g.gear}档 ${g.label_zh} (${g.rpm} RPM)`,
          `Gear ${g.gear} ${g.label_en} (${g.rpm} RPM)`,
        ),
      })),
      ...config.curves.map((c) => ({
        value: `curve:${c.id}`,
        label: t(lang, `曲线：${c.name}`, `Curve: ${c.name}`),
      })),
      { value: "fixed", label: t(lang, "自定义定速 (RPM)", "Custom RPM") },
      { value: "off", label: t(lang, "停转 (Fan Off)", "Fan Off") },
    ];
    return opts;
  }, [defaultGears, config.curves, lang]);

  const encodeDefaultCooling = (c: CoolingAction | null | undefined): string => {
    if (!c || c.kind === "FanOff") return "off";
    if (c.kind === "Gear") return `gear:${c.value}`;
    if (c.kind === "Curve") return `curve:${c.value}`;
    if (c.kind === "FixedRpm") return "fixed";
    return "off";
  };

  const decodeDefaultCooling = (val: string, fallbackRpm: number): CoolingAction => {
    if (val.startsWith("gear:")) return { kind: "Gear", value: Number(val.slice(5)) || 2 };
    if (val.startsWith("curve:")) return { kind: "Curve", value: val.slice(6) };
    if (val === "fixed") return { kind: "FixedRpm", value: fallbackRpm };
    return { kind: "FanOff" };
  };

  const usingFallback =
    !status.evaluation?.manual_override_active && !status.evaluation?.winning_rule_id;
  const onAc = status.telemetry?.power.on_ac ?? true;
  const acFallbackActive = usingFallback && onAc;
  const batFallbackActive = usingFallback && !onAc;

  const nightRule = config.rules.find((r) => r.id === "preset-night-quiet");
  const nightTrace = traceMap.get("preset-night-quiet");
  const [nightCapInput, setNightCapInput] = useState(
    String(nightRule?.action.max_rpm_cap ?? 1600),
  );
  const [acFixedInput, setAcFixedInput] = useState(
    String(
      config.ac_default.cooling?.kind === "FixedRpm"
        ? config.ac_default.cooling.value
        : 2134,
    ),
  );
  const [batFixedInput, setBatFixedInput] = useState(
    String(
      config.battery_default.cooling?.kind === "FixedRpm"
        ? config.battery_default.cooling.value
        : 1200,
    ),
  );

  useEffect(() => {
    setNightCapInput(String(nightRule?.action.max_rpm_cap ?? 1600));
  }, [nightRule?.action.max_rpm_cap]);

  useEffect(() => {
    if (config.ac_default.cooling?.kind === "FixedRpm") {
      setAcFixedInput(String(config.ac_default.cooling.value));
    }
  }, [config.ac_default.cooling]);

  useEffect(() => {
    if (config.battery_default.cooling?.kind === "FixedRpm") {
      setBatFixedInput(String(config.battery_default.cooling.value));
    }
  }, [config.battery_default.cooling]);
  const nightTw = nightRule?.matchers.time_window ?? {
    start_hour: 23,
    start_minute: 0,
    end_hour: 7,
    end_minute: 0,
  };
  const fmtHHMM = (h: number, m: number) =>
    `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}`;
  const parseHHMM = (s: string, fallbackH: number, fallbackM: number): [number, number] => {
    const parts = s.split(":");
    if (parts.length !== 2) return [fallbackH, fallbackM];
    const h = Math.min(23, Math.max(0, Number(parts[0]) || 0));
    const m = Math.min(59, Math.max(0, Number(parts[1]) || 0));
    return [h, m];
  };
  const updateNightRule = async (patch: (r: PriorityRule) => PriorityRule) => {
    const base: PriorityRule = nightRule ?? {
      id: "preset-night-quiet",
      name: t(lang, "夜间静音上限约束", "Night Quiet Cap"),
      enabled: false,
      priority: 900,
      combine_mode: "OverlayConstraint",
      matchers: {
        process_names: [],
        path_globs: [],
        window_title_contains: [],
        scope: "Running",
        power: "Any",
        time_window: { start_hour: 23, start_minute: 0, end_hour: 7, end_minute: 0 },
        min_temp_c: null,
      },
      action: {
        cooling: null,
        max_rpm_cap: 1600,
        rgb_switch: false,
        rgb_effect: null,
        lcd_switch: null,
      },
      enter_delay_secs: 0,
      exit_hold_secs: 0,
    };
    const next = patch(base);
    const exists = config.rules.some((r) => r.id === "preset-night-quiet");
    const nextRules = exists
      ? config.rules.map((r) => (r.id === "preset-night-quiet" ? next : r))
      : [...config.rules, next];
    await saveRules(nextRules);
  };

  const handleToggle = async (ruleId: string) => {
    await saveRules(
      config.rules.map((r) => (r.id === ruleId ? { ...r, enabled: !r.enabled } : r)),
    );
  };

  const handleDelete = async (ruleId: string) => {
    await saveRules(config.rules.filter((r) => r.id !== ruleId));
  };

  const handleNudge = async (ruleId: string, delta: number) => {
    await saveRules(
      config.rules.map((r) =>
        r.id === ruleId ? { ...r, priority: Math.max(1, r.priority + delta) } : r,
      ),
    );
  };

  const handleSaveEditing = async () => {
    if (!editing) return;
    const minRpm = status.device.capabilities?.min_rpm ?? 600;
    const maxRpm = status.device.capabilities?.max_rpm ?? 4000;
    const clampInt = (v: number, lo: number, hi: number, fb: number) =>
      Math.round(Math.min(hi, Math.max(lo, Number.isFinite(v) ? v : fb)));

    const sanitized: PriorityRule = {
      ...editing,
      name: editing.name.trim() || t(lang, "新建场景规则", "New App Rule"),
      priority: clampInt(Number(editing.priority), 1, 9999, 600),
      enter_delay_secs: clampInt(Number(editing.enter_delay_secs), 0, 60, 0),
      exit_hold_secs: clampInt(Number(editing.exit_hold_secs), 0, 300, 0),
      matchers: {
        ...editing.matchers,
        process_names: procInputText
          .split(/[,\n]/)
          .map((s) => s.trim())
          .filter(Boolean),
        path_globs: globInputText
          .split(/[,\n]/)
          .map((s) => s.trim())
          .filter(Boolean),
        exclude_process_names: excludeInputText
          .split(/[,\n]/)
          .map((s) => s.trim())
          .filter(Boolean),
        window_title_contains: titleInputText
          .split(/[,\n]/)
          .map((s) => s.trim())
          .filter(Boolean),
        min_temp_c:
          editing.matchers.min_temp_c != null && Number.isFinite(editing.matchers.min_temp_c)
            ? Math.min(110, Math.max(20, editing.matchers.min_temp_c))
            : null,
      },
      action: {
        ...editing.action,
        max_rpm_cap:
          editing.action.max_rpm_cap != null && Number.isFinite(editing.action.max_rpm_cap)
            ? clampInt(editing.action.max_rpm_cap, Math.max(300, minRpm), Math.min(8000, Math.max(4000, maxRpm)), 1600)
            : null,
      },
    };
    const exists = config.rules.some((r) => r.id === sanitized.id);
    const next = exists
      ? config.rules.map((r) => (r.id === sanitized.id ? sanitized : r))
      : [...config.rules, sanitized];
    await saveRules(next);
    setEditing(null);
  };

  const refreshProcessList = async () => {
    setProcLoading(true);
    try {
      const list = await api.listProcesses();
      setProcs(list);
    } finally {
      setProcLoading(false);
    }
  };

  const openProcPicker = async (mode: "create" | "attach" = "create") => {
    setProcPickerMode(mode);
    setProcQuery("");
    setProcModalOpen(true);
    await refreshProcessList();
  };

  const openGameImport = async (mode: "create" | "attach" = "create") => {
    setGamePickerMode(mode);
    setGameModalOpen(true);
    const dirs = await api.getGameDirs();
    setGameDirs(dirs);
  };

  const toggleProcessInEditing = (name: string) => {
    setEditing((prev) => {
      if (!prev) return prev;
      const lower = name.toLowerCase();
      const exists = prev.matchers.process_names.some((n) => n.toLowerCase() === lower);
      const nextNames = exists
        ? prev.matchers.process_names.filter((n) => n.toLowerCase() !== lower)
        : [...prev.matchers.process_names, name];
      setProcInputText(nextNames.join(", "));
      return {
        ...prev,
        matchers: { ...prev.matchers, process_names: nextNames },
      };
    });
  };

  const removeProcessFromEditing = (name: string) => {
    setEditing((prev) => {
      if (!prev) return prev;
      const lower = name.toLowerCase();
      const nextNames = prev.matchers.process_names.filter((n) => n.toLowerCase() !== lower);
      setProcInputText(nextNames.join(", "));
      return {
        ...prev,
        matchers: { ...prev.matchers, process_names: nextNames },
      };
    });
  };

  const toggleGlobInEditing = (dir: string) => {
    setEditing((prev) => {
      if (!prev) return prev;
      const lower = dir.toLowerCase();
      const exists = prev.matchers.path_globs.some((g) => g.toLowerCase() === lower);
      const nextGlobs = exists
        ? prev.matchers.path_globs.filter((g) => g.toLowerCase() !== lower)
        : [...prev.matchers.path_globs, dir];
      setGlobInputText(nextGlobs.join(", "));
      return {
        ...prev,
        matchers: { ...prev.matchers, path_globs: nextGlobs },
      };
    });
  };

  const runSimulation = async () => {
    setRuleErr(null);
    const clampInt = (v: number, lo: number, hi: number) =>
      Math.round(Math.min(hi, Math.max(lo, Number.isFinite(v) ? v : lo)));
    const payload: SimulationInput = {
      ...sim,
      hour: clampInt(Number(sim.hour), 0, 23),
      minute: clampInt(Number(sim.minute), 0, 59),
      process_names: simProcText
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean),
      exe_paths: simPathText
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean),
    };
    try {
      const res = await api.simulateRules(payload);
      setSimResult(res);
    } catch (e) {
      setRuleErr(e instanceof Error ? e.message : String(e));
    }
  };

  const handleBrowseExeFiles = async () => {
    if (!editing) return;
    try {
      const picked = await api.pickExecutableFiles();
      if (!picked.length) return;
      const existing = new Set(editing.matchers.process_names.map((n) => n.toLowerCase()));
      const merged = [...editing.matchers.process_names];
      for (const name of picked) {
        if (!existing.has(name.toLowerCase())) {
          existing.add(name.toLowerCase());
          merged.push(name);
        }
      }
      setEditing({
        ...editing,
        matchers: { ...editing.matchers, process_names: merged },
      });
      setProcInputText(merged.join(", "));
    } catch {
      // ignore cancelled/unavailable dialog
    }
  };

  const handleBrowseGameFolder = async () => {
    if (!editing) return;
    try {
      const glob = await api.pickGameFolder();
      if (!glob) return;
      const existing = new Set(editing.matchers.path_globs.map((g) => g.toLowerCase()));
      const merged = existing.has(glob.toLowerCase())
        ? editing.matchers.path_globs
        : [...editing.matchers.path_globs, glob];
      setEditing({
        ...editing,
        matchers: { ...editing.matchers, path_globs: merged },
      });
      setGlobInputText(merged.join(", "));
    } catch {
      // ignore cancelled/unavailable dialog
    }
  };

  const filteredProcs = useMemo(() => {
    const q = procQuery.trim().toLowerCase();
    const unique = new Map<string, RunningProcess>();
    for (const p of procs) {
      if (!p.name) continue;
      const key = p.name.toLowerCase();
      if (!unique.has(key) || p.is_foreground) unique.set(key, p);
    }
    return [...unique.values()].filter(
      (p) =>
        !q ||
        p.name.toLowerCase().includes(q) ||
        p.exe_path.toLowerCase().includes(q) ||
        p.window_title.toLowerCase().includes(q),
    );
  }, [procs, procQuery]);

  return (
    <div className="space-y-4">
      {/* Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-[12px] sb-text-2">
          {t(
            lang,
            "按优先级从高到低仲裁，支持独占覆盖、叠加转速上限、进出防抖与余热保持。",
            "Higher priority wins. Supports exclusive overrides, overlay RPM caps, delays, and cooldown hold.",
          )}
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <button onClick={() => openProcPicker("create")} className="sb-btn-secondary">
            <Search className="w-3.5 h-3.5" />
            {t(lang, "抓取运行程序", "Pick Process")}
          </button>
          <button onClick={() => openGameImport("create")} className="sb-btn-secondary">
            <FolderPlus className="w-3.5 h-3.5" />
            {t(lang, "导入游戏库", "Import Games")}
          </button>
          <button
            onClick={() => {
              setImportJsonText("");
              setImportErr(null);
              setImportModalOpen(true);
            }}
            className="sb-btn-secondary"
          >
            <Upload className="w-3.5 h-3.5" />
            {t(lang, "导入规则", "Import Rule")}
          </button>
          <button onClick={() => setEditing(makeEmptyRule(600, lang))} className="sb-btn-primary">
            <Plus className="w-3.5 h-3.5" />
            {t(lang, "新建规则", "New Rule")}
          </button>
        </div>
      </div>

      {ruleErr && (
        <div
          role="alert"
          className="rounded-xl px-4 py-2.5 flex items-center justify-between gap-3 text-[12px]"
          style={{
            backgroundColor: "var(--sb-danger-soft)",
            border: "1px solid var(--sb-danger-border)",
            color: "var(--sb-danger)",
          }}
        >
          <span className="min-w-0 truncate">{ruleErr}</span>
          <button
            type="button"
            onClick={() => setRuleErr(null)}
            className="w-5 h-5 rounded inline-flex items-center justify-center shrink-0 hover:opacity-80 cursor-pointer"
            aria-label={t(lang, "关闭错误提示", "Dismiss error")}
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {/* Bento Policy Header: Global Default + Night Quiet */}
      <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
        {/* Global Default Policy (AC / Battery) */}
        <section className="xl:col-span-6 sb-surface p-4 space-y-3.5">
          <div className="flex items-start gap-2.5">
            <span
              className="sb-icon-badge mt-0.5"
              style={{
                color: "var(--sb-accent)",
                backgroundColor: "var(--sb-accent-soft)",
                borderColor: "var(--sb-accent-border)",
              }}
            >
              <Zap className="w-3.5 h-3.5" />
            </span>
            <div className="space-y-0.5 min-w-0">
              <h2 className="text-[13.5px] font-semibold">
                {t(lang, "全局默认策略（无规则命中时生效）", "Global Default Policy (Fallback)")}
              </h2>
              <p className="text-[11.5px] sb-muted leading-snug">
                {t(
                  lang,
                  "想平时稳在 2 档、游戏才上 3 档：将插电默认设为「2档 平衡」，再把游戏规则改为「进程运行中 + 3档」即可避免 2/3 档来回跳动。",
                  "To stay at Gear 2 during normal use and only ramp to Gear 3 for games, set AC default to Gear 2 and bind a Running game rule to Gear 3.",
                )}
              </p>
            </div>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            {(
              [
                {
                  key: "ac_default" as const,
                  title: t(lang, "插电默认 (AC)", "AC Default"),
                  active: acFallbackActive,
                  action: config.ac_default,
                  isAc: true,
                },
                {
                  key: "battery_default" as const,
                  title: t(lang, "电池默认 (Battery)", "Battery Default"),
                  active: batFallbackActive,
                  action: config.battery_default,
                  isAc: false,
                },
              ] as const
            ).map((item) => {
              const selectedVal = encodeDefaultCooling(item.action.cooling);
              const isFixed = item.action.cooling?.kind === "FixedRpm";
              const currentRpm = isFixed
                ? (item.action.cooling as { kind: "FixedRpm"; value: number }).value
                : 2134;
              return (
                <div
                  key={item.key}
                  className="sb-inset p-3 space-y-2"
                  style={
                    item.active
                      ? {
                          backgroundColor: "var(--sb-accent-soft)",
                          border: "1px solid var(--sb-accent-border)",
                        }
                      : undefined
                  }
                >
                  <div className="flex items-center justify-between gap-2 text-[11.5px]">
                    <span className="font-semibold inline-flex items-center gap-1.5">
                      {item.isAc ? (
                        <Zap className="w-3 h-3" style={{ color: item.active ? "var(--sb-accent)" : "var(--sb-muted)" }} />
                      ) : (
                        <BatteryMedium className="w-3 h-3" style={{ color: item.active ? "var(--sb-accent)" : "var(--sb-muted)" }} />
                      )}
                      {item.title}
                    </span>
                    {item.active && (
                      <span
                        className="text-[10px] font-semibold px-1.5 h-5 inline-flex items-center rounded-md"
                        style={{
                          backgroundColor: "var(--sb-panel)",
                          color: "var(--sb-accent)",
                          border: "1px solid var(--sb-accent-border)",
                        }}
                      >
                        {t(lang, "生效中", "Active")}
                      </span>
                    )}
                  </div>
                  <div className="flex items-center gap-2">
                    <div className="flex-1 min-w-0">
                      <SelectField
                        ariaLabel={item.title}
                        value={selectedVal}
                        options={defaultOptions}
                        onChange={async (val) => {
                          const nextCooling = decodeDefaultCooling(val, currentRpm);
                          await onSaveConfig({
                            ...config,
                            [item.key]: {
                              ...item.action,
                              cooling: nextCooling,
                            },
                          });
                        }}
                      />
                    </div>
                    {isFixed && (
                      <div className="flex items-center gap-1 shrink-0">
                        <input
                          type="number"
                          min={status.device.capabilities?.min_rpm ?? 800}
                          max={status.device.capabilities?.max_rpm ?? 4000}
                          step={50}
                          value={item.key === "ac_default" ? acFixedInput : batFixedInput}
                          onChange={(e) => {
                            if (item.key === "ac_default") setAcFixedInput(e.target.value);
                            else setBatFixedInput(e.target.value);
                          }}
                          onBlur={async () => {
                            const raw = item.key === "ac_default" ? acFixedInput : batFixedInput;
                            const v = Math.max(0, Math.min(5000, Number(raw) || currentRpm));
                            if (item.key === "ac_default") setAcFixedInput(String(v));
                            else setBatFixedInput(String(v));
                            await onSaveConfig({
                              ...config,
                              [item.key]: {
                                ...item.action,
                                cooling: { kind: "FixedRpm", value: v },
                              },
                            });
                          }}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                          }}
                          className="sb-input sb-mono !w-[76px] !h-9 text-right"
                        />
                      </div>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </section>

        {/* Night Quiet Schedule Quick Card */}
        <section className="xl:col-span-6 sb-surface p-4 space-y-3.5">
          <div className="flex flex-wrap items-start justify-between gap-2.5">
            <div className="flex items-start gap-2.5 min-w-0">
              <span
                className="sb-icon-badge mt-0.5"
                style={{
                  color: nightTrace?.applied_as_overlay ? "var(--sb-warn)" : "var(--sb-text-2)",
                  backgroundColor: nightTrace?.applied_as_overlay
                    ? "var(--sb-warn-soft)"
                    : "var(--sb-panel-2)",
                  borderColor: nightTrace?.applied_as_overlay
                    ? "var(--sb-warn-border)"
                    : "var(--sb-border)",
                }}
              >
                <Moon className="w-3.5 h-3.5" />
              </span>
              <div className="space-y-0.5 min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <h2 className="text-[13.5px] font-semibold">
                    {t(lang, "夜间静音定时（叠加限速）", "Night Quiet Schedule")}
                  </h2>
                  {nightTrace?.applied_as_overlay && (
                    <span
                      className="text-[10px] font-semibold px-1.5 h-5 inline-flex items-center rounded-md"
                      style={{
                        backgroundColor: "var(--sb-warn-soft)",
                        color: "var(--sb-warn)",
                        border: "1px solid var(--sb-warn-border)",
                      }}
                    >
                      {t(lang, "限速生效", "Cap Active")}
                    </span>
                  )}
                </div>
                <p className="text-[11.5px] sb-muted leading-snug">
                  {t(
                    lang,
                    "到达指定时间段（支持跨午夜）后自动限制最高转速并可选关闭灯效。",
                    "Caps maximum RPM and optionally turns off RGB during quiet hours.",
                  )}
                </p>
              </div>
            </div>
            <div className="flex items-center gap-2 shrink-0">
              <span className="text-[11px] sb-muted">
                {nightRule?.enabled ? t(lang, "已开启", "On") : t(lang, "已关闭", "Off")}
              </span>
              <Switch
                checked={nightRule?.enabled ?? false}
                label={t(lang, "夜间静音定时开关", "Toggle night quiet schedule")}
                onChange={(checked) => void updateNightRule((r) => ({ ...r, enabled: checked }))}
              />
            </div>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5 text-[12px]">
            <div className="sb-inset p-3 space-y-1.5">
              <span className="text-[11px] sb-text-2 block">
                {t(lang, "时间段（跨午夜自动识别）", "Quiet Hours")}
              </span>
              <div className="flex items-center gap-1.5 sb-mono">
                <input
                  type="time"
                  value={fmtHHMM(nightTw.start_hour, nightTw.start_minute)}
                  onChange={(e) => {
                    const [sh, sm] = parseHHMM(e.target.value, nightTw.start_hour, nightTw.start_minute);
                    void updateNightRule((r) => ({
                      ...r,
                      matchers: {
                        ...r.matchers,
                        time_window: { ...nightTw, start_hour: sh, start_minute: sm },
                      },
                    }));
                  }}
                  className="sb-input !h-8 flex-1 min-w-0 !text-[12px]"
                />
                <span className="sb-muted">–</span>
                <input
                  type="time"
                  value={fmtHHMM(nightTw.end_hour, nightTw.end_minute)}
                  onChange={(e) => {
                    const [eh, em] = parseHHMM(e.target.value, nightTw.end_hour, nightTw.end_minute);
                    void updateNightRule((r) => ({
                      ...r,
                      matchers: {
                        ...r.matchers,
                        time_window: { ...nightTw, end_hour: eh, end_minute: em },
                      },
                    }));
                  }}
                  className="sb-input !h-8 flex-1 min-w-0 !text-[12px]"
                />
              </div>
            </div>

            <div className="sb-inset p-3 space-y-1.5">
              <div className="flex items-center justify-between">
                <span className="text-[11px] sb-text-2">
                  {t(lang, "最高转速上限", "Max RPM Cap")}
                </span>
                <div className="flex items-center gap-1">
                  {[1200, 1600, 2200].map((preset) => (
                    <button
                      key={preset}
                      type="button"
                      onClick={() =>
                        void updateNightRule((r) => ({
                          ...r,
                          action: { ...r.action, max_rpm_cap: preset },
                        }))
                      }
                      className="sb-mono text-[10px] px-1.5 h-5 rounded cursor-pointer transition-colors"
                      style={
                        nightRule?.action.max_rpm_cap === preset
                          ? {
                              backgroundColor: "var(--sb-accent-soft)",
                              color: "var(--sb-accent)",
                              border: "1px solid var(--sb-accent-border)",
                            }
                          : {
                              backgroundColor: "var(--sb-panel)",
                              color: "var(--sb-muted)",
                              border: "1px solid var(--sb-border)",
                            }
                      }
                    >
                      {preset}
                    </button>
                  ))}
                </div>
              </div>
              <div className="flex items-center gap-1.5">
                <input
                  type="number"
                  min={600}
                  max={4000}
                  step={50}
                  value={nightCapInput}
                  onChange={(e) => setNightCapInput(e.target.value)}
                  onBlur={() => {
                    const val = Math.min(4000, Math.max(600, Number(nightCapInput) || 1600));
                    setNightCapInput(String(val));
                    void updateNightRule((r) => ({
                      ...r,
                      action: { ...r.action, max_rpm_cap: val },
                    }));
                  }}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                  }}
                  className="sb-input sb-mono !h-8 flex-1 text-right !text-[12px]"
                />
                <span className="text-[11px] sb-muted">RPM</span>
              </div>
            </div>
          </div>

          <div
            className="sb-inset px-3 py-2 flex items-center justify-between gap-2 cursor-pointer"
            onClick={() =>
              void updateNightRule((r) => ({
                ...r,
                action: {
                  ...r.action,
                  rgb_switch: r.action.rgb_switch === false ? null : false,
                },
              }))
            }
          >
            <div className="min-w-0">
              <span className="text-[12px] font-medium">
                {t(lang, "夜间自动关闭 RGB 灯效", "Auto turn off RGB at night")}
              </span>
              <span className="text-[10.5px] sb-muted ml-2 hidden sm:inline">
                {t(lang, "退出时段后自动恢复", "Restores afterwards")}
              </span>
            </div>
            <div onClick={(e) => e.stopPropagation()} className="flex items-center shrink-0">
              <Switch
                checked={nightRule?.action.rgb_switch === false}
                label={t(lang, "夜间自动关闭灯效", "Turn off RGB at night")}
                onChange={(checked) =>
                  void updateNightRule((r) => ({
                    ...r,
                    action: { ...r.action, rgb_switch: checked ? false : null },
                  }))
                }
              />
            </div>
          </div>
        </section>
      </div>

      {/* Priority Rule Table */}
      <section className="sb-surface overflow-hidden">
        <div
          className="px-4 h-10 grid grid-cols-[76px_1fr_170px_138px] gap-3 items-center sb-eyebrow"
          style={{
            backgroundColor: "var(--sb-panel-2)",
            borderBottom: "1px solid var(--sb-border)",
          }}
        >
          <span>{t(lang, "优先级", "Priority")}</span>
          <span>{t(lang, "规则与匹配条件", "Rule & Matchers")}</span>
          <span className="hidden md:block">{t(lang, "目标动作", "Action")}</span>
          <span className="text-right">{t(lang, "操作", "Controls")}</span>
        </div>

        {sortedRules.length === 0 ? (
          <div className="px-6 py-10 text-center space-y-2">
            <p className="text-[13px] font-medium">
              {t(lang, "尚未配置程序规则", "No process rules configured")}
            </p>
            <p className="text-[12px] sb-muted">
              {t(
                lang,
                "点击「新建规则」或「抓取运行程序」为特定应用或游戏绑定散热档位。",
                "Create a rule or pick a running app to bind automatic fan profiles.",
              )}
            </p>
          </div>
        ) : (
          <div className="divide-y divide-[var(--sb-border)]">
            {sortedRules.map((rule) => {
              const tr = traceMap.get(rule.id);
              const isWinner = tr?.selected_as_winner ?? false;
              const isOverlay = tr?.applied_as_overlay ?? false;
              return (
                <div
                  key={rule.id}
                  className="relative px-4 py-3.5 grid grid-cols-1 md:grid-cols-[76px_1fr_170px_138px] gap-3 items-center transition-colors hover:bg-[var(--sb-panel-2)]"
                  style={{
                    backgroundColor: isWinner
                      ? "var(--sb-accent-soft)"
                      : isOverlay
                        ? "var(--sb-warn-soft)"
                        : undefined,
                  }}
                >
                  {(isWinner || isOverlay) && (
                    <span
                      className="absolute left-0 top-0 bottom-0 w-[3px]"
                      style={{
                        backgroundColor: isWinner ? "var(--sb-accent)" : "var(--sb-warn)",
                      }}
                    />
                  )}
                  {/* Priority column */}
                  <div className="flex md:flex-col items-center md:items-start gap-1">
                    <div className="inline-flex items-center gap-1.5">
                      <span
                        className="sb-mono text-[11.5px] font-semibold px-1.5 h-6 inline-flex items-center rounded-md"
                        style={{
                          backgroundColor: "var(--sb-panel-2)",
                          border: "1px solid var(--sb-border-strong)",
                        }}
                      >
                        P{rule.priority}
                      </span>
                      <div className="flex flex-col leading-none gap-0.5">
                        <button
                          type="button"
                          onClick={() => handleNudge(rule.id, 50)}
                          className="sb-muted hover:text-[var(--sb-text)] cursor-pointer transition-colors"
                          title="+50"
                          aria-label={t(lang, `提高 ${rule.name} 优先级`, `Increase ${rule.name} priority`)}
                        >
                          <ArrowUp className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          onClick={() => handleNudge(rule.id, -50)}
                          className="sb-muted hover:text-[var(--sb-text)] cursor-pointer transition-colors"
                          title="-50"
                          aria-label={t(lang, `降低 ${rule.name} 优先级`, `Decrease ${rule.name} priority`)}
                        >
                          <ArrowDown className="w-3 h-3" />
                        </button>
                      </div>
                    </div>
                  </div>

                  {/* Rule info + matchers */}
                  <div className="min-w-0 space-y-1.5">
                    <div className="flex flex-wrap items-center gap-2">
                      {isWinner && (
                        <span
                          className="w-1.5 h-1.5 rounded-full shrink-0"
                          style={{ backgroundColor: "var(--sb-accent)" }}
                        />
                      )}
                      <span
                        className="text-[13px] font-medium truncate"
                        style={{ opacity: rule.enabled ? 1 : 0.55 }}
                      >
                        {rule.name}
                      </span>
                      <StatusPill
                        status={tr?.status ?? (rule.enabled ? "NotMatched" : "Disabled")}
                        timer={tr?.remaining_timer_secs ?? null}
                        lang={lang}
                      />
                      <span
                        className="text-[10px] px-1.5 h-5 inline-flex items-center rounded"
                        style={{
                          backgroundColor: "var(--sb-panel-2)",
                          color:
                            rule.combine_mode === "OverlayConstraint"
                              ? "var(--sb-warn)"
                              : "var(--sb-muted)",
                          border: "1px solid var(--sb-border)",
                        }}
                      >
                        {rule.combine_mode === "OverlayConstraint"
                          ? t(lang, "叠加限速", "Overlay Cap")
                          : t(lang, "独占", "Exclusive")}
                      </span>
                    </div>

                    <div className="flex flex-wrap gap-1.5 text-[11px]">
                      {rule.matchers.process_names.map((p) => (
                        <span
                          key={p}
                          className="sb-mono px-1.5 py-0.5 rounded sb-text-2"
                          style={{
                            backgroundColor: "var(--sb-panel-2)",
                            border: "1px solid var(--sb-border)",
                          }}
                        >
                          {p}
                        </span>
                      ))}
                      {rule.matchers.path_globs.map((g) => (
                        <span
                          key={g}
                          className="sb-mono px-1.5 py-0.5 rounded sb-text-2 truncate max-w-[260px]"
                          style={{
                            backgroundColor: "var(--sb-panel-2)",
                            border: "1px solid var(--sb-border)",
                          }}
                        >
                          {g}
                        </span>
                      ))}
                      {rule.matchers.scope === "Fullscreen" && (
                        <span className="px-1.5 py-0.5 rounded sb-muted">
                          {t(lang, "全屏独占", "Fullscreen")}
                        </span>
                      )}
                      {rule.matchers.scope === "Foreground" && (
                        <span className="px-1.5 py-0.5 rounded sb-muted">
                          {t(lang, "仅前台", "Foreground")}
                        </span>
                      )}
                      {rule.matchers.power === "AcOnly" && (
                        <span className="px-1.5 py-0.5 rounded sb-muted">
                          {t(lang, "仅插电", "AC Only")}
                        </span>
                      )}
                      {rule.matchers.power === "BatteryOnly" && (
                        <span className="px-1.5 py-0.5 rounded sb-muted">
                          {t(lang, "仅电池", "Battery Only")}
                        </span>
                      )}
                      {rule.matchers.time_window && (
                        <span className="sb-mono px-1.5 py-0.5 rounded sb-muted">
                          {String(rule.matchers.time_window.start_hour).padStart(2, "0")}:
                          {String(rule.matchers.time_window.start_minute).padStart(2, "0")}–
                          {String(rule.matchers.time_window.end_hour).padStart(2, "0")}:
                          {String(rule.matchers.time_window.end_minute).padStart(2, "0")}
                        </span>
                      )}
                      {rule.matchers.min_temp_c != null && (
                        <span className="sb-mono px-1.5 py-0.5 rounded sb-muted">
                          ≥ {rule.matchers.min_temp_c}°C
                        </span>
                      )}
                      {(rule.matchers.exclude_process_names?.length ?? 0) > 0 && (
                        <span
                          className="sb-mono px-1.5 py-0.5 rounded"
                          style={{
                            backgroundColor: "var(--sb-panel-2)",
                            color: "var(--sb-muted)",
                            border: "1px solid var(--sb-border)",
                          }}
                        >
                          -{rule.matchers.exclude_process_names!.join(", ")}
                        </span>
                      )}
                      {(rule.matchers.window_title_contains?.length ?? 0) > 0 && (
                        <span
                          className="px-1.5 py-0.5 rounded"
                          style={{
                            backgroundColor: "var(--sb-panel-2)",
                            color: "var(--sb-muted)",
                            border: "1px solid var(--sb-border)",
                          }}
                        >
                          {t(lang, "标题", "Title")}: {rule.matchers.window_title_contains.join(", ")}
                        </span>
                      )}
                      <span className="sb-mono px-1.5 py-0.5 rounded sb-muted">
                        +{rule.enter_delay_secs}s / {rule.exit_hold_secs}s
                      </span>
                    </div>
                  </div>

                  {/* Action column */}
                  <div className="sb-mono text-[12px] flex flex-col gap-1">
                    <span style={{ color: "var(--sb-text)" }}>
                      {formatCoolingAction(rule.action.cooling, lang, config.curves, defaultGears)}
                    </span>
                    {rule.action.max_rpm_cap != null && (
                      <span className="text-[11px]" style={{ color: "var(--sb-warn)" }}>
                        ≤ {rule.action.max_rpm_cap} RPM
                      </span>
                    )}
                    <RgbBadge
                      sw={rule.action.rgb_switch}
                      eff={rule.action.rgb_effect}
                      lang={lang}
                    />
                  </div>

                  {/* Controls */}
                  <div className="flex items-center justify-end gap-1.5">
                    <div className="mr-1 flex items-center">
                      <Switch
                        checked={rule.enabled}
                        onChange={() => handleToggle(rule.id)}
                        label={t(lang, "切换规则启用状态", "Toggle rule")}
                      />
                    </div>
                    <button
                      type="button"
                      onClick={() => setShareRule(rule)}
                      className="w-7 h-7 rounded-md inline-flex items-center justify-center sb-text-2 cursor-pointer hover:bg-[var(--sb-panel-2)] hover:text-[var(--sb-text)] transition-colors"
                      title={t(lang, "分享/导出规则 JSON", "Share Rule JSON")}
                      aria-label={t(lang, `分享规则 ${rule.name}`, `Share rule ${rule.name}`)}
                    >
                      <Share2 className="w-3.5 h-3.5" />
                    </button>
                    <button
                      type="button"
                      onClick={() => setEditing(JSON.parse(JSON.stringify(rule)))}
                      className="w-7 h-7 rounded-md inline-flex items-center justify-center sb-text-2 cursor-pointer hover:bg-[var(--sb-panel-2)] hover:text-[var(--sb-text)] transition-colors"
                      title={t(lang, "编辑", "Edit")}
                      aria-label={t(lang, `编辑规则 ${rule.name}`, `Edit rule ${rule.name}`)}
                    >
                      <Pencil className="w-3.5 h-3.5" />
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        if (confirmDeleteId !== rule.id) {
                          setConfirmDeleteId(rule.id);
                          return;
                        }
                        setConfirmDeleteId(null);
                        void handleDelete(rule.id);
                      }}
                      className={`h-7 rounded-md inline-flex items-center justify-center cursor-pointer transition-colors ${
                        confirmDeleteId === rule.id
                          ? "px-2 text-[11px] font-semibold"
                          : "w-7 hover:bg-[var(--sb-danger-soft)]"
                      }`}
                      style={{
                        color: "var(--sb-danger)",
                        backgroundColor:
                          confirmDeleteId === rule.id ? "var(--sb-danger-soft)" : undefined,
                        border:
                          confirmDeleteId === rule.id
                            ? "1px solid var(--sb-danger-border)"
                            : undefined,
                      }}
                      title={
                        confirmDeleteId === rule.id
                          ? t(lang, "再次点击确认删除规则", "Click again to confirm deletion")
                          : t(lang, "删除", "Delete")
                      }
                      aria-label={t(lang, `删除规则 ${rule.name}`, `Delete rule ${rule.name}`)}
                    >
                      {confirmDeleteId === rule.id ? (
                        t(lang, "确认?", "Sure?")
                      ) : (
                        <Trash2 className="w-3.5 h-3.5" />
                      )}
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Diagnostics & Dry-Run Tabbed Panel */}
      <section className="sb-surface overflow-hidden">
        <div
          className="px-4 h-10 flex items-center justify-between gap-4"
          style={{ borderBottom: "1px solid var(--sb-border)" }}
        >
          <div className="flex items-center gap-1">
            {(
              [
                ["live", t(lang, "实时仲裁", "Live Arbitration")],
                ["history", t(lang, "切换记录", "History")],
                ["simulate", t(lang, "模拟测试", "Dry-Run")],
              ] as const
            ).map(([id, label]) => {
              const active = diagTab === id;
              return (
                <button
                  key={id}
                  onClick={() => setDiagTab(id)}
                  className="h-7 px-3 rounded text-[12px] font-medium transition-colors cursor-pointer"
                  style={
                    active
                      ? {
                          backgroundColor: "var(--sb-panel-2)",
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
          <span className="sb-mono text-[11px] sb-text-2">
            {t(lang, "目标", "Target")}{" "}
            {status.target_rpm != null ? `${status.target_rpm} RPM` : "--"}
          </span>
        </div>

        <div className="p-4">
          {diagTab === "live" ? (
            <div className="space-y-3">
              <div className="sb-inset p-3 flex flex-wrap items-center justify-between gap-2 text-[12px]">
                <span className="font-medium">
                  {status.evaluation?.summary ?? "--"}
                </span>
                <div className="flex flex-wrap items-center gap-2">
                  <RgbBadge
                    sw={status.evaluation?.resolved_action.rgb_switch}
                    eff={status.evaluation?.resolved_action.rgb_effect}
                    lang={lang}
                  />
                  <span className="sb-mono sb-text-2">
                    {formatCoolingAction(
                      status.evaluation?.resolved_action.cooling,
                      lang,
                      config.curves,
                      defaultGears,
                    )}
                    {status.evaluation?.resolved_action.max_rpm_cap != null
                      ? ` · ≤ ${status.evaluation.resolved_action.max_rpm_cap} RPM`
                      : ""}
                  </span>
                </div>
              </div>
              <div className="divide-y divide-[var(--sb-border)] max-h-52 overflow-y-auto">
                {status.evaluation?.traces.map((tr) => (
                  <div
                    key={tr.rule_id}
                    className="py-2 flex items-center justify-between gap-3 text-[12px]"
                  >
                    <div className="min-w-0 truncate">
                      <span className="sb-mono sb-muted mr-2">P{tr.priority}</span>
                      <span className="font-medium mr-2">{tr.rule_name}</span>
                      <span className="sb-muted">{tr.detail}</span>
                    </div>
                    <span
                      className="text-[11px] font-medium shrink-0"
                      style={{
                        color: tr.selected_as_winner
                          ? "var(--sb-accent)"
                          : tr.applied_as_overlay
                            ? "var(--sb-warn)"
                            : "var(--sb-muted)",
                      }}
                    >
                      {formatRuleTraceStatus(tr, lang)}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          ) : diagTab === "history" ? (
            <div className="divide-y divide-[var(--sb-border)] max-h-52 overflow-y-auto text-[12px]">
              {status.history.length === 0 ? (
                <div className="py-6 text-center sb-muted">
                  {t(lang, "暂无状态切换记录", "No rule transitions recorded yet")}
                </div>
              ) : (
                status.history.slice(0, 20).map((h, i) => (
                  <div
                    key={i}
                    className="py-2 flex items-center justify-between gap-3"
                  >
                    <span className="truncate">{h.reason}</span>
                    <span className="sb-mono text-[11px] sb-muted shrink-0">
                      {new Date(h.timestamp_ms).toLocaleTimeString()}
                    </span>
                  </div>
                ))
              )}
            </div>
          ) : (
            <div className="space-y-3">
              <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3 text-[12px]">
                <label className="space-y-1">
                  <span className="text-[11px] sb-text-2 block">
                    {t(lang, "模拟进程名", "Processes")}
                  </span>
                  <input
                    value={simProcText}
                    onChange={(e) => setSimProcText(e.target.value)}
                    className="sb-input sb-mono"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-[11px] sb-text-2 block">
                    {t(lang, "模拟文件路径", "Executable Path")}
                  </span>
                  <input
                    value={simPathText}
                    onChange={(e) => setSimPathText(e.target.value)}
                    className="sb-input sb-mono"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-[11px] sb-text-2 block">
                    {t(lang, "模拟窗口标题 (可空)", "Window Title (optional)")}
                  </span>
                  <input
                    value={sim.window_title}
                    onChange={(e) => setSim({ ...sim, window_title: e.target.value })}
                    placeholder={t(lang, "留空表示无窗口标题", "Empty for none")}
                    className="sb-input"
                  />
                </label>
                <div className="grid grid-cols-2 gap-2">
                  <label className="space-y-1">
                    <span className="text-[11px] sb-text-2 block">
                      {t(lang, "小时 (0–23)", "Hour")}
                    </span>
                    <input
                      type="number"
                      min={0}
                      max={23}
                      step={1}
                      value={sim.hour}
                      onChange={(e) => setSim({ ...sim, hour: Number(e.target.value) })}
                      className="sb-input sb-mono"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] sb-text-2 block">
                      {t(lang, "分钟 (0–59)", "Minute")}
                    </span>
                    <input
                      type="number"
                      min={0}
                      max={59}
                      step={1}
                      value={sim.minute}
                      onChange={(e) => setSim({ ...sim, minute: Number(e.target.value) })}
                      className="sb-input sb-mono"
                    />
                  </label>
                </div>
                <label className="space-y-1">
                  <span className="text-[11px] sb-text-2 block">
                    {t(lang, "CPU 温度 (°C)", "CPU Temp (°C)")}
                  </span>
                  <input
                    type="number"
                    min={20}
                    max={110}
                    value={sim.cpu_temp_c ?? ""}
                    onChange={(e) =>
                      setSim({
                        ...sim,
                        cpu_temp_c: e.target.value === "" ? null : Number(e.target.value),
                      })
                    }
                    placeholder="--"
                    className="sb-input sb-mono"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-[11px] sb-text-2 block">
                    {t(lang, "GPU 温度 (°C)", "GPU Temp (°C)")}
                  </span>
                  <input
                    type="number"
                    min={20}
                    max={110}
                    value={sim.gpu_temp_c ?? ""}
                    onChange={(e) =>
                      setSim({
                        ...sim,
                        gpu_temp_c: e.target.value === "" ? null : Number(e.target.value),
                      })
                    }
                    placeholder="--"
                    className="sb-input sb-mono"
                  />
                </label>
              </div>
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-5 text-[12px] sb-text-2">
                  <div className="inline-flex items-center gap-2">
                    <Switch
                      checked={sim.is_fullscreen}
                      onChange={(checked) => setSim({ ...sim, is_fullscreen: checked })}
                      label={t(lang, "全屏状态", "Fullscreen")}
                    />
                    <span>{t(lang, "全屏状态", "Fullscreen")}</span>
                  </div>
                  <div className="inline-flex items-center gap-2">
                    <Switch
                      checked={sim.on_ac}
                      onChange={(checked) => setSim({ ...sim, on_ac: checked })}
                      label={t(lang, "插电 (AC)", "AC Power")}
                    />
                    <span>{t(lang, "插电 (AC)", "AC Power")}</span>
                  </div>
                </div>
                <button onClick={runSimulation} className="sb-btn-primary">
                  <Play className="w-3.5 h-3.5" />
                  {t(lang, "运行模拟", "Run Dry-Run")}
                </button>
              </div>

              {simResult && (
                <div
                  className="rounded-md p-3 space-y-2 text-[12px]"
                  style={{
                    backgroundColor: "var(--sb-panel-2)",
                    border: "1px solid var(--sb-border-strong)",
                  }}
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="font-medium" style={{ color: "var(--sb-accent)" }}>
                      {simResult.summary}
                    </span>
                    <div className="flex flex-wrap items-center gap-2">
                      <RgbBadge
                        sw={simResult.resolved_action.rgb_switch}
                        eff={simResult.resolved_action.rgb_effect}
                        lang={lang}
                      />
                      <span className="sb-mono">
                        {formatCoolingAction(
                          simResult.resolved_action.cooling,
                          lang,
                          config.curves,
                          defaultGears,
                        )}
                        {simResult.resolved_action.max_rpm_cap != null
                          ? ` · ≤ ${simResult.resolved_action.max_rpm_cap} RPM`
                          : ""}
                      </span>
                    </div>
                  </div>
                  <div className="divide-y divide-[var(--sb-border)]">
                    {simResult.traces.map((tr) => (
                      <div key={tr.rule_id} className="py-1.5 flex justify-between gap-2 text-[11px]">
                        <span className="truncate">
                          <span className="sb-mono sb-muted mr-1.5">P{tr.priority}</span>
                          <span className="font-medium mr-1.5">{tr.rule_name}</span>
                          <span className="sb-muted">{tr.detail}</span>
                        </span>
                        <span
                          className="font-medium shrink-0"
                          style={{
                            color: tr.selected_as_winner
                              ? "var(--sb-accent)"
                              : tr.applied_as_overlay
                                ? "var(--sb-warn)"
                                : "var(--sb-muted)",
                          }}
                        >
                          {formatRuleTraceStatus(tr, lang)}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}
        </div>
      </section>

      {/* Rule Editor Modal */}
      <Modal
        open={editing !== null}
        onClose={() => setEditing(null)}
        title={t(lang, "编辑优先级规则", "Edit Rule")}
        maxWidthClass="max-w-2xl"
        closeLabel={t(lang, "关闭", "Close")}
      >
        {editing && (
          <div className="space-y-4">

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 text-[12px]">
              <label className="sm:col-span-2 space-y-1">
                <span className="text-[11px] sb-text-2 block">{t(lang, "规则名称", "Name")}</span>
                <input
                  value={editing.name}
                  onChange={(e) => setEditing({ ...editing, name: e.target.value })}
                  className="sb-input"
                />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] sb-text-2 block">{t(lang, "优先级", "Priority")}</span>
                <input
                  type="number"
                  value={editing.priority}
                  onChange={(e) => setEditing({ ...editing, priority: Number(e.target.value) })}
                  className="sb-input sb-mono"
                />
              </label>
              <div className="space-y-1">
                <span className="text-[11px] sb-text-2 block">{t(lang, "合成模式", "Combine Mode")}</span>
                <SelectField
                  value={editing.combine_mode}
                  options={[
                    { value: "Exclusive", label: t(lang, "独占覆盖", "Exclusive") },
                    { value: "OverlayConstraint", label: t(lang, "叠加限速约束", "Overlay Cap") },
                  ]}
                  onChange={(v) => setEditing({ ...editing, combine_mode: v as RuleCombineMode })}
                />
              </div>
              <div className="space-y-1">
                <span className="text-[11px] sb-text-2 block">{t(lang, "触发时机", "Scope")}</span>
                <SelectField
                  value={editing.matchers.scope}
                  options={[
                    { value: "Running", label: t(lang, "进程运行中", "Running") },
                    { value: "Foreground", label: t(lang, "仅前台窗口", "Foreground Only") },
                    { value: "Fullscreen", label: t(lang, "全屏独占", "Fullscreen") },
                  ]}
                  onChange={(v) =>
                    setEditing({
                      ...editing,
                      matchers: { ...editing.matchers, scope: v as MatchScope },
                    })
                  }
                />
              </div>
              <div className="space-y-1">
                <span className="text-[11px] sb-text-2 block">{t(lang, "电源条件", "Power")}</span>
                <SelectField
                  value={editing.matchers.power}
                  options={[
                    { value: "Any", label: t(lang, "不限", "Any") },
                    { value: "AcOnly", label: t(lang, "仅插电 (AC)", "AC Only") },
                    { value: "BatteryOnly", label: t(lang, "仅电池", "Battery Only") },
                  ]}
                  onChange={(v) =>
                    setEditing({
                      ...editing,
                      matchers: { ...editing.matchers, power: v as PowerCondition },
                    })
                  }
                />
              </div>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 text-[12px]">
              <div className="space-y-1.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[11px] sb-text-2">
                    {t(lang, "匹配进程名 (逗号分隔)", "Process Names")}
                  </span>
                  <div className="flex items-center gap-1.5">
                    {isTauri() && (
                      <button
                        type="button"
                        onClick={() => void handleBrowseExeFiles()}
                        className="sb-btn-ghost !h-5 !px-1.5 text-[11px]"
                        style={{ color: "var(--sb-accent)" }}
                      >
                        <FolderOpen className="w-3 h-3" />
                        {t(lang, "浏览文件", "Browse .exe")}
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => openProcPicker("attach")}
                      className="sb-btn-ghost !h-5 !px-1.5 text-[11px]"
                      style={{ color: "var(--sb-accent)" }}
                    >
                      <Search className="w-3 h-3" />
                      {t(lang, "选择运行进程", "Pick Running")}
                    </button>
                  </div>
                </div>
                <input
                  value={procInputText}
                  onChange={(e) => {
                    const raw = e.target.value;
                    setProcInputText(raw);
                    setEditing({
                      ...editing,
                      matchers: {
                        ...editing.matchers,
                        process_names: raw
                          .split(",")
                          .map((s) => s.trim())
                          .filter(Boolean),
                      },
                    });
                  }}
                  placeholder="EldenRing.exe, Cyberpunk2077.exe"
                  className="sb-input sb-mono"
                />
                {editing.matchers.process_names.length > 0 && (
                  <div className="flex flex-wrap gap-1 pt-0.5">
                    {editing.matchers.process_names.map((name) => (
                      <span
                        key={name}
                        className="inline-flex items-center gap-1 h-5 pl-2 pr-1 rounded sb-mono text-[10.5px]"
                        style={{
                          backgroundColor: "var(--sb-accent-soft)",
                          color: "var(--sb-accent)",
                          border: "1px solid var(--sb-accent-border)",
                        }}
                      >
                        {name}
                        <button
                          type="button"
                          onClick={() => removeProcessFromEditing(name)}
                          className="w-3.5 h-3.5 rounded inline-flex items-center justify-center hover:opacity-75 cursor-pointer"
                          aria-label={`Remove ${name}`}
                        >
                          <X className="w-2.5 h-2.5" />
                        </button>
                      </span>
                    ))}
                  </div>
                )}
              </div>
              <div className="space-y-1.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[11px] sb-text-2">
                    {t(lang, "目录通配符 (逗号分隔)", "Path Globs")}
                  </span>
                  <div className="flex items-center gap-1.5">
                    {isTauri() && (
                      <button
                        type="button"
                        onClick={() => void handleBrowseGameFolder()}
                        className="sb-btn-ghost !h-5 !px-1.5 text-[11px]"
                        style={{ color: "var(--sb-accent)" }}
                      >
                        <FolderOpen className="w-3 h-3" />
                        {t(lang, "浏览文件夹", "Browse Folder")}
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => openGameImport("attach")}
                      className="sb-btn-ghost !h-5 !px-1.5 text-[11px]"
                      style={{ color: "var(--sb-accent)" }}
                    >
                      <FolderPlus className="w-3 h-3" />
                      {t(lang, "选择游戏库", "Pick Library")}
                    </button>
                  </div>
                </div>
                <input
                  value={globInputText}
                  onChange={(e) => {
                    const raw = e.target.value;
                    setGlobInputText(raw);
                    setEditing({
                      ...editing,
                      matchers: {
                        ...editing.matchers,
                        path_globs: raw
                          .split(",")
                          .map((s) => s.trim())
                          .filter(Boolean),
                      },
                    });
                  }}
                  placeholder="D:\Steam\steamapps\common\**"
                  className="sb-input sb-mono"
                />
              </div>
            </div>

            {/* Advanced Matcher Conditions */}
            <div className="sb-inset overflow-hidden">
              <button
                type="button"
                onClick={() => setShowAdvancedMatchers((v) => !v)}
                className="w-full px-3.5 py-2 flex items-center justify-between text-[11.5px] font-medium sb-text-2 hover:text-[var(--sb-text)] cursor-pointer"
              >
                <span>
                  {t(
                    lang,
                    "高级触发条件（排除进程 / 窗口标题 / 温度阈值 / 时间段）",
                    "Advanced Conditions (Exclude / Title / Min Temp / Time Window)",
                  )}
                </span>
                {showAdvancedMatchers ? (
                  <ChevronUp className="w-3.5 h-3.5 shrink-0" />
                ) : (
                  <ChevronDown className="w-3.5 h-3.5 shrink-0" />
                )}
              </button>
              {showAdvancedMatchers && (
                <div
                  className="px-3.5 pb-3.5 pt-2 space-y-3 text-[12px]"
                  style={{ borderTop: "1px solid var(--sb-border)" }}
                >
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                    <label className="space-y-1">
                      <span className="text-[11px] sb-text-2 block">
                        {t(lang, "排除进程 (逗号分隔)", "Exclude Processes")}
                      </span>
                      <input
                        value={excludeInputText}
                        onChange={(e) => setExcludeInputText(e.target.value)}
                        placeholder="chrome.exe, vlc.exe"
                        className="sb-input sb-mono"
                      />
                    </label>
                    <label className="space-y-1">
                      <span className="text-[11px] sb-text-2 block">
                        {t(lang, "窗口标题包含 (逗号分隔)", "Window Title Contains")}
                      </span>
                      <input
                        value={titleInputText}
                        onChange={(e) => setTitleInputText(e.target.value)}
                        placeholder={t(lang, "如 Blender, Unreal", "e.g. Blender, Unreal")}
                        className="sb-input"
                      />
                    </label>
                  </div>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 items-end">
                    <label className="space-y-1">
                      <span className="text-[11px] sb-text-2 block">
                        {t(lang, "最低触发温度 (°C，留空不限)", "Min Temp (°C, empty = any)")}
                      </span>
                      <input
                        type="number"
                        min={20}
                        max={110}
                        value={editing.matchers.min_temp_c ?? ""}
                        onChange={(e) =>
                          setEditing({
                            ...editing,
                            matchers: {
                              ...editing.matchers,
                              min_temp_c:
                                e.target.value === "" ? null : Number(e.target.value),
                            },
                          })
                        }
                        placeholder="--"
                        className="sb-input sb-mono"
                      />
                    </label>
                    <div className="space-y-1.5">
                      <div className="flex items-center justify-between">
                        <span className="text-[11px] sb-text-2">
                          {t(lang, "限定时间段 (支持跨午夜)", "Time Window")}
                        </span>
                        <Switch
                          checked={editing.matchers.time_window != null}
                          onChange={(checked) =>
                            setEditing({
                              ...editing,
                              matchers: {
                                ...editing.matchers,
                                time_window: checked
                                  ? {
                                      start_hour: 23,
                                      start_minute: 0,
                                      end_hour: 7,
                                      end_minute: 0,
                                    }
                                  : null,
                              },
                            })
                          }
                          label={t(lang, "启用时间段限定", "Enable time window")}
                        />
                      </div>
                      {editing.matchers.time_window && (
                        <div className="flex items-center gap-2">
                          <input
                            type="time"
                            value={fmtHHMM(
                              editing.matchers.time_window.start_hour,
                              editing.matchers.time_window.start_minute,
                            )}
                            onChange={(e) => {
                              const tw = editing.matchers.time_window!;
                              const [sh, sm] = parseHHMM(
                                e.target.value,
                                tw.start_hour,
                                tw.start_minute,
                              );
                              setEditing({
                                ...editing,
                                matchers: {
                                  ...editing.matchers,
                                  time_window: {
                                    ...tw,
                                    start_hour: sh,
                                    start_minute: sm,
                                  },
                                },
                              });
                            }}
                            className="sb-input sb-mono !h-8"
                          />
                          <span className="sb-muted text-[11px]">–</span>
                          <input
                            type="time"
                            value={fmtHHMM(
                              editing.matchers.time_window.end_hour,
                              editing.matchers.time_window.end_minute,
                            )}
                            onChange={(e) => {
                              const tw = editing.matchers.time_window!;
                              const [eh, em] = parseHHMM(
                                e.target.value,
                                tw.end_hour,
                                tw.end_minute,
                              );
                              setEditing({
                                ...editing,
                                matchers: {
                                  ...editing.matchers,
                                  time_window: {
                                    ...tw,
                                    end_hour: eh,
                                    end_minute: em,
                                  },
                                },
                              });
                            }}
                            className="sb-input sb-mono !h-8"
                          />
                        </div>
                      )}
                    </div>
                  </div>
                </div>
              )}
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 text-[12px]">
              <div className="sm:col-span-2 space-y-1">
                <span className="text-[11px] sb-text-2 block">
                  {t(lang, "散热动作", "Cooling Action")}
                </span>
                <SelectField
                  value={
                    editing.action.cooling == null
                      ? "none"
                      : editing.action.cooling.kind === "Gear"
                        ? `gear-${editing.action.cooling.value}`
                        : editing.action.cooling.kind === "Curve"
                          ? `curve-${editing.action.cooling.value}`
                          : editing.action.cooling.kind === "FanOff"
                            ? "off"
                            : "rpm"
                  }
                  options={[
                    { value: "none", label: t(lang, "继承下级", "Inherit") },
                    ...defaultGears.map((g) => ({
                      value: `gear-${g.gear}`,
                      label: t(
                        lang,
                        `${g.gear}档 ${g.label_zh} (${g.rpm} RPM)`,
                        `Gear ${g.gear} ${g.label_en} (${g.rpm} RPM)`,
                      ),
                    })),
                    { value: "rpm", label: t(lang, "自定义 RPM", "Custom RPM") },
                    { value: "off", label: t(lang, "停转", "Fan Off") },
                    ...config.curves.map((c) => ({
                      value: `curve-${c.id}`,
                      label: t(lang, `曲线: ${c.name}`, `Curve: ${c.name}`),
                    })),
                  ]}
                  onChange={(v) => {
                    let cooling: CoolingAction | null = null;
                    if (v.startsWith("gear-"))
                      cooling = { kind: "Gear", value: Number(v.slice(5)) };
                    else if (v.startsWith("curve-"))
                      cooling = { kind: "Curve", value: v.slice(6) };
                    else if (v === "off") cooling = { kind: "FanOff" };
                    else if (v === "rpm") cooling = { kind: "FixedRpm", value: 2400 };
                    setEditing({ ...editing, action: { ...editing.action, cooling } });
                  }}
                />
              </div>
              <label className="space-y-1">
                <span className="text-[11px] sb-text-2 block">
                  {t(lang, "转速上限", "Max RPM Cap")}
                </span>
                <input
                  type="number"
                  placeholder="—"
                  value={editing.action.max_rpm_cap ?? ""}
                  onChange={(e) =>
                    setEditing({
                      ...editing,
                      action: {
                        ...editing.action,
                        max_rpm_cap: e.target.value ? Number(e.target.value) : null,
                      },
                    })
                  }
                  className="sb-input sb-mono"
                />
              </label>
            </div>
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-3 text-[12px]">
              <div className="space-y-1">
                <span className="text-[11px] sb-text-2 block">
                  {t(lang, "RGB 开关", "RGB Switch")}
                </span>
                <SelectField
                  value={
                    editing.action.rgb_switch == null
                      ? "inherit"
                      : editing.action.rgb_switch
                        ? "on"
                        : "off"
                  }
                  options={[
                    { value: "inherit", label: t(lang, "继承", "Inherit") },
                    { value: "on", label: t(lang, "开启", "On") },
                    { value: "off", label: t(lang, "关闭", "Off") },
                  ]}
                  onChange={(v) =>
                    setEditing({
                      ...editing,
                      action: {
                        ...editing.action,
                        rgb_switch: v === "inherit" ? null : v === "on",
                      },
                    })
                  }
                />
              </div>
              <div className="space-y-1">
                <span className="text-[11px] sb-text-2 block">
                  {t(lang, "LCD 屏幕", "LCD Switch")}
                </span>
                <SelectField
                  value={
                    editing.action.lcd_switch == null
                      ? "inherit"
                      : editing.action.lcd_switch
                        ? "on"
                        : "off"
                  }
                  options={[
                    { value: "inherit", label: t(lang, "继承", "Inherit") },
                    { value: "on", label: t(lang, "开启", "On") },
                    { value: "off", label: t(lang, "关闭", "Off") },
                  ]}
                  onChange={(v) =>
                    setEditing({
                      ...editing,
                      action: {
                        ...editing.action,
                        lcd_switch: v === "inherit" ? null : v === "on",
                      },
                    })
                  }
                />
              </div>
              <div className="col-span-2 space-y-1">
                <span className="text-[11px] sb-text-2 block">
                  {t(lang, "RGB 灯效联动", "RGB Effect Trigger")}
                </span>
                <SelectField
                  value={editing.action.rgb_effect ? "custom" : "inherit"}
                  options={[
                    { value: "inherit", label: t(lang, "不修改灯效（继承）", "Inherit effect") },
                    { value: "custom", label: t(lang, "联动指定灯效", "Apply custom effect") },
                  ]}
                  onChange={(v) => {
                    if (v === "inherit") {
                      setEditing({
                        ...editing,
                        action: { ...editing.action, rgb_effect: null },
                      });
                    } else {
                      setEditing({
                        ...editing,
                        action: {
                          ...editing.action,
                          rgb_switch:
                            editing.action.rgb_switch === false || editing.action.rgb_switch == null
                              ? true
                              : editing.action.rgb_switch,
                          rgb_effect: editing.action.rgb_effect ?? defaultRgbEffect(),
                        },
                      });
                    }
                  }}
                />
              </div>
            </div>

            {editing.action.rgb_effect && (() => {
              const eff = editing.action.rgb_effect;
              const effHex = rgbToHex(eff.r, eff.g, eff.b);
              const updateEff = (patch: Partial<RgbEffectConfig>) =>
                setEditing({
                  ...editing,
                  action: {
                    ...editing.action,
                    rgb_effect: { ...eff, ...patch },
                  },
                });
              return (
                <div className="sb-inset p-3.5 space-y-3 text-[12px]">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="text-[11px] font-medium sb-text-2">
                      {t(lang, "规则命中时下发的 RGB 灯效", "Effect applied when rule matches")}
                    </span>
                    <button
                      type="button"
                      disabled={!status.device.connected}
                      onClick={() => api.setRgbDirect(true, eff).catch(() => {})}
                      className="sb-btn-secondary !h-6 !px-2.5 text-[11px] disabled:opacity-40"
                    >
                      {t(lang, "预览效果", "Test on Device")}
                    </button>
                  </div>

                  <RgbEffectPicker
                    compact
                    lang={lang}
                    mode={eff.mode}
                    hex={effHex}
                    brightness={eff.brightness}
                    speed={eff.speed}
                    onChange={(patch) => {
                      const nextPatch: Partial<RgbEffectConfig> = {};
                      if (patch.mode !== undefined) nextPatch.mode = patch.mode;
                      if (patch.brightness !== undefined) nextPatch.brightness = patch.brightness;
                      if (patch.speed !== undefined) nextPatch.speed = patch.speed;
                      if (patch.hex !== undefined) {
                        const [r, g, b] = hexToRgb(patch.hex);
                        nextPatch.r = r;
                        nextPatch.g = g;
                        nextPatch.b = b;
                      }
                      updateEff(nextPatch);
                    }}
                  />
                </div>
              );
            })()}

            {editing.action.cooling?.kind === "FixedRpm" && (
              <label className="block space-y-1 text-[12px]">
                <span className="sb-text-2">
                  {t(lang, "自定义目标转速", "Custom RPM")}:{" "}
                  <span className="sb-mono">{editing.action.cooling.value} RPM</span>
                </span>
                <input
                  type="range"
                  min={status.device.capabilities?.min_rpm ?? 800}
                  max={status.device.capabilities?.max_rpm ?? 4000}
                  step={50}
                  value={editing.action.cooling.value}
                  onChange={(e) =>
                    setEditing({
                      ...editing,
                      action: {
                        ...editing.action,
                        cooling: { kind: "FixedRpm", value: Number(e.target.value) },
                      },
                    })
                  }
                  className="w-full"
                />
              </label>
            )}

            <div className="grid grid-cols-2 gap-3 text-[12px]">
              <label className="space-y-1">
                <span className="text-[11px] sb-text-2 block">
                  {t(lang, "生效防抖延迟 (秒)", "Enter Delay (s)")}
                </span>
                <input
                  type="number"
                  min={0}
                  max={60}
                  value={editing.enter_delay_secs}
                  onChange={(e) =>
                    setEditing({ ...editing, enter_delay_secs: Number(e.target.value) || 0 })
                  }
                  className="sb-input sb-mono"
                />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] sb-text-2 block">
                  {t(lang, "退出余热保持 (秒)", "Exit Hold (s)")}
                </span>
                <input
                  type="number"
                  min={0}
                  max={300}
                  value={editing.exit_hold_secs}
                  onChange={(e) =>
                    setEditing({ ...editing, exit_hold_secs: Number(e.target.value) || 0 })
                  }
                  className="sb-input sb-mono"
                />
              </label>
            </div>

            <div
              className="flex justify-end gap-2 pt-3"
              style={{ borderTop: "1px solid var(--sb-border)" }}
            >
              <button onClick={() => setEditing(null)} className="sb-btn-secondary">
                {t(lang, "取消", "Cancel")}
              </button>
              <button onClick={handleSaveEditing} className="sb-btn-primary">
                {t(lang, "保存规则", "Save Rule")}
              </button>
            </div>
          </div>
        )}
      </Modal>

      {/* Running Process Picker Modal */}
      <Modal
        open={procModalOpen}
        onClose={() => setProcModalOpen(false)}
        zIndexClass="z-[60]"
        maxWidthClass="max-w-xl"
        closeLabel={t(lang, "关闭", "Close")}
        title={
          procPickerMode === "attach"
            ? t(lang, "勾选要匹配的运行进程", "Select Processes to Match")
            : t(lang, "选择正在运行的程序", "Pick Running Process")
        }
        headerActions={
          <button
            type="button"
            onClick={refreshProcessList}
            disabled={procLoading}
            className="sb-btn-ghost !h-7 !px-2 text-[11px]"
            title={t(lang, "刷新进程列表", "Refresh process list")}
          >
            <RefreshCw className={`w-3.5 h-3.5 ${procLoading ? "animate-spin" : ""}`} />
            {t(lang, "刷新", "Refresh")}
          </button>
        }
      >
        <div className="space-y-3 flex flex-col max-h-[68vh]">
            <input
              value={procQuery}
              onChange={(e) => setProcQuery(e.target.value)}
              placeholder={t(lang, "搜索进程名或窗口标题...", "Search process or window title...")}
              className="sb-input"
              autoFocus
            />
            <div className="flex-1 overflow-y-auto space-y-1 pr-1">
              {procLoading && filteredProcs.length === 0 ? (
                <div className="text-[12px] sb-muted py-8 text-center">
                  {t(lang, "正在读取运行进程...", "Loading running processes...")}
                </div>
              ) : filteredProcs.length === 0 ? (
                <div className="text-[12px] sb-muted py-8 text-center">
                  {t(lang, "未找到匹配的进程", "No matching processes")}
                </div>
              ) : (
                filteredProcs.map((p) => {
                  const isSelected =
                    procPickerMode === "attach" &&
                    editing != null &&
                    editing.matchers.process_names.some(
                      (n) => n.toLowerCase() === p.name.toLowerCase(),
                    );
                  return (
                    <button
                      key={`${p.pid}-${p.name}`}
                      type="button"
                      onClick={() => {
                        if (procPickerMode === "attach" && editing) {
                          toggleProcessInEditing(p.name);
                        } else {
                          const rule = makeEmptyRule(650);
                          rule.name = p.name.replace(/\.exe$/i, "");
                          rule.matchers.process_names = [p.name];
                          setProcModalOpen(false);
                          setEditing(rule);
                        }
                      }}
                      className="w-full text-left py-2.5 px-2.5 transition-colors cursor-pointer flex items-center justify-between gap-3 rounded-md"
                      style={
                        isSelected
                          ? {
                              backgroundColor: "var(--sb-accent-soft)",
                              border: "1px solid var(--sb-accent-border)",
                            }
                          : {
                              backgroundColor: "transparent",
                              border: "1px solid transparent",
                            }
                      }
                    >
                      <div className="min-w-0">
                        <div className="sb-mono text-[12px] font-medium truncate flex items-center gap-2">
                          {p.name}
                          {p.is_foreground && (
                            <span
                              className="text-[10px] px-1.5 py-0.5 rounded font-sans"
                              style={{
                                backgroundColor: "var(--sb-panel-2)",
                                color: "var(--sb-accent)",
                                border: "1px solid var(--sb-accent-border)",
                              }}
                            >
                              {t(lang, "前台", "Foreground")}
                            </span>
                          )}
                        </div>
                        <div className="text-[11px] sb-muted truncate">
                          {p.window_title || p.exe_path}
                        </div>
                      </div>
                      {procPickerMode === "attach" ? (
                        isSelected ? (
                          <span
                            className="inline-flex items-center gap-1 text-[11px] font-medium shrink-0"
                            style={{ color: "var(--sb-accent)" }}
                          >
                            <Check className="w-3.5 h-3.5" />
                            {t(lang, "已选中", "Selected")}
                          </span>
                        ) : (
                          <span className="text-[11px] sb-muted shrink-0">
                            + {t(lang, "添加", "Add")}
                          </span>
                        )
                      ) : (
                        <span
                          className="text-[11px] font-medium shrink-0"
                          style={{ color: "var(--sb-accent)" }}
                        >
                          + {t(lang, "创建规则", "Add")}
                        </span>
                      )}
                    </button>
                  );
                })
              )}
            </div>
            {procPickerMode === "attach" && (
              <div
                className="flex items-center justify-between pt-3"
                style={{ borderTop: "1px solid var(--sb-border)" }}
              >
                <span className="text-[11.5px] sb-text-2">
                  {t(
                    lang,
                    `已选择 ${editing?.matchers.process_names.length ?? 0} 个进程`,
                    `${editing?.matchers.process_names.length ?? 0} process(es) selected`,
                  )}
                </span>
                <button
                  type="button"
                  onClick={() => setProcModalOpen(false)}
                  className="sb-btn-primary"
                >
                  {t(lang, "完成", "Done")}
                </button>
              </div>
            )}
          </div>
      </Modal>

      {/* Auto-detected Game Libraries Modal */}
      <Modal
        open={gameModalOpen}
        onClose={() => setGameModalOpen(false)}
        zIndexClass="z-[60]"
        maxWidthClass="max-w-lg"
        closeLabel={t(lang, "关闭", "Close")}
        title={
          gamePickerMode === "attach"
            ? t(lang, "选择要加入的游戏库目录", "Select Game Libraries")
            : t(lang, "检测到的游戏库目录", "Detected Game Libraries")
        }
      >
        <div className="space-y-3">
            {gameDirs.length === 0 ? (
              <div className="text-[12px] sb-muted py-6 text-center">
                {t(lang, "未检测到常见游戏目录", "No common game directories detected")}
              </div>
            ) : (
              <div className="space-y-1">
                {gameDirs.map((dir) => {
                  const isSelected =
                    gamePickerMode === "attach" &&
                    editing != null &&
                    editing.matchers.path_globs.some(
                      (g) => g.toLowerCase() === dir.toLowerCase(),
                    );
                  return (
                    <button
                      key={dir}
                      type="button"
                      onClick={() => {
                        if (gamePickerMode === "attach" && editing) {
                          toggleGlobInEditing(dir);
                        } else {
                          const rule = makeEmptyRule(500, lang);
                          const segs = dir
                            .replace(/\\\*+$/, "")
                            .split("\\")
                            .filter(Boolean);
                          const folderLabel = segs[segs.length - 1] || "Games";
                          rule.name = t(
                            lang,
                            `${folderLabel} 批量提速`,
                            `${folderLabel} Boost`,
                          );
                          rule.matchers.path_globs = [dir];
                          setGameModalOpen(false);
                          setEditing(rule);
                        }
                      }}
                      className="w-full text-left py-2.5 px-2.5 transition-colors cursor-pointer flex items-center justify-between gap-3 rounded-md"
                      style={
                        isSelected
                          ? {
                              backgroundColor: "var(--sb-accent-soft)",
                              border: "1px solid var(--sb-accent-border)",
                            }
                          : {
                              backgroundColor: "transparent",
                              border: "1px solid transparent",
                            }
                      }
                    >
                      <span className="sb-mono text-[12px] truncate">{dir}</span>
                      {gamePickerMode === "attach" && isSelected ? (
                        <span
                          className="inline-flex items-center gap-1 text-[11px] font-medium shrink-0"
                          style={{ color: "var(--sb-accent)" }}
                        >
                          <Check className="w-3.5 h-3.5" />
                          {t(lang, "已选中", "Selected")}
                        </span>
                      ) : (
                        <span
                          className="text-[11px] font-medium shrink-0"
                          style={{ color: "var(--sb-accent)" }}
                        >
                          + {gamePickerMode === "attach" ? t(lang, "添加", "Add") : t(lang, "导入", "Import")}
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>
            )}
            {gamePickerMode === "attach" && (
              <div
                className="flex justify-end pt-3"
                style={{ borderTop: "1px solid var(--sb-border)" }}
              >
                <button
                  type="button"
                  onClick={() => setGameModalOpen(false)}
                  className="sb-btn-primary"
                >
                  {t(lang, "完成", "Done")}
                </button>
              </div>
            )}
          </div>
      </Modal>

      {/* Share Single Rule Modal */}
      <JsonShareModal
        open={shareRule !== null}
        mode="export"
        lang={lang}
        title={`${t(lang, "分享规则：", "Share Rule: ")}${shareRule?.name ?? ""}`}
        value={shareRule ? JSON.stringify(shareRule, null, 2) : ""}
        downloadFilename={`rule-${shareRule?.id ?? "export"}.json`}
        onClose={() => setShareRule(null)}
      />

      {/* Import Single Rule Modal */}
      <JsonShareModal
        open={importModalOpen}
        mode="import"
        lang={lang}
        title={t(lang, "导入场景规则 (JSON)", "Import Rule (JSON)")}
        description={t(lang, "粘贴单条规则 JSON 或从文件读取", "Paste a rule JSON or load from file")}
        value={importJsonText}
        onChangeValue={(v) => {
          setImportJsonText(v);
          setImportErr(null);
        }}
        placeholder='{"name":"My Game","priority":600,"combine_mode":"Exclusive","matchers":{...},"action":{...}}'
        error={importErr}
        importButtonLabel={t(lang, "导入并添加", "Import & Add")}
        onClose={() => setImportModalOpen(false)}
        onImport={async () => {
          try {
            const parsed = JSON.parse(importJsonText) as Partial<PriorityRule>;
            if (!parsed || typeof parsed !== "object" || !parsed.name || !parsed.matchers || !parsed.action) {
              throw new Error(
                t(
                  lang,
                  "规则 JSON 必须包含 name、matchers 和 action 字段",
                  "Rule JSON must contain name, matchers, and action",
                ),
              );
            }
            const base = makeEmptyRule(parsed.priority ?? 600, lang);
            const rawId = parsed.id?.trim() || base.id;
            const uniqueId = config.rules.some((r) => r.id === rawId)
              ? `rule-${Date.now()}`
              : rawId;
            const pm = parsed.matchers;
            const imported: PriorityRule = {
              ...base,
              ...parsed,
              id: uniqueId,
              enabled: parsed.enabled ?? true,
              priority: Math.round(Math.max(1, Number(parsed.priority ?? 600) || 600)),
              enter_delay_secs: Math.round(Math.max(0, Number(parsed.enter_delay_secs ?? 0) || 0)),
              exit_hold_secs: Math.round(Math.max(0, Number(parsed.exit_hold_secs ?? 0) || 0)),
              matchers: {
                ...base.matchers,
                ...pm,
                process_names: Array.isArray(pm.process_names) ? pm.process_names : [],
                exclude_process_names: Array.isArray(pm.exclude_process_names)
                  ? pm.exclude_process_names
                  : [],
                path_globs: Array.isArray(pm.path_globs) ? pm.path_globs : [],
                window_title_contains: Array.isArray(pm.window_title_contains)
                  ? pm.window_title_contains
                  : [],
                scope: pm.scope ?? "Running",
                power: pm.power ?? "Any",
                time_window: pm.time_window ?? null,
                min_temp_c: pm.min_temp_c ?? null,
              },
              action: {
                ...base.action,
                ...parsed.action,
              },
            };
            await saveRules([...config.rules, imported]);
            setImportModalOpen(false);
          } catch (e) {
            setImportErr(e instanceof Error ? e.message : String(e));
          }
        }}
      />
    </div>
  );
};
