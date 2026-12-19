import type { AttachState } from "../lib/types";
import { cn } from "./ui";

const STATE_STYLES: Record<AttachState, { dot: string; text: string; pulse?: boolean }> = {
  attached: { dot: "bg-ok", text: "text-ok" },
  ready: { dot: "bg-ok", text: "text-ok" },
  idle: { dot: "bg-dim", text: "text-dim" },
  waiting: { dot: "bg-warn", text: "text-warn" },
  mismatch: { dot: "bg-warn", text: "text-warn" },
  blocked: { dot: "bg-danger", text: "text-danger" },
  resolving: { dot: "bg-accent", text: "text-accent", pulse: true },
  detaching: { dot: "bg-dim", text: "text-dim", pulse: true },
};

export function StatusChip({
  state,
  label,
  className,
}: {
  state: AttachState;
  label: string;
  className?: string;
}) {
  const s = STATE_STYLES[state];
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 rounded-md border border-line bg-surface px-2 py-0.5 text-[11px] font-medium leading-4",
        className,
      )}
    >
      <span className={cn("h-1.5 w-1.5 rounded-full", s.dot, s.pulse && "unimod-pulse")} />
      <span className={s.text}>{label}</span>
    </span>
  );
}

export function SourceBadge({ source }: { source: string }) {
  return (
    <span className="inline-flex items-center rounded border border-line bg-raised px-1.5 py-px text-[10px] font-semibold uppercase tracking-wide text-dim">
      {source === "fling" ? "FLiNG" : source === "gcm" ? "GCM" : source === "ct" ? ".CT" : source}
    </span>
  );
}
