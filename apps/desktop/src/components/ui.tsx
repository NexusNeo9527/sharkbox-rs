import React, { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown, X } from "lucide-react";

export interface SelectOption<T extends string = string> {
  value: T;
  label: string;
}

interface SelectFieldProps<T extends string = string> {
  value: T;
  options: SelectOption<T>[];
  onChange: (value: T) => void;
  placeholder?: string;
  className?: string;
  ariaLabel?: string;
}

export function SelectField<T extends string = string>({
  value,
  options,
  onChange,
  placeholder = "",
  className = "",
  ariaLabel,
}: SelectFieldProps<T>) {
  const [open, setOpen] = useState(false);
  const [highlightedIdx, setHighlightedIdx] = useState(-1);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const [menuStyle, setMenuStyle] = useState<React.CSSProperties>({});

  const selected = options.find((o) => o.value === value);

  useLayoutEffect(() => {
    if (!open || !triggerRef.current) return;
    const rect = triggerRef.current.getBoundingClientRect();
    const estHeight = Math.min(options.length * 34 + 10, 260);
    const spaceBelow = window.innerHeight - rect.bottom - 8;
    const flipUp = spaceBelow < estHeight && rect.top > estHeight;

    setMenuStyle({
      position: "fixed",
      left: rect.left,
      width: rect.width,
      top: flipUp ? Math.max(8, rect.top - estHeight - 4) : rect.bottom + 4,
      maxHeight: Math.min(260, Math.max(120, flipUp ? rect.top - 12 : spaceBelow)),
      zIndex: 100,
    });

    const curIdx = options.findIndex((o) => o.value === value);
    setHighlightedIdx(curIdx >= 0 ? curIdx : 0);
  }, [open, options, value]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (
        triggerRef.current?.contains(target) ||
        menuRef.current?.contains(target)
      ) {
        return;
      }
      setOpen(false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
        triggerRef.current?.focus();
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        setHighlightedIdx((prev) =>
          options.length === 0 ? -1 : (prev + 1) % options.length,
        );
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setHighlightedIdx((prev) =>
          options.length === 0 ? -1 : (prev - 1 + options.length) % options.length,
        );
      } else if (e.key === "Home") {
        e.preventDefault();
        setHighlightedIdx(options.length > 0 ? 0 : -1);
      } else if (e.key === "End") {
        e.preventDefault();
        setHighlightedIdx(options.length > 0 ? options.length - 1 : -1);
      } else if (
        (e.key === "Enter" || e.key === " ") &&
        highlightedIdx >= 0 &&
        highlightedIdx < options.length
      ) {
        e.preventDefault();
        onChange(options[highlightedIdx].value);
        setOpen(false);
        triggerRef.current?.focus();
      }
    };
    const onResize = () => setOpen(false);
    const onScroll = (e: Event) => {
      if (e.target instanceof Node && menuRef.current?.contains(e.target)) {
        return;
      }
      setOpen(false);
    };

    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("resize", onResize);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("resize", onResize);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [open, options, highlightedIdx, onChange]);

  const portalThemeClass = triggerRef.current?.closest(".theme-light")
    ? "theme-light"
    : "";

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={ariaLabel}
        onClick={() => setOpen((v) => !v)}
        onKeyDown={(e) => {
          if (!open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
            e.preventDefault();
            setOpen(true);
          }
        }}
        className={`sb-select-trigger ${open ? "is-open" : ""} ${className}`}
      >
        <span className="truncate leading-none">
          {selected ? selected.label : placeholder}
        </span>
        <ChevronDown
          className={`w-3.5 h-3.5 shrink-0 transition-transform duration-150 ${
            open ? "rotate-180" : ""
          }`}
          style={{ color: "var(--sb-muted)" }}
        />
      </button>

      {open &&
        createPortal(
          <div
            ref={menuRef}
            role="listbox"
            className={`sb-select-menu ${portalThemeClass}`}
            style={menuStyle}
          >
            {options.map((opt, idx) => {
              const active = opt.value === value;
              const highlighted = idx === highlightedIdx;
              return (
                <button
                  key={opt.value}
                  type="button"
                  role="option"
                  aria-selected={active}
                  onMouseEnter={() => setHighlightedIdx(idx)}
                  onClick={() => {
                    onChange(opt.value);
                    setOpen(false);
                    triggerRef.current?.focus();
                  }}
                  className={`sb-select-option ${active ? "is-active" : ""} ${
                    highlighted && !active ? "is-highlighted" : ""
                  }`}
                >
                  <span className="truncate">{opt.label}</span>
                  {active && (
                    <Check
                      className="w-3.5 h-3.5 shrink-0"
                      style={{ color: "var(--sb-accent)" }}
                    />
                  )}
                </button>
              );
            })}
          </div>,
          document.body,
        )}
    </>
  );
}

interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label?: string;
  disabled?: boolean;
}

export const Switch: React.FC<SwitchProps> = ({
  checked,
  onChange,
  label,
  disabled = false,
}) => {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className="sb-switch shrink-0"
      data-checked={checked ? "true" : "false"}
    >
      <span className="sb-switch-thumb" />
    </button>
  );
};

interface ModalProps {
  open: boolean;
  onClose: () => void;
  title: React.ReactNode;
  headerActions?: React.ReactNode;
  children: React.ReactNode;
  maxWidthClass?: string;
  zIndexClass?: string;
  panelClassName?: string;
  ariaLabel?: string;
  closeLabel?: string;
}

export const Modal: React.FC<ModalProps> = ({
  open,
  onClose,
  title,
  headerActions,
  children,
  maxWidthClass = "max-w-lg",
  zIndexClass = "z-50",
  panelClassName = "",
  ariaLabel,
  closeLabel = "Close",
}) => {
  const titleId = useId();
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const lightTheme =
    typeof document !== "undefined" &&
    document.documentElement.classList.contains("theme-light");

  return createPortal(
    <div
      className={`fixed inset-0 ${zIndexClass} flex items-center justify-center p-4 sb-modal-backdrop ${
        lightTheme ? "theme-light" : ""
      }`}
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={ariaLabel}
        aria-labelledby={ariaLabel ? undefined : titleId}
        className={`w-full ${maxWidthClass} max-h-[88vh] flex flex-col sb-modal-panel overflow-hidden ${panelClassName}`}
        onClick={(e) => e.stopPropagation()}
      >
        <div
          className="px-5 py-3.5 flex items-center justify-between gap-3 shrink-0"
          style={{ borderBottom: "1px solid var(--sb-border)" }}
        >
          <h3 id={titleId} className="text-[15px] font-semibold tracking-tight truncate">
            {title}
          </h3>
          <div className="flex items-center gap-1 shrink-0">
            {headerActions}
            <button
              type="button"
              onClick={onClose}
              className="sb-btn-ghost !w-7 !h-7 !p-0"
              aria-label={closeLabel}
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>
        <div className="p-5 overflow-y-auto flex-1">{children}</div>
      </div>
    </div>,
    document.body,
  );
};
