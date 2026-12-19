import { useEffect, useState } from "react";
import type { ActiveOptionView } from "../lib/types";
import { cn, HotkeyChip, Toggle } from "./ui";

/**
 * One live trainer option. Toggle/number/slider are driven through the Rust
 * engine (hotkey pulse for standalone trainers, AOB write for native ones).
 * Slider values commit on release so a drag does not spam the game process.
 */
export function OptionRow({
  option,
  disabled,
  onToggle,
  onSetValue,
}: {
  option: ActiveOptionView;
  disabled?: boolean;
  onToggle: (id: string) => void;
  onSetValue: (id: string, value: number) => void;
}) {
  const [draft, setDraft] = useState<number | null>(null);
  useEffect(() => {
    setDraft(null);
  }, [option.value, option.active]);

  const value = draft ?? option.value;
  const isSlider = option.kind === "slider" || option.kind === "number";
  const min = 0;
  const max = 100;
  const fill = Math.max(0, Math.min(100, ((value - min) / (max - min)) * 100));

  return (
    <div className="flex min-h-[44px] items-center gap-3 border-b border-line px-3 py-2 last:border-b-0">
      <div className="min-w-0 flex-1">
        <p className="truncate text-[13px] font-medium text-fg">{option.label}</p>
        <p className="text-[11px] text-faint">
          {option.kind === "slider"
            ? isSliderLabel(option.label)
              ? "Multiplier"
              : "Value"
            : option.kind === "number"
              ? "Set value"
              : option.kind === "submenu"
                ? "Submenu"
                : "Toggle"}
        </p>
      </div>

      {isSlider ? (
        <div className="flex w-44 shrink-0 items-center gap-2">
          <input
            type="range"
            className="unimod-range w-full"
            style={{ "--fill": `${fill}%` } as React.CSSProperties}
            min={min}
            max={max}
            step={option.kind === "slider" ? 0.5 : 1}
            value={value}
            disabled={disabled}
            aria-label={option.label}
            onChange={(e) => setDraft(Number(e.target.value))}
            onMouseUp={(e) => {
              const v = Number((e.target as HTMLInputElement).value);
              if (v !== option.value) onSetValue(option.id, v);
              setDraft(null);
            }}
            onTouchEnd={(e) => {
              const v = Number((e.target as HTMLInputElement).value);
              if (v !== option.value) onSetValue(option.id, v);
              setDraft(null);
            }}
            onKeyUp={(e) => {
              const v = Number((e.target as HTMLInputElement).value);
              if (v !== option.value) onSetValue(option.id, v);
              setDraft(null);
            }}
          />
          <span className="w-10 shrink-0 text-right font-mono text-[12px] text-dim">
            {Number.isInteger(value) ? value : value.toFixed(1)}
          </span>
        </div>
      ) : (
        <Toggle
          checked={option.active}
          disabled={disabled}
          ariaLabel={option.label}
          onChange={() => onToggle(option.id)}
        />
      )}

      <HotkeyChip value={option.hotkey} />
      <span
        className={cn(
          "hidden w-14 shrink-0 text-right text-[11px] font-medium sm:block",
          option.active ? "text-ok" : "text-faint",
        )}
      >
        {option.active ? (isSlider ? "Set" : "On") : "Off"}
      </span>
    </div>
  );
}

function isSliderLabel(label: string): boolean {
  const l = label.toLowerCase();
  return l.includes("multiplier") || l.includes("speed") || l.includes("edit");
}
