import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  ChevronDown,
  ChevronUp,
  Copy,
  Download,
  ImagePlus,
  Monitor,
  Plus,
  RotateCcw,
  Share2,
  Sparkles,
  SunMedium,
  Trash2,
  Upload,
  Volume2,
  X,
} from "lucide-react";
import type {
  AppConfig,
  EngineStatus,
  LcdLayoutTemplate,
  LcdMetricKind,
  LcdSlotConfig,
  RgbEffectConfig,
} from "../lib/types";
import { api } from "../lib/api";
import {
  formatTemp,
  LCD_DEFAULT_SLOT_X,
  LCD_DEFAULT_SLOT_Y,
  LCD_METRICS,
  RGB_MODES,
  t,
} from "../lib/i18n";
import { SelectField, Switch } from "./ui";

interface Props {
  config: AppConfig;
  status: EngineStatus;
  onSaveConfig: (cfg: AppConfig) => Promise<void>;
  onSetRgb: (sw?: boolean, effect?: RgbEffectConfig) => Promise<void>;
  onSetLcd: (on: boolean) => Promise<void>;
}

const COLOR_PRESETS = ["#10D998", "#0EA5E9", "#8B5CF6", "#E5484D", "#E5A00D", "#F4F4F5"];
const LCD_W = 428;
const LCD_H = 142;

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

function rgbaToRgb565BeBase64(rgba: Uint8ClampedArray): string {
  const pxCount = rgba.length / 4;
  const out = new Uint8Array(pxCount * 2);
  for (let i = 0; i < pxCount; i++) {
    const r = rgba[i * 4];
    const g = rgba[i * 4 + 1];
    const b = rgba[i * 4 + 2];
    const rgb565 = ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3);
    out[i * 2] = (rgb565 >> 8) & 0xff;
    out[i * 2 + 1] = rgb565 & 0xff;
  }
  return bytesToBase64(out);
}

function hexToRgb(hex: string): [number, number, number] {
  const c = hex.replace("#", "");
  return [
    parseInt(c.slice(0, 2), 16) || 0,
    parseInt(c.slice(2, 4), 16) || 0,
    parseInt(c.slice(4, 6), 16) || 0,
  ];
}

export const LightingScreenView: React.FC<Props> = ({
  config,
  status,
  onSaveConfig,
  onSetRgb,
  onSetLcd,
}) => {
  const lang = config.general.language;
  const tempUnit = config.general.temp_unit;
  const [rgbOn, setRgbOn] = useState<boolean>(status.device.rgb_switch ?? false);
  const [mode, setMode] = useState<number>(status.device.rgb_effect?.mode ?? 1);
  const [brightness, setBrightness] = useState<number>(
    status.device.rgb_effect?.brightness ?? 80,
  );
  const [speed, setSpeed] = useState<number>(status.device.rgb_effect?.speed ?? 10);
  const [hex, setHex] = useState<string>("#10D998");
  const [lcdOn, setLcdOn] = useState<boolean>(status.device.lcd_switch ?? true);
  const [selectedTplId, setSelectedTplId] = useState<string>(
    config.active_lcd_template_id ?? config.lcd_templates?.[0]?.id ?? "gaming",
  );
  const [showAdvancedCoords, setShowAdvancedCoords] = useState(false);
  const [decoZone, setDecoZone] = useState<number>(status.device.decorative_light?.zone ?? 0);
  const [decoMode, setDecoMode] = useState<number>(status.device.decorative_light?.mode ?? 1);
  const [decoBrightness, setDecoBrightness] = useState<number>(
    status.device.decorative_light?.brightness ?? 80,
  );
  const [decoSpeed, setDecoSpeed] = useState<number>(status.device.decorative_light?.speed ?? 30);
  const [decoHex, setDecoHex] = useState<string>("#10D998");
  const [gearIdx, setGearIdx] = useState<number>(status.device.gear_light?.gear ?? 1);
  const [gearMode, setGearMode] = useState<number>(status.device.gear_light?.mode ?? 1);
  const [gearBrightness, setGearBrightness] = useState<number>(
    status.device.gear_light?.brightness ?? 80,
  );
  const [gearHex, setGearHex] = useState<string>("#0EA5E9");
  const [toast, setToast] = useState<string | null>(null);

  // LCD template share/import modal
  const [tplShareModal, setTplShareModal] = useState<"export" | "import" | null>(null);
  const [tplJsonText, setTplJsonText] = useState("");
  const [tplJsonErr, setTplJsonErr] = useState<string | null>(null);

  // Custom 428x142 LCD wallpaper cropper & uploader
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [wpImage, setWpImage] = useState<HTMLImageElement | null>(null);
  const [wpZoom, setWpZoom] = useState(1.0);
  const [wpOffsetX, setWpOffsetX] = useState(0);
  const [wpOffsetY, setWpOffsetY] = useState(0);
  const [wpSlot, setWpSlot] = useState(0);
  const [wpDragging, setWpDragging] = useState<{ x: number; y: number; ox: number; oy: number } | null>(null);
  const [wpErr, setWpErr] = useState<string | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.fillStyle = "#080a0d";
    ctx.fillRect(0, 0, LCD_W, LCD_H);
    if (!wpImage) return;
    const coverScale = Math.max(LCD_W / wpImage.width, LCD_H / wpImage.height);
    const scale = coverScale * wpZoom;
    const drawW = wpImage.width * scale;
    const drawH = wpImage.height * scale;
    const dx = (LCD_W - drawW) / 2 + wpOffsetX;
    const dy = (LCD_H - drawH) / 2 + wpOffsetY;
    ctx.drawImage(wpImage, dx, dy, drawW, drawH);
  }, [wpImage, wpZoom, wpOffsetX, wpOffsetY]);

  const handleSelectWallpaper = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setWpErr(null);
    const reader = new FileReader();
    reader.onload = () => {
      const img = new Image();
      img.onload = () => {
        setWpImage(img);
        setWpZoom(1.0);
        setWpOffsetX(0);
        setWpOffsetY(0);
      };
      img.onerror = () => setWpErr(t(lang, "图片解码失败", "Failed to decode image"));
      img.src = String(reader.result);
    };
    reader.readAsDataURL(file);
    e.target.value = "";
  };

  const handleUploadWallpaper = async () => {
    const canvas = canvasRef.current;
    if (!canvas || !wpImage) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    setWpErr(null);
    try {
      const pixels = ctx.getImageData(0, 0, LCD_W, LCD_H).data;
      const rgb565_base64 = rgbaToRgb565BeBase64(pixels);
      await api.uploadLcdWallpaper({ rgb565_base64, slot: wpSlot });
      showToast(t(lang, "已开始分片上传壁纸 (0xC4/0xC6)", "Wallpaper upload started"));
    } catch (e) {
      setWpErr(e instanceof Error ? e.message : String(e));
    }
  };

  const coolerName =
    status.device.model === "Brb03" ? "BRB03" : "BRB02";

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 1800);
  };

  const applyRgb = async (overrideSwitch?: boolean) => {
    const sw = overrideSwitch ?? rgbOn;
    const [r, g, b] = hexToRgb(hex);
    await onSetRgb(sw, {
      mode,
      sub_mode: 1,
      param: 2750,
      brightness,
      speed,
      r,
      g,
      b,
    });
    showToast(t(lang, "已下发灯效配置", "Lighting applied"));
  };

  const tel = status.telemetry;
  const nowStr = new Date().toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
  });

  const lcdTemplates = useMemo<LcdLayoutTemplate[]>(() => {
    if (config.lcd_templates && config.lcd_templates.length > 0) {
      return config.lcd_templates;
    }
    return [
      {
        id: "gaming",
        name: t(lang, "游戏监控", "Gaming"),
        flag: 0,
        slots: [
          { metric: "GpuTemp", x: LCD_DEFAULT_SLOT_X[0], y: LCD_DEFAULT_SLOT_Y },
          { metric: "FanRpm", x: LCD_DEFAULT_SLOT_X[1], y: LCD_DEFAULT_SLOT_Y },
          { metric: "CpuTemp", x: LCD_DEFAULT_SLOT_X[2], y: LCD_DEFAULT_SLOT_Y },
        ],
      },
    ];
  }, [config.lcd_templates, lang]);

  const activeTpl =
    lcdTemplates.find((tpl) => tpl.id === selectedTplId) ?? lcdTemplates[0];

  const updateActiveTpl = async (updater: (tpl: LcdLayoutTemplate) => LcdLayoutTemplate) => {
    const nextList = lcdTemplates.map((tpl) =>
      tpl.id === activeTpl.id ? updater(tpl) : tpl,
    );
    await onSaveConfig({
      ...config,
      active_lcd_template_id: activeTpl.id,
      lcd_templates: nextList,
    });
  };

  const renderMetricDisplay = (metric: LcdMetricKind): { label: string; value: string; sub: string; accent?: boolean } => {
    switch (metric) {
      case "CpuTemp":
        return {
          label: `CPU °${tempUnit}`,
          value: formatTemp(tel?.cpu_temp_c, tempUnit).replace(/°[CF]/, ""),
          sub: `${tel ? tel.cpu_load_pct.toFixed(0) : "--"}% LOAD`,
        };
      case "CpuLoad":
        return {
          label: "CPU LOAD",
          value: tel ? `${Math.round(tel.cpu_load_pct)}%` : "--",
          sub: formatTemp(tel?.cpu_temp_c, tempUnit),
        };
      case "GpuTemp":
        return {
          label: `GPU °${tempUnit}`,
          value: formatTemp(tel?.gpu_temp_c, tempUnit).replace(/°[CF]/, ""),
          sub: `${tel?.gpu_load_pct?.toFixed(0) ?? "--"}% LOAD`,
        };
      case "GpuLoad":
        return {
          label: "GPU LOAD",
          value: tel?.gpu_load_pct != null ? `${Math.round(tel.gpu_load_pct)}%` : "--",
          sub: formatTemp(tel?.gpu_temp_c, tempUnit),
        };
      case "FanRpm":
        return {
          label: "FAN RPM",
          value: status.device.current_rpm != null ? String(status.device.current_rpm) : "--",
          sub: status.target_rpm != null ? `TGT ${status.target_rpm}` : nowStr,
          accent: true,
        };
      case "MemoryUsage":
        return {
          label: "MEM",
          value: tel ? `${Math.round(tel.mem_usage_pct)}%` : "--",
          sub: tel ? `${tel.mem_used_gb.toFixed(1)}G` : "--",
        };
      case "DiskUsage":
        return {
          label: "DISK",
          value: tel ? `${Math.round(tel.disk_usage_pct)}%` : "--",
          sub: tel ? `${tel.disk_used_gb.toFixed(0)}G` : "--",
        };
      case "TimeMinutes":
        return {
          label: "TIME",
          value: nowStr,
          sub: status.device.transport_kind === "Usb" ? "USB" : "BLE",
        };
    }
  };

  const handleApplyLcdLayout = async () => {
    try {
      await onSaveConfig({
        ...config,
        active_lcd_template_id: activeTpl.id,
        lcd_templates: lcdTemplates,
      });
      await api.applyLcdLayout({
        template_id: activeTpl.id,
        flag: activeTpl.flag,
        slots: activeTpl.slots,
      });
      showToast(t(lang, "已下发 LCD 布局模板 (0xC2)", "LCD layout applied (0xC2)"));
    } catch (e) {
      showToast(
        e instanceof Error
          ? e.message
          : t(lang, "下发 LCD 布局失败", "Failed to apply LCD layout"),
      );
    }
  };

  const handleAddTemplate = async () => {
    const id = `tpl-${Date.now()}`;
    const newTpl: LcdLayoutTemplate = {
      id,
      name: t(lang, `自定义模板 ${lcdTemplates.length + 1}`, `Custom ${lcdTemplates.length + 1}`),
      flag: 0,
      slots: activeTpl.slots.map((s) => ({ ...s })),
    };
    const nextList = [...lcdTemplates, newTpl];
    setSelectedTplId(id);
    await onSaveConfig({
      ...config,
      active_lcd_template_id: id,
      lcd_templates: nextList,
    });
  };

  const handleDuplicateTemplate = async () => {
    const id = `tpl-${Date.now()}`;
    const dup: LcdLayoutTemplate = {
      id,
      name: `${activeTpl.name} 副本`,
      flag: activeTpl.flag,
      slots: activeTpl.slots.map((s) => ({ ...s })),
    };
    const nextList = [...lcdTemplates, dup];
    setSelectedTplId(id);
    await onSaveConfig({
      ...config,
      active_lcd_template_id: id,
      lcd_templates: nextList,
    });
  };

  const handleDeleteTemplate = async () => {
    if (lcdTemplates.length <= 1) return;
    const nextList = lcdTemplates.filter((tpl) => tpl.id !== activeTpl.id);
    const nextId = nextList[0].id;
    setSelectedTplId(nextId);
    await onSaveConfig({
      ...config,
      active_lcd_template_id: nextId,
      lcd_templates: nextList,
    });
  };

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-3">
        <p className="text-[12px] sb-text-2">
          {t(
            lang,
            `控制 ${coolerName} 机甲灯效与内置屏幕实时遥测显示。`,
            `Configure ${coolerName} lighting effects and onboard LCD telemetry display.`,
          )}
        </p>
        {toast && (
          <span
            className="inline-flex items-center gap-1.5 text-[11px] font-medium h-6 px-2.5 rounded"
            style={{
              backgroundColor: "var(--sb-accent-soft)",
              color: "var(--sb-accent)",
              border: "1px solid var(--sb-accent-border)",
            }}
          >
            <Check className="w-3 h-3" />
            {toast}
          </span>
        )}
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-2 gap-4">
        {/* RGB Control Panel */}
        <section className="sb-surface p-5 flex flex-col justify-between gap-5 overflow-hidden relative">
          {/* Live LED preview strip */}
          <div
            aria-hidden="true"
            className={`absolute top-0 left-0 right-0 h-[3px] transition-all duration-300 ${
              rgbOn ? "sb-rgb-breathe" : ""
            }`}
            style={{
              backgroundColor: rgbOn ? hex : "var(--sb-track)",
              boxShadow: rgbOn ? `0 0 18px ${hex}88, 0 2px 10px ${hex}55` : "none",
            }}
          />
          <div className="space-y-5">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2.5">
              <span
                className="sb-icon-badge"
                style={
                  rgbOn
                    ? {
                        color: hex,
                        borderColor: `${hex}66`,
                        backgroundColor: `${hex}18`,
                      }
                    : undefined
                }
              >
                <SunMedium className="w-3.5 h-3.5" />
              </span>
              <h2 className="text-[14.5px] font-semibold">
                {t(lang, "RGB 灯效", "RGB Lighting")}
              </h2>
            </div>
            <div className="flex items-center gap-2">
              <span className="text-[11px] sb-muted">
                {rgbOn ? t(lang, "已开启", "On") : t(lang, "已关闭", "Off")}
              </span>
              <Switch
                checked={rgbOn}
                label="Toggle RGB"
                onChange={async (next) => {
                  setRgbOn(next);
                  await onSetRgb(next);
                  showToast(next ? t(lang, "已开启灯效", "RGB On") : t(lang, "已关闭灯效", "RGB Off"));
                }}
              />
            </div>
          </div>

          {status.device.connected && status.device.capabilities && !status.device.capabilities.supports_rgb && (
            <div
              className="rounded-md px-3 py-2 text-[12px]"
              style={{
                backgroundColor: "var(--sb-warn-soft)",
                border: "1px solid var(--sb-warn-border)",
                color: "var(--sb-warn)",
              }}
            >
              {t(
                lang,
                "当前连接的散热器型号暂不支持 RGB 灯效控制。",
                "The connected cooler does not support RGB lighting control.",
              )}
            </div>
          )}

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
                    onClick={() => setMode(m.id)}
                    className="h-8 px-2.5 rounded-md text-[12px] font-medium transition-colors cursor-pointer"
                    style={
                      active
                        ? {
                            backgroundColor: "var(--sb-accent-soft)",
                            color: "var(--sb-text)",
                            border: "1px solid var(--sb-accent-border)",
                          }
                        : {
                            backgroundColor: "var(--sb-panel-2)",
                            color: "var(--sb-text-2)",
                            border: "1px solid var(--sb-border)",
                          }
                    }
                  >
                    {lang === "en-US" ? m.en : m.zh}
                  </button>
                );
              })}
            </div>
          </div>

          {/* Color picker */}
          <div className="space-y-2">
            <div className="flex items-center justify-between text-[11px]">
              <span className="font-medium sb-text-2">{t(lang, "颜色", "Color")}</span>
              <span className="sb-mono sb-text-2">{hex}</span>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              {COLOR_PRESETS.map((c) => {
                const selected = hex.toUpperCase() === c.toUpperCase();
                const isLightSwatch = c.toUpperCase() === "#F4F4F5";
                return (
                  <button
                    key={c}
                    type="button"
                    onClick={() => setHex(c)}
                    className="w-8 h-8 rounded-lg cursor-pointer transition-transform hover:scale-105 inline-flex items-center justify-center"
                    style={{
                      backgroundColor: c,
                      boxShadow: selected ? `0 0 12px ${c}66` : undefined,
                      border: selected
                        ? "2px solid var(--sb-text)"
                        : "1px solid var(--sb-border-strong)",
                    }}
                    aria-label={`Color ${c}`}
                    aria-pressed={selected}
                  >
                    {selected && (
                      <Check
                        className="w-3.5 h-3.5"
                        style={{ color: isLightSwatch ? "#0f172a" : "#ffffff" }}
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
                className="inline-flex items-center gap-2 h-8 px-2.5 rounded-lg cursor-pointer text-[11.5px] font-medium sb-text-2 hover:text-[var(--sb-text)] transition-colors"
                style={{
                  backgroundColor: "var(--sb-panel-2)",
                  border: "1px solid var(--sb-border)",
                }}
              >
                <span
                  className="w-4 h-4 rounded-sm shrink-0"
                  style={{
                    backgroundColor: hex,
                    border: "1px solid var(--sb-border-strong)",
                  }}
                />
                <span>{t(lang, "自定义", "Custom")}</span>
                <input
                  type="color"
                  value={hex}
                  onChange={(e) => setHex(e.target.value.toUpperCase())}
                  className="sr-only"
                />
              </label>
            </div>
          </div>

          {/* Brightness & Speed */}
          <div className="grid grid-cols-2 gap-4 text-[12px]">
            <div className="space-y-1.5">
              <div className="flex justify-between text-[11px]">
                <span className="sb-text-2 font-medium">{t(lang, "亮度", "Brightness")}</span>
                <span className="sb-mono">{brightness}%</span>
              </div>
              <input
                type="range"
                min={0}
                max={100}
                value={brightness}
                onChange={(e) => setBrightness(Number(e.target.value))}
                className="w-full"
              />
            </div>
            <div className="space-y-1.5">
              <div className="flex justify-between text-[11px]">
                <span className="sb-text-2 font-medium">{t(lang, "速度", "Speed")}</span>
                <span className="sb-mono">{speed}</span>
              </div>
              <input
                type="range"
                min={1}
                max={100}
                value={speed}
                onChange={(e) => setSpeed(Number(e.target.value))}
                className="w-full"
              />
            </div>
          </div>

          {/* WASAPI AudioSync Live Panel */}
          {mode === 7 && (
            <div className="sb-inset p-3.5 space-y-2.5 text-[12px]">
              <div className="flex items-center justify-between gap-2">
                <span className="inline-flex items-center gap-1.5 font-medium">
                  <Volume2 className="w-3.5 h-3.5" style={{ color: "var(--sb-accent)" }} />
                  {t(lang, "WASAPI 音频律动 (0x15)", "WASAPI AudioSync (0x15)")}
                </span>
                <div className="flex items-center gap-2">
                  <span className="sb-mono text-[11px] sb-text-2">
                    {status.audio_level ?? 0}%
                  </span>
                  <Switch
                    checked={config.general.audio_sync_enabled ?? true}
                    label="Toggle AudioSync"
                    onChange={(checked) =>
                      onSaveConfig({
                        ...config,
                        general: { ...config.general, audio_sync_enabled: checked },
                      })
                    }
                  />
                </div>
              </div>
              <div
                className="h-2.5 rounded-full overflow-hidden"
                style={{ backgroundColor: "var(--sb-track)" }}
              >
                <div
                  className="h-full rounded-full transition-all duration-75"
                  style={{
                    width: `${Math.min(100, Math.max(0, status.audio_level ?? 0))}%`,
                    backgroundImage: `linear-gradient(90deg, var(--sb-accent), var(--sb-cyan), ${hex})`,
                  }}
                />
              </div>
              <div className="space-y-1">
                <div className="flex justify-between text-[11px]">
                  <span className="sb-text-2">{t(lang, "律动灵敏度", "Sensitivity")}</span>
                  <span className="sb-mono">
                    {(config.general.audio_sync_sensitivity ?? 1.0).toFixed(2)}×
                  </span>
                </div>
                <input
                  type="range"
                  min={0.5}
                  max={2.0}
                  step={0.05}
                  value={config.general.audio_sync_sensitivity ?? 1.0}
                  onChange={(e) =>
                    onSaveConfig({
                      ...config,
                      general: {
                        ...config.general,
                        audio_sync_sensitivity: Number(e.target.value),
                      },
                    })
                  }
                  className="w-full"
                />
              </div>
            </div>
          )}

          </div>

          <div
            className="pt-3.5 flex items-center justify-between gap-3"
            style={{ borderTop: "1px solid var(--sb-border)" }}
          >
            <span className="text-[11px] sb-muted">
              {t(lang, "修改参数后点击应用下发至设备", "Apply changes to push effect to BRB02")}
            </span>
            <button onClick={() => applyRgb(true)} className="sb-btn-primary">
              {t(lang, "应用灯效", "Apply Lighting")}
            </button>
          </div>
        </section>

        {/* LCD Screen Control Panel */}
        <section className="sb-surface p-5 space-y-5 flex flex-col justify-between">
          <div className="space-y-4">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Monitor className="w-4 h-4" style={{ color: "var(--sb-muted)" }} />
                <h2 className="text-[14px] font-semibold">
                  {t(lang, "LCD 屏幕", "LCD Display")}
                </h2>
              </div>
              <div className="flex items-center gap-2">
                <span className="text-[11px] sb-muted">
                  {lcdOn ? t(lang, "已开启", "On") : t(lang, "已关闭", "Off")}
                </span>
                <Switch
                  checked={lcdOn}
                  label="Toggle LCD"
                  onChange={async (next) => {
                    setLcdOn(next);
                    await onSetLcd(next);
                    showToast(next ? t(lang, "已开启屏幕", "LCD On") : t(lang, "已关闭屏幕", "LCD Off"));
                  }}
                />
              </div>
            </div>

            {status.device.connected && status.device.capabilities && !status.device.capabilities.supports_lcd && (
              <div
                className="rounded-md px-3 py-2 text-[12px]"
                style={{
                  backgroundColor: "var(--sb-warn-soft)",
                  border: "1px solid var(--sb-warn-border)",
                  color: "var(--sb-warn)",
                }}
              >
                {t(
                  lang,
                  "当前连接的散热器型号不支持 LCD 屏幕显示控制，已自动跳过屏幕指令下发。",
                  "The connected cooler does not support LCD display control; LCD commands are skipped automatically.",
                )}
              </div>
            )}

            {/* Machined hardware 428x142 OLED/LCD bezel preview */}
            <div
              className="rounded-xl p-1.5"
              style={{
                backgroundColor: "var(--sb-panel-2)",
                border: "1px solid var(--sb-border-strong)",
              }}
            >
              <div
                className="rounded-lg aspect-[428/142] flex items-center justify-around px-4 relative overflow-hidden transition-opacity"
                style={{
                  backgroundColor: "#06080c",
                  border: "1px solid rgba(255, 255, 255, 0.08)",
                  boxShadow: "inset 0 0 28px rgba(0, 0, 0, 0.65)",
                  opacity: lcdOn ? 1 : 0.32,
                }}
              >
                <div
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-0"
                  style={{
                    background:
                      "linear-gradient(135deg, rgba(255,255,255,0.06) 0%, transparent 40%, transparent 72%, rgba(16,217,152,0.04) 100%)",
                  }}
                />
                <span className="sb-mono text-[9px] text-[#7a8699] absolute top-1.5 left-2.5 tracking-wider">
                  {status.device.transport_kind === "Usb" ? "USB" : "BLE"} · 428×142
                </span>
                <span className="sb-mono text-[9px] text-[#7a8699] absolute top-1.5 right-2.5 tracking-wider">
                  {activeTpl.name}
                </span>
                {activeTpl.slots.slice(0, 3).map((slot, idx) => {
                  const info = renderMetricDisplay(slot.metric);
                  return (
                    <React.Fragment key={`${slot.metric}-${idx}`}>
                      {idx > 0 && <div className="h-10 w-px bg-white/10" />}
                      <div className="text-center min-w-[76px] pt-2 relative">
                        <div
                          className="sb-mono text-[10px] tracking-widest"
                          style={{ color: info.accent ? "#10d998" : "#8896ab" }}
                        >
                          {info.label}
                        </div>
                        <div
                          className="sb-mono text-[26px] font-semibold leading-tight mt-0.5"
                          style={{
                            color: info.accent ? "#10d998" : "#f3f6fb",
                            textShadow: info.accent ? "0 0 12px rgba(16,217,152,0.4)" : "none",
                          }}
                        >
                          {info.value}
                        </div>
                        <div className="sb-mono text-[10px] text-[#7a8699]">
                          {info.sub}
                        </div>
                      </div>
                    </React.Fragment>
                  );
                })}
              </div>
            </div>

            {/* Layout Template Selector (0xC2 SetLcdShowPos) */}
            <div className="space-y-2.5 pt-1">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-[11px] font-medium sb-text-2">
                  {t(lang, "屏幕布局模板 (0xC2)", "Layout Templates (0xC2)")}
                </span>
                <div className="flex items-center gap-1">
                  <button
                    onClick={handleAddTemplate}
                    className="sb-btn-ghost !h-6 !px-1.5 text-[11px]"
                    title={t(lang, "新建模板", "New template")}
                  >
                    <Plus className="w-3 h-3" />
                  </button>
                  <button
                    onClick={handleDuplicateTemplate}
                    className="sb-btn-ghost !h-6 !px-1.5 text-[11px]"
                    title={t(lang, "复制模板", "Duplicate template")}
                  >
                    <Copy className="w-3 h-3" />
                  </button>
                  <button
                    onClick={() => {
                      setTplJsonText(JSON.stringify(activeTpl, null, 2));
                      setTplJsonErr(null);
                      setTplShareModal("export");
                    }}
                    className="sb-btn-ghost !h-6 !px-1.5 text-[11px]"
                    title={t(lang, "导出/分享模板 JSON", "Share template JSON")}
                  >
                    <Share2 className="w-3 h-3" />
                  </button>
                  <button
                    onClick={() => {
                      setTplJsonText("");
                      setTplJsonErr(null);
                      setTplShareModal("import");
                    }}
                    className="sb-btn-ghost !h-6 !px-1.5 text-[11px]"
                    title={t(lang, "导入模板 JSON", "Import template JSON")}
                  >
                    <Upload className="w-3 h-3" />
                  </button>
                  <button
                    disabled={lcdTemplates.length <= 1}
                    onClick={handleDeleteTemplate}
                    className="sb-btn-ghost !h-6 !px-1.5 text-[11px] disabled:opacity-30"
                    style={{ color: lcdTemplates.length > 1 ? "var(--sb-danger)" : undefined }}
                    title={t(lang, "删除模板", "Delete template")}
                  >
                    <Trash2 className="w-3 h-3" />
                  </button>
                </div>
              </div>

              <div className="flex flex-wrap gap-1.5">
                {lcdTemplates.map((tpl) => {
                  const active = tpl.id === activeTpl.id;
                  return (
                    <button
                      key={tpl.id}
                      onClick={() => setSelectedTplId(tpl.id)}
                      className="h-7 px-2.5 rounded-md text-[11.5px] font-medium transition-colors cursor-pointer"
                      style={
                        active
                          ? {
                              backgroundColor: "var(--sb-accent-soft)",
                              color: "var(--sb-text)",
                              border: "1px solid var(--sb-accent-border)",
                            }
                          : {
                              backgroundColor: "var(--sb-panel-2)",
                              color: "var(--sb-text-2)",
                              border: "1px solid var(--sb-border)",
                            }
                      }
                    >
                      {tpl.name}
                    </button>
                  );
                })}
              </div>

              {/* Template name + 3-slot metric selectors */}
              <div className="grid grid-cols-3 gap-2 text-[11px]">
                {activeTpl.slots.slice(0, 3).map((slot, idx) => (
                  <div key={idx} className="space-y-1">
                    <span className="sb-muted block">
                      {t(lang, `槽位 ${idx + 1}`, `Slot ${idx + 1}`)}
                    </span>
                    <SelectField
                      ariaLabel={`LCD Slot ${idx + 1}`}
                      value={slot.metric}
                      options={LCD_METRICS.map((m) => ({
                        value: m.id,
                        label: lang === "en-US" ? m.en : m.zh,
                      }))}
                      onChange={(val) =>
                        updateActiveTpl((tpl) => ({
                          ...tpl,
                          slots: tpl.slots.map((s, i) =>
                            i === idx ? { ...s, metric: val as LcdMetricKind } : s,
                          ),
                        }))
                      }
                    />
                  </div>
                ))}
              </div>

              {/* Collapsible advanced coordinate editor */}
              <div className="sb-inset px-3 py-2 space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <button
                    onClick={() => setShowAdvancedCoords((v) => !v)}
                    className="inline-flex items-center gap-1.5 text-[11px] font-medium sb-text-2 cursor-pointer"
                  >
                    {showAdvancedCoords ? (
                      <ChevronUp className="w-3.5 h-3.5" />
                    ) : (
                      <ChevronDown className="w-3.5 h-3.5" />
                    )}
                    {t(lang, "高级坐标 (X / Y / Flag)", "Advanced Coordinates (X / Y / Flag)")}
                  </button>
                  {showAdvancedCoords && (
                    <button
                      onClick={() =>
                        updateActiveTpl((tpl) => ({
                          ...tpl,
                          flag: 0,
                          slots: tpl.slots.map((s, i) => ({
                            ...s,
                            x: LCD_DEFAULT_SLOT_X[i] ?? LCD_DEFAULT_SLOT_X[2],
                            y: LCD_DEFAULT_SLOT_Y,
                          })),
                        }))
                      }
                      className="inline-flex items-center gap-1 text-[10.5px] sb-muted hover:opacity-100 cursor-pointer"
                    >
                      <RotateCcw className="w-3 h-3" />
                      {t(lang, "重置默认坐标", "Reset Coords")}
                    </button>
                  )}
                </div>

                {showAdvancedCoords && (
                  <div className="space-y-2 pt-1 text-[11px]">
                    <div className="grid grid-cols-2 gap-2">
                      <label className="space-y-0.5">
                        <span className="sb-muted block">{t(lang, "模板名称", "Name")}</span>
                        <input
                          value={activeTpl.name}
                          onChange={(e) =>
                            updateActiveTpl((tpl) => ({ ...tpl, name: e.target.value }))
                          }
                          className="sb-input !h-7 !text-[11px]"
                        />
                      </label>
                      <label className="space-y-0.5">
                        <span className="sb-muted block">Flag (0–255)</span>
                        <input
                          type="number"
                          min={0}
                          max={255}
                          value={activeTpl.flag}
                          onChange={(e) =>
                            updateActiveTpl((tpl) => ({
                              ...tpl,
                              flag: Math.max(0, Math.min(255, Number(e.target.value) || 0)),
                            }))
                          }
                          className="sb-input !h-7 sb-mono !text-[11px]"
                        />
                      </label>
                    </div>
                    {activeTpl.slots.slice(0, 3).map((slot, idx) => (
                      <div key={idx} className="grid grid-cols-[54px_1fr_1fr] gap-2 items-center">
                        <span className="sb-mono sb-muted">S{idx + 1}</span>
                        <label className="flex items-center gap-1.5">
                          <span className="sb-muted">X</span>
                          <input
                            type="number"
                            min={0}
                            max={428}
                            value={slot.x}
                            onChange={(e) => {
                              const x = Math.max(0, Math.min(428, Number(e.target.value) || 0));
                              updateActiveTpl((tpl) => ({
                                ...tpl,
                                slots: tpl.slots.map((s, i) =>
                                  i === idx ? ({ ...s, x } as LcdSlotConfig) : s,
                                ),
                              }));
                            }}
                            className="sb-input !h-7 sb-mono !text-[11px]"
                          />
                        </label>
                        <label className="flex items-center gap-1.5">
                          <span className="sb-muted">Y</span>
                          <input
                            type="number"
                            min={0}
                            max={142}
                            value={slot.y}
                            onChange={(e) => {
                              const y = Math.max(0, Math.min(142, Number(e.target.value) || 0));
                              updateActiveTpl((tpl) => ({
                                ...tpl,
                                slots: tpl.slots.map((s, i) =>
                                  i === idx ? ({ ...s, y } as LcdSlotConfig) : s,
                                ),
                              }));
                            }}
                            className="sb-input !h-7 sb-mono !text-[11px]"
                          />
                        </label>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              <div className="flex justify-end">
                <button
                  onClick={handleApplyLcdLayout}
                  className="sb-btn-primary !h-8 !px-3.5 text-[12px]"
                >
                  {t(lang, "应用布局到屏幕", "Apply Layout")}
                </button>
              </div>
            </div>
          </div>

          <div className="space-y-3 text-[12px]">
            <div
              className="sb-inset h-11 px-3.5 flex items-center justify-between gap-3 cursor-pointer"
              onClick={() =>
                onSaveConfig({
                  ...config,
                  general: {
                    ...config.general,
                    lcd_push_enabled: !config.general.lcd_push_enabled,
                  },
                })
              }
            >
              <span>{t(lang, "自动推送硬件遥测到屏幕", "Push live telemetry to LCD")}</span>
              <div onClick={(e) => e.stopPropagation()} className="flex items-center">
                <Switch
                  checked={config.general.lcd_push_enabled}
                  onChange={(checked) =>
                    onSaveConfig({
                      ...config,
                      general: { ...config.general, lcd_push_enabled: checked },
                    })
                  }
                  label={t(lang, "自动推送硬件遥测到屏幕", "Push live telemetry to LCD")}
                />
              </div>
            </div>
            <div className="sb-inset px-3.5 py-2.5 space-y-1.5">
              <div className="flex justify-between text-[11px]">
                <span className="sb-text-2">{t(lang, "刷新间隔", "Push Interval")}</span>
                <span className="sb-mono">
                  {(config.general.lcd_push_interval_ms / 1000).toFixed(1)}s
                </span>
              </div>
              <input
                type="range"
                min={1000}
                max={10000}
                step={500}
                value={config.general.lcd_push_interval_ms}
                onChange={(e) =>
                  onSaveConfig({
                    ...config,
                    general: {
                      ...config.general,
                      lcd_push_interval_ms: Number(e.target.value),
                    },
                  })
                }
                className="w-full"
              />
            </div>
          </div>
        </section>
      </div>

      {/* Custom LCD Wallpaper Cropper & Uploader (428x142 RGB565 BE) */}
      <section className="sb-surface p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <ImagePlus className="w-4 h-4" style={{ color: "var(--sb-muted)" }} />
            <h2 className="text-[14px] font-semibold">
              {t(lang, "自定义 LCD 壁纸 / 屏保图", "Custom LCD Wallpaper")}
            </h2>
            <span
              className="sb-mono text-[10px] sb-muted px-1.5 py-0.5 rounded"
              style={{
                backgroundColor: "var(--sb-panel-2)",
                border: "1px solid var(--sb-border)",
              }}
            >
              428×142 · RGB565
            </span>
          </div>
          <label className="sb-btn-secondary cursor-pointer !h-8 text-[12px]">
            <Upload className="w-3.5 h-3.5" />
            {t(lang, "选择图片", "Choose Image")}
            <input
              type="file"
              accept="image/png,image/jpeg,image/webp,image/bmp"
              onChange={handleSelectWallpaper}
              className="sr-only"
            />
          </label>
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-[1fr_280px] gap-4 items-start">
          <div className="space-y-2">
            <div
              className="rounded-md overflow-hidden relative flex items-center justify-center"
              style={{
                backgroundColor: "#080a0d",
                border: "1px solid var(--sb-border-strong)",
              }}
            >
              <canvas
                ref={canvasRef}
                width={LCD_W}
                height={LCD_H}
                className="w-full h-auto block select-none"
                style={{ cursor: wpImage ? "grab" : "default" }}
                onPointerDown={(e) => {
                  if (!wpImage) return;
                  e.currentTarget.setPointerCapture(e.pointerId);
                  setWpDragging({
                    x: e.clientX,
                    y: e.clientY,
                    ox: wpOffsetX,
                    oy: wpOffsetY,
                  });
                }}
                onPointerMove={(e) => {
                  if (!wpDragging) return;
                  const rect = e.currentTarget.getBoundingClientRect();
                  const sx = LCD_W / rect.width;
                  const sy = LCD_H / rect.height;
                  setWpOffsetX(wpDragging.ox + (e.clientX - wpDragging.x) * sx);
                  setWpOffsetY(wpDragging.oy + (e.clientY - wpDragging.y) * sy);
                }}
                onPointerUp={() => setWpDragging(null)}
                onPointerLeave={() => setWpDragging(null)}
              />
              {!wpImage && (
                <span className="absolute text-[12px] text-[#6c7584] pointer-events-none">
                  {t(lang, "请选择 PNG / JPG / WebP / BMP 图片并拖动裁剪为 428×142", "Select an image to crop & pan into 428×142")}
                </span>
              )}
            </div>

            {status.wallpaper_upload && (status.wallpaper_upload.uploading || status.wallpaper_upload.last_error || status.wallpaper_upload.last_success_ms) && (
              <div className="sb-inset p-3 space-y-1.5 text-[11.5px]">
                <div className="flex justify-between sb-mono">
                  <span>
                    {status.wallpaper_upload.uploading
                      ? t(lang, "正在分片上传 (0xA4:0xC6)...", "Uploading frames...")
                      : status.wallpaper_upload.last_error
                        ? t(lang, "上传失败", "Upload failed")
                        : t(lang, "上传完成", "Upload complete")}
                  </span>
                  <span>
                    {status.wallpaper_upload.sent_frames} / {status.wallpaper_upload.total_frames}
                  </span>
                </div>
                <div
                  className="h-1.5 rounded-full overflow-hidden"
                  style={{ backgroundColor: "var(--sb-track)" }}
                >
                  <div
                    className="h-full rounded-full transition-all"
                    style={{
                      width: `${
                        status.wallpaper_upload.total_frames > 0
                          ? Math.min(
                              100,
                              Math.round(
                                (status.wallpaper_upload.sent_frames /
                                  status.wallpaper_upload.total_frames) *
                                  100,
                              ),
                            )
                          : 0
                      }%`,
                      backgroundColor: status.wallpaper_upload.last_error
                        ? "var(--sb-danger)"
                        : "var(--sb-accent)",
                    }}
                  />
                </div>
                {status.wallpaper_upload.last_error && (
                  <p className="text-[11px]" style={{ color: "var(--sb-danger)" }}>
                    {status.wallpaper_upload.last_error}
                  </p>
                )}
              </div>
            )}

            {wpErr && (
              <p className="text-[11.5px]" style={{ color: "var(--sb-danger)" }}>
                {wpErr}
              </p>
            )}
          </div>

          <div className="sb-inset p-4 space-y-3 text-[12px]">
            <div className="space-y-1">
              <div className="flex justify-between text-[11px]">
                <span className="sb-text-2">{t(lang, "缩放", "Zoom")}</span>
                <span className="sb-mono">{wpZoom.toFixed(2)}×</span>
              </div>
              <input
                type="range"
                min={1}
                max={3}
                step={0.05}
                value={wpZoom}
                disabled={!wpImage}
                onChange={(e) => setWpZoom(Number(e.target.value))}
                className="w-full"
              />
            </div>

            <div className="space-y-1">
              <span className="text-[11px] sb-text-2 block">{t(lang, "槽位 (Slot)", "Image Slot")}</span>
              <SelectField
                value={String(wpSlot)}
                options={[
                  { value: "0", label: "Slot 0" },
                  { value: "1", label: "Slot 1" },
                  { value: "2", label: "Slot 2" },
                ]}
                onChange={(v) => setWpSlot(Number(v))}
              />
            </div>

            <div className="flex items-center gap-2 pt-1">
              <button
                type="button"
                disabled={!wpImage}
                onClick={() => {
                  setWpZoom(1.0);
                  setWpOffsetX(0);
                  setWpOffsetY(0);
                }}
                className="sb-btn-secondary flex-1 !h-8 text-[11.5px] disabled:opacity-40"
              >
                <RotateCcw className="w-3 h-3" />
                {t(lang, "适应", "Fit")}
              </button>
              <button
                type="button"
                disabled={!wpImage || !status.device.connected || !!status.wallpaper_upload?.uploading}
                onClick={handleUploadWallpaper}
                className="sb-btn-primary flex-1 !h-8 text-[11.5px] disabled:opacity-40"
              >
                {t(lang, "上传壁纸", "Upload")}
              </button>
            </div>
            <p className="text-[10.5px] sb-muted leading-relaxed">
              {t(
                lang,
                "使用 0xC4 + 0xA4:0xC6 分片上传（约 2096 包，121,552 字节），建议通过 USB 有线传输。",
                "Uses 0xC4 + 0xA4:0xC6 chunked frames (121,552B). USB connection recommended.",
              )}
            </p>
          </div>
        </div>
      </section>

      {/* BRB03 Decorative Strip & Gear Indicator Lights (0x17 / 0x19) */}
      {status.device.model === "Brb03" && (
        <section className="sb-surface p-5 space-y-4">
          <div className="flex items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              <Sparkles className="w-4 h-4" style={{ color: "var(--sb-accent)" }} />
              <h2 className="text-[14px] font-semibold">
                {t(lang, "BRB03 装饰灯与档位灯", "BRB03 Decorative & Gear Lights")}
              </h2>
            </div>
            <span className="sb-mono text-[10px] sb-muted px-1.5 py-0.5 rounded" style={{ backgroundColor: "var(--sb-panel-2)", border: "1px solid var(--sb-border)" }}>
              0x17 / 0x19
            </span>
          </div>

          <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
            <div className="sb-inset p-4 space-y-3">
              <div className="flex items-center justify-between">
                <span className="text-[12.5px] font-medium">
                  {t(lang, "装饰灯带 (0x17)", "Decorative Strip (0x17)")}
                </span>
                <span className="sb-mono text-[11px] sb-text-2">{decoHex}</span>
              </div>
              <div className="grid grid-cols-3 gap-2 text-[12px]">
                <label className="space-y-1">
                  <span className="text-[11px] sb-text-2 block">{t(lang, "灯区", "Zone")}</span>
                  <input
                    type="number"
                    min={0}
                    max={4}
                    value={decoZone}
                    onChange={(e) => setDecoZone(Number(e.target.value) || 0)}
                    className="sb-input !h-8 sb-mono"
                  />
                </label>
                <div className="col-span-2 space-y-1">
                  <span className="text-[11px] sb-text-2 block">{t(lang, "模式", "Mode")}</span>
                  <SelectField
                    value={String(decoMode)}
                    options={[
                      { value: "0", label: t(lang, "关闭", "Off") },
                      { value: "1", label: t(lang, "常亮", "Steady") },
                      { value: "2", label: t(lang, "呼吸", "Breathing") },
                      { value: "3", label: t(lang, "流光", "Flow") },
                    ]}
                    onChange={(v) => setDecoMode(Number(v))}
                  />
                </div>
              </div>
              <div className="grid grid-cols-2 gap-3 text-[11px]">
                <div className="space-y-1">
                  <div className="flex justify-between">
                    <span className="sb-text-2">{t(lang, "亮度", "Brightness")}</span>
                    <span className="sb-mono">{decoBrightness}%</span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={100}
                    value={decoBrightness}
                    onChange={(e) => setDecoBrightness(Number(e.target.value))}
                    className="w-full"
                  />
                </div>
                <div className="space-y-1">
                  <div className="flex justify-between">
                    <span className="sb-text-2">{t(lang, "速度", "Speed")}</span>
                    <span className="sb-mono">{decoSpeed}</span>
                  </div>
                  <input
                    type="range"
                    min={1}
                    max={100}
                    value={decoSpeed}
                    onChange={(e) => setDecoSpeed(Number(e.target.value))}
                    className="w-full"
                  />
                </div>
              </div>
              <div className="flex items-center justify-between gap-2 pt-1">
                <div className="flex items-center gap-1.5">
                  {COLOR_PRESETS.slice(0, 4).map((c) => (
                    <button
                      key={c}
                      onClick={() => setDecoHex(c)}
                      className="w-6 h-6 rounded cursor-pointer"
                      style={{
                        backgroundColor: c,
                        border:
                          decoHex.toUpperCase() === c.toUpperCase()
                            ? "2px solid var(--sb-text)"
                            : "1px solid var(--sb-border)",
                      }}
                      aria-label={`Decorative ${c}`}
                    />
                  ))}
                  <input
                    type="color"
                    value={decoHex}
                    onChange={(e) => setDecoHex(e.target.value.toUpperCase())}
                    className="w-6 h-6 rounded cursor-pointer bg-transparent"
                  />
                </div>
                <button
                  className="sb-btn-primary !h-7 !px-3 text-[11px]"
                  onClick={async () => {
                    const [r, g, b] = hexToRgb(decoHex);
                    await api.setDecorativeLight({
                      zone: decoZone,
                      mode: decoMode,
                      sub_mode: 0,
                      extra: 0,
                      brightness: decoBrightness,
                      param: 0,
                      speed: decoSpeed,
                      r,
                      g,
                      b,
                    });
                    showToast(t(lang, "已应用装饰灯", "Decorative light applied"));
                  }}
                >
                  {t(lang, "应用装饰灯", "Apply Strip")}
                </button>
              </div>
            </div>

            <div className="sb-inset p-4 space-y-3">
              <div className="flex items-center justify-between">
                <span className="text-[12.5px] font-medium">
                  {t(lang, "档位指示灯 (0x19)", "Gear Indicator Light (0x19)")}
                </span>
                <span className="sb-mono text-[11px] sb-text-2">{gearHex}</span>
              </div>
              <div className="grid grid-cols-2 gap-2 text-[12px]">
                <div className="space-y-1">
                  <span className="text-[11px] sb-text-2 block">{t(lang, "档位", "Gear")}</span>
                  <SelectField
                    value={String(gearIdx)}
                    options={[
                      { value: "1", label: t(lang, "1 档 低噪", "Gear 1") },
                      { value: "2", label: t(lang, "2 档 平衡", "Gear 2") },
                      { value: "3", label: t(lang, "3 档 强效", "Gear 3") },
                      { value: "4", label: t(lang, "4 档 超频", "Gear 4") },
                    ]}
                    onChange={(v) => setGearIdx(Number(v))}
                  />
                </div>
                <div className="space-y-1">
                  <span className="text-[11px] sb-text-2 block">{t(lang, "模式", "Mode")}</span>
                  <SelectField
                    value={String(gearMode)}
                    options={[
                      { value: "0", label: t(lang, "关闭", "Off") },
                      { value: "1", label: t(lang, "常亮", "Steady") },
                      { value: "2", label: t(lang, "呼吸", "Breathing") },
                    ]}
                    onChange={(v) => setGearMode(Number(v))}
                  />
                </div>
              </div>
              <div className="space-y-1 text-[11px]">
                <div className="flex justify-between">
                  <span className="sb-text-2">{t(lang, "亮度", "Brightness")}</span>
                  <span className="sb-mono">{gearBrightness}%</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={100}
                  value={gearBrightness}
                  onChange={(e) => setGearBrightness(Number(e.target.value))}
                  className="w-full"
                />
              </div>
              <div className="flex items-center justify-between gap-2 pt-1">
                <div className="flex items-center gap-1.5">
                  {COLOR_PRESETS.slice(0, 4).map((c) => (
                    <button
                      key={c}
                      onClick={() => setGearHex(c)}
                      className="w-6 h-6 rounded cursor-pointer"
                      style={{
                        backgroundColor: c,
                        border:
                          gearHex.toUpperCase() === c.toUpperCase()
                            ? "2px solid var(--sb-text)"
                            : "1px solid var(--sb-border)",
                      }}
                      aria-label={`Gear ${c}`}
                    />
                  ))}
                  <input
                    type="color"
                    value={gearHex}
                    onChange={(e) => setGearHex(e.target.value.toUpperCase())}
                    className="w-6 h-6 rounded cursor-pointer bg-transparent"
                  />
                </div>
                <button
                  className="sb-btn-primary !h-7 !px-3 text-[11px]"
                  onClick={async () => {
                    const [r, g, b] = hexToRgb(gearHex);
                    await api.setGearLight({
                      gear: gearIdx,
                      mode: gearMode,
                      brightness: gearBrightness,
                      param: 0,
                      r,
                      g,
                      b,
                    });
                    showToast(t(lang, "已应用档位灯", "Gear light applied"));
                  }}
                >
                  {t(lang, "应用档位灯", "Apply Gear")}
                </button>
              </div>
            </div>
          </div>
        </section>
      )}

      {/* LCD Template JSON Export / Import Modal */}
      {tplShareModal && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center p-4 sb-modal-backdrop"
          onClick={() => setTplShareModal(null)}
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-label={
              tplShareModal === "export"
                ? t(lang, "分享 LCD 布局模板", "Share LCD Template")
                : t(lang, "导入 LCD 布局模板", "Import LCD Template")
            }
            className="w-full max-w-lg sb-modal-panel p-5 space-y-3"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between">
              <h3 className="text-[15px] font-semibold">
                {tplShareModal === "export"
                  ? t(lang, "分享 LCD 布局模板", "Share LCD Template")
                  : t(lang, "导入 LCD 布局模板", "Import LCD Template")}
              </h3>
              <button
                onClick={() => setTplShareModal(null)}
                className="sb-btn-ghost !w-7 !h-7 !p-0"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
            <textarea
              value={tplJsonText}
              onChange={(e) => setTplJsonText(e.target.value)}
              readOnly={tplShareModal === "export"}
              rows={10}
              placeholder='{"id":"custom","name":"My Layout","flag":0,"slots":[...]}'
              className="sb-input !h-auto py-2 sb-mono !text-[11px]"
            />
            {tplJsonErr && (
              <p className="text-[11.5px]" style={{ color: "var(--sb-danger)" }}>
                {tplJsonErr}
              </p>
            )}
            <div className="flex justify-end gap-2">
              {tplShareModal === "export" ? (
                <>
                  <button
                    className="sb-btn-secondary"
                    onClick={() => {
                      const blob = new Blob([tplJsonText], { type: "application/json" });
                      const url = URL.createObjectURL(blob);
                      const a = document.createElement("a");
                      a.href = url;
                      a.download = `lcd-template-${activeTpl.id}.json`;
                      a.click();
                      URL.revokeObjectURL(url);
                    }}
                  >
                    <Download className="w-3.5 h-3.5" />
                    {t(lang, "下载 JSON", "Download")}
                  </button>
                  <button
                    className="sb-btn-primary"
                    onClick={() => {
                      navigator.clipboard?.writeText(tplJsonText).catch(() => {});
                      showToast(t(lang, "已复制模板 JSON", "Copied template JSON"));
                    }}
                  >
                    <Copy className="w-3.5 h-3.5" />
                    {t(lang, "复制", "Copy")}
                  </button>
                </>
              ) : (
                <button
                  className="sb-btn-primary"
                  onClick={async () => {
                    try {
                      const parsed = JSON.parse(tplJsonText) as LcdLayoutTemplate;
                      if (!parsed.name || !Array.isArray(parsed.slots) || parsed.slots.length === 0) {
                        throw new Error(t(lang, "模板缺少 name 或 slots 字段", "Invalid template JSON"));
                      }
                      const id = lcdTemplates.some((x) => x.id === parsed.id)
                        ? `tpl-${Date.now()}`
                        : parsed.id || `tpl-${Date.now()}`;
                      const nextTpl: LcdLayoutTemplate = {
                        id,
                        name: parsed.name,
                        flag: typeof parsed.flag === "number" ? parsed.flag : 0,
                        slots: parsed.slots.slice(0, 3),
                      };
                      await onSaveConfig({
                        ...config,
                        active_lcd_template_id: id,
                        lcd_templates: [...lcdTemplates, nextTpl],
                      });
                      setSelectedTplId(id);
                      setTplShareModal(null);
                      showToast(t(lang, "已导入 LCD 模板", "LCD template imported"));
                    } catch (e) {
                      setTplJsonErr(e instanceof Error ? e.message : String(e));
                    }
                  }}
                >
                  {t(lang, "导入并选中", "Import")}
                </button>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
