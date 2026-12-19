import { useEffect, useState } from "react";
import { Keyboard } from "lucide-react";
import { formatHotkeyChord } from "../stores/app";
import { cn } from "./ui";

export function HotkeyCaptureButton({
  value,
  onChange,
  disabled,
}: {
  value: string;
  onChange: (chord: string) => void;
  disabled?: boolean;
}) {
  const [capturing, setCapturing] = useState(false);

  useEffect(() => {
    if (!capturing) return;
    const handler = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape" && !e.ctrlKey && !e.altKey) {
        setCapturing(false);
        return;
      }
      const chord = formatHotkeyChord(e);
      if (chord) {
        onChange(chord);
        setCapturing(false);
      }
    };
    window.addEventListener("keydown", handler, true);
    return () => window.removeEventListener("keydown", handler, true);
  }, [capturing, onChange]);

  return (
    <button
      type="button"
      disabled={disabled}
      onClick={() => setCapturing(true)}
      className={cn(
        "inline-flex h-8 min-w-[132px] items-center gap-2 rounded-md border px-2.5 font-mono text-[12px] transition-colors",
        capturing
          ? "border-accent bg-accent/15 text-accent"
          : "border-line2 bg-surface text-fg hover:bg-surface2",
      )}
    >
      <Keyboard size={13} className="shrink-0 text-faint" />
      <span className="truncate">{capturing ? "Press a chord… (Esc)" : value}</span>
    </button>
  );
}
