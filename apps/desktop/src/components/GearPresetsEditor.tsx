import React, { useEffect, useState } from "react";
import { Check, RefreshCw, RotateCcw, Save } from "lucide-react";
import type { AppConfig, EngineStatus, GearPreset } from "../lib/types";
import { api } from "../lib/api";
import { formatGearSource, t } from "../lib/i18n";

interface Props {
  config: AppConfig;
  status: EngineStatus;
  onSaveConfig: (cfg: AppConfig) => Promise<void>;
  onSynced?: () => Promise<void>;
  compact?: boolean;
}

const FALLBACK_GEARS: GearPreset[] = [
  { gear: 1, label_zh: "低噪", label_en: "Quiet", rpm: 1200 },
  { gear: 2, label_zh: "平衡", label_en: "Balanced", rpm: 2134 },
  { gear: 3, label_zh: "强效", label_en: "High", rpm: 3067 },
  { gear: 4, label_zh: "超频", label_en: "Max", rpm: 3534 },
];

export const GearPresetsEditor: React.FC<Props> = ({
  config,
  status,
  onSaveConfig,
  onSynced,
  compact = false,
}) => {
  const lang = config.general.language;
  const profileKey = status.gear_profile_key || "default";
  const activeGears = status.effective_gears?.length
    ? status.effective_gears
    : status.device.capabilities?.gears?.length
      ? status.device.capabilities.gears
      : FALLBACK_GEARS;
  const minRpm = Math.min(
    status.device.capabilities?.min_rpm ?? 600,
    ...activeGears.map((g) => g.rpm),
  );
  const maxRpm = Math.max(
    status.device.capabilities?.max_rpm ?? 4000,
    ...activeGears.map((g) => g.rpm),
  );
  const sliderMin = Math.max(300, Math.min(minRpm, 600));
  const sliderMax = Math.max(3000, maxRpm);

  const [draft, setDraft] = useState<GearPreset[]>(activeGears);
  const [syncing, setSyncing] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const activeSig = activeGears.map((g) => `${g.gear}:${g.rpm}`).join(",");
  useEffect(() => {
    setDraft(activeGears.map((g) => ({ ...g })));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profileKey, activeSig]);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 2000);
  };

  const dirty = draft.some(
    (g, i) => activeGears[i] == null || g.rpm !== activeGears[i].rpm,
  );
  const isCustom =
    status.gear_source === "custom" ||
    Boolean(config.gear_profiles?.[profileKey]?.length);

  const handleSave = async () => {
    setErr(null);
    const sanitized = draft.map((g) => ({
      ...g,
      rpm: Math.round(Math.min(8000, Math.max(300, Number(g.rpm) || g.rpm))),
    }));
    const nextProfiles = {
      ...(config.gear_profiles ?? {}),
      [profileKey]: sanitized,
    };
    await onSaveConfig({ ...config, gear_profiles: nextProfiles });
    if (onSynced) await onSynced();
    showToast(t(lang, "已保存档位转速", "Gear RPMs saved"));
  };

  const handleSyncFirmware = async () => {
    setSyncing(true);
    setErr(null);
    try {
      const fwGears = await api.syncDeviceGears();
      setDraft(fwGears.map((g) => ({ ...g })));
      showToast(
        t(
          lang,
          "已读取设备当前 1~4 档，点击「保存档位」即可应用",
          "Loaded device gears — click Save to apply",
        ),
      );
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    } finally {
      setSyncing(false);
    }
  };

  const handleReset = async () => {
    setErr(null);
    const nextProfiles = { ...(config.gear_profiles ?? {}) };
    delete nextProfiles[profileKey];
    await onSaveConfig({ ...config, gear_profiles: nextProfiles });
    if (onSynced) await onSynced();
    showToast(t(lang, "已恢复默认档位", "Reset to default gears"));
  };

  const sourceStyle =
    status.gear_source === "custom"
      ? {
          backgroundColor: "var(--sb-warn-soft)",
          color: "var(--sb-warn)",
          border: "1px solid var(--sb-warn-border)",
        }
      : status.gear_source === "device_firmware"
        ? {
            backgroundColor: "var(--sb-accent-soft)",
            color: "var(--sb-accent)",
            border: "1px solid var(--sb-accent-border)",
          }
        : {
            backgroundColor: "var(--sb-panel-2)",
            color: "var(--sb-text-2)",
            border: "1px solid var(--sb-border)",
          };

  const inner = (
    <div className={compact ? "space-y-3" : "p-5 space-y-4"}>
      <div className="flex flex-wrap items-center justify-between gap-2.5">
        <div className="flex flex-wrap items-center gap-2 text-[12px] min-w-0">
          <span className="font-semibold">
            {t(lang, "档位转速配置", "Gear RPM Presets")}
          </span>
          <span
            className="sb-mono text-[10px] px-1.5 h-5 inline-flex items-center rounded-md sb-muted"
            style={{
              backgroundColor: "var(--sb-panel-2)",
              border: "1px solid var(--sb-border)",
            }}
          >
            {status.device.brand || profileKey}
          </span>
          <span
            className="text-[10px] px-1.5 h-5 inline-flex items-center rounded-md font-semibold"
            style={sourceStyle}
          >
            {formatGearSource(status.gear_source, lang)}
          </span>
          {toast && (
            <span
              className="inline-flex items-center gap-1 text-[11px] font-medium"
              style={{ color: "var(--sb-accent)" }}
            >
              <Check className="w-3 h-3" />
              {toast}
            </span>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {status.device.connected && (
            <button
              type="button"
              onClick={handleSyncFirmware}
              disabled={syncing}
              className="sb-btn-secondary !h-7 !px-2.5 text-[11px]"
              title={t(
                lang,
                "通过 0x26 从已连接设备读取原厂 1~4 档转速并清除自定义覆盖",
                "Read factory gear RPMs (0x26) from device",
              )}
            >
              <RefreshCw className={`w-3 h-3 ${syncing ? "animate-spin" : ""}`} />
              {t(lang, "同步原版档位", "Sync Firmware")}
            </button>
          )}
          <button
            type="button"
            onClick={handleReset}
            disabled={!isCustom}
            className="sb-btn-secondary !h-7 !px-2.5 text-[11px]"
          >
            <RotateCcw className="w-3 h-3" />
            {t(lang, "恢复默认", "Reset")}
          </button>
          <button
            type="button"
            onClick={handleSave}
            disabled={!dirty}
            className="sb-btn-primary !h-7 !px-2.5 text-[11px]"
          >
            <Save className="w-3 h-3" />
            {t(lang, "保存档位", "Save")}
          </button>
        </div>
      </div>

      {err && (
        <div
          className="rounded-lg px-3 py-2 text-[11.5px]"
          style={{
            backgroundColor: "var(--sb-danger-soft)",
            border: "1px solid var(--sb-danger-border)",
            color: "var(--sb-danger)",
          }}
        >
          {err}
        </div>
      )}

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
        {draft.map((g, idx) => {
          const isMax = idx === draft.length - 1 && draft.length >= 4;
          return (
            <div
              key={g.gear}
              className="sb-inset p-3 flex items-center gap-3 text-[12px]"
            >
              <span
                className="sb-mono text-[10.5px] font-bold w-7 h-7 rounded-md inline-flex items-center justify-center shrink-0"
                style={{
                  backgroundColor: isMax ? "var(--sb-danger-soft)" : "var(--sb-accent-soft)",
                  color: isMax ? "var(--sb-danger)" : "var(--sb-accent)",
                  border: `1px solid ${isMax ? "var(--sb-danger-border)" : "var(--sb-accent-border)"}`,
                }}
              >
                G{g.gear}
              </span>
              <span className="font-medium w-14 shrink-0 truncate">
                {t(lang, g.label_zh, g.label_en)}
              </span>
              <input
                type="range"
                min={sliderMin}
                max={sliderMax}
                step={10}
                value={Math.min(sliderMax, Math.max(sliderMin, g.rpm))}
                onChange={(e) => {
                  const rpm = Number(e.target.value);
                  setDraft((prev) =>
                    prev.map((item, i) => (i === idx ? { ...item, rpm } : item)),
                  );
                }}
                className="flex-1 min-w-0"
                aria-label={`${g.gear} ${g.label_en} RPM`}
              />
              <div className="flex items-center gap-1 shrink-0">
                <input
                  type="number"
                  min={300}
                  max={8000}
                  step={10}
                  value={g.rpm}
                  onChange={(e) => {
                    const rpm = Number(e.target.value) || 0;
                    setDraft((prev) =>
                      prev.map((item, i) => (i === idx ? { ...item, rpm } : item)),
                    );
                  }}
                  className="sb-input sb-mono !h-7 !w-[72px] text-right !text-[11.5px]"
                  aria-label={`${g.gear} ${g.label_en} RPM input`}
                />
                <span className="text-[10px] sb-muted">RPM</span>
              </div>
            </div>
          );
        })}
      </div>

      {!compact && (
        <p className="text-[11px] sb-muted leading-relaxed">
          {t(
            lang,
            "优先级：用户自定义 > 设备原版固件读取 (0x26) > 品牌默认（黑鲨 / 飞智 / 雷蛇 / 红魔 / Llano / IETS / 杰理）> 通用默认。不同品牌按各自配置独立保存。",
            "Priority: Custom > Device Firmware (0x26) > Brand Default > Universal Default. Customizations are saved separately per brand/model.",
          )}
        </p>
      )}
    </div>
  );

  if (compact) {
    return (
      <div
        className="rounded-[10px] p-3"
        style={{
          backgroundColor: "var(--sb-panel)",
          border: "1px solid var(--sb-border-strong)",
          boxShadow: "inset 0 1px 0 var(--sb-specular)",
        }}
      >
        {inner}
      </div>
    );
  }

  return <section className="sb-surface overflow-hidden">{inner}</section>;
};
