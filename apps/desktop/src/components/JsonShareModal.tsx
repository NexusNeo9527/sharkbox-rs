import React, { useEffect, useState } from "react";
import { Check, Copy, Download, Upload } from "lucide-react";
import { t } from "../lib/i18n";
import { Modal } from "./ui";

interface Props {
  open: boolean;
  mode: "export" | "import";
  title: string;
  lang: string;
  value: string;
  onChangeValue?: (v: string) => void;
  placeholder?: string;
  description?: string;
  downloadFilename?: string;
  error?: string | null;
  importButtonLabel?: string;
  onImport?: () => Promise<void> | void;
  onClose: () => void;
}

export const JsonShareModal: React.FC<Props> = ({
  open,
  mode,
  title,
  lang,
  value,
  onChangeValue,
  placeholder,
  description,
  downloadFilename = "export.json",
  error,
  importButtonLabel,
  onImport,
  onClose,
}) => {
  const [copied, setCopied] = useState(false);
  const [localErr, setLocalErr] = useState<string | null>(null);

  useEffect(() => {
    if (!open) {
      setCopied(false);
      setLocalErr(null);
    }
  }, [open]);

  const handleCopy = async () => {
    setLocalErr(null);
    try {
      await navigator.clipboard.writeText(value);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      setLocalErr(t(lang, "复制失败，请手动全选复制", "Copy failed — please select and copy manually"));
    }
  };

  const handleDownload = () => {
    const blob = new Blob([value], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = downloadFilename;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  };

  const shownErr = error || localErr;

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={title}
      maxWidthClass="max-w-lg"
      closeLabel={t(lang, "关闭", "Close")}
    >
      <div className="space-y-3">
        {mode === "import" && (
          <div className="flex flex-wrap justify-between items-center gap-2 text-[11.5px] sb-muted">
            <span>
              {description ?? t(lang, "粘贴 JSON 或从文件读取", "Paste JSON or load from file")}
            </span>
            <label className="sb-btn-secondary !h-7 text-[11px] cursor-pointer">
              <Upload className="w-3 h-3" />
              {t(lang, "选择文件", "Load File")}
              <input
                type="file"
                accept=".json"
                className="hidden"
                onChange={async (e) => {
                  const f = e.target.files?.[0];
                  e.target.value = "";
                  if (!f || !onChangeValue) return;
                  try {
                    onChangeValue(await f.text());
                    setLocalErr(null);
                  } catch (err) {
                    setLocalErr(err instanceof Error ? err.message : String(err));
                  }
                }}
              />
            </label>
          </div>
        )}

        <textarea
          readOnly={mode === "export"}
          rows={11}
          value={value}
          onChange={
            mode === "import" && onChangeValue
              ? (e) => onChangeValue(e.target.value)
              : undefined
          }
          placeholder={placeholder}
          className="sb-input !h-auto py-2 sb-mono !text-[11px] leading-relaxed"
        />

        {shownErr && (
          <p className="text-[11.5px]" style={{ color: "var(--sb-danger)" }}>
            {shownErr}
          </p>
        )}

        <div className="flex justify-end gap-2 pt-1">
          {mode === "export" ? (
            <>
              <button type="button" className="sb-btn-secondary" onClick={handleDownload}>
                <Download className="w-3.5 h-3.5" />
                {t(lang, "下载 JSON", "Download")}
              </button>
              <button type="button" className="sb-btn-primary" onClick={() => void handleCopy()}>
                {copied ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
                {copied ? t(lang, "已复制", "Copied") : t(lang, "复制 JSON", "Copy")}
              </button>
            </>
          ) : (
            <>
              <button type="button" className="sb-btn-secondary" onClick={onClose}>
                {t(lang, "取消", "Cancel")}
              </button>
              <button
                type="button"
                className="sb-btn-primary"
                onClick={() => {
                  if (onImport) void onImport();
                }}
              >
                {importButtonLabel ?? t(lang, "导入", "Import")}
              </button>
            </>
          )}
        </div>
      </div>
    </Modal>
  );
};
