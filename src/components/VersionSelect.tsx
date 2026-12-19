import { useState } from "react";
import { motion, AnimatePresence } from "framer-motion";
import { ChevronDown, Check, ShieldAlert, Download } from "lucide-react";
import type { RankedBuild } from "../lib/types";
import { cn } from "./ui";
import { useClickOutside } from "./Modal";

export function VersionSelect({
  builds,
  selectedId,
  disabled,
  onSelect,
  onDownload,
}: {
  builds: RankedBuild[];
  selectedId: number | null;
  disabled?: boolean;
  onSelect: (buildId: number) => void;
  onDownload?: (buildId: number) => void;
}) {
  const [open, setOpen] = useState(false);
  const ref = useClickOutside<HTMLDivElement>(() => setOpen(false));
  const selected = builds.find((b) => b.build.id === selectedId) ?? builds[0];

  if (builds.length === 0) {
    return (
      <div className="flex h-9 items-center rounded-md border border-line bg-surface px-3 text-[13px] text-faint">
        No trainer builds in the catalog yet
      </div>
    );
  }

  const headline = selected
    ? selected.recommended
      ? `Recommended · ${selected.label}`
      : selected.label
    : "Select a build";

  return (
    <div ref={ref} className="relative">
      <button
        type="button"
        disabled={disabled || builds.length < 2}
        onClick={() => setOpen((v) => !v)}
        className="flex h-9 w-full items-center justify-between gap-2 rounded-md border border-line2 bg-surface px-3 text-left text-[13px] transition-colors hover:bg-surface2 disabled:cursor-default disabled:opacity-80"
        aria-haspopup="listbox"
        aria-expanded={open}
      >
        <span className="min-w-0">
          <span className="block truncate font-medium text-fg">{headline}</span>
        </span>
        <span className="flex shrink-0 items-center gap-1.5">
          {selected ? (
            <span className="font-mono text-[11px] text-faint">{selected.score}</span>
          ) : null}
          <ChevronDown
            size={14}
            className={cn("text-dim transition-transform", open && "rotate-180")}
          />
        </span>
      </button>

      <AnimatePresence>
        {open ? (
          <motion.ul
            initial={{ opacity: 0, y: -2 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -2 }}
            transition={{ duration: 0.12 }}
            role="listbox"
            className="absolute left-0 right-0 top-full z-30 mt-1 max-h-72 overflow-y-auto rounded-[10px] border border-line2 bg-raised p-1 shadow-2xl"
          >
            {builds.map((r) => {
              const isSel = selected && r.build.id === selected.build.id;
              return (
                <li key={r.build.id}>
                  <div
                    className={cn(
                      "flex items-center gap-2 rounded-md px-2 py-1.5",
                      isSel ? "bg-surface2" : "hover:bg-surface",
                    )}
                  >
                    <button
                      type="button"
                      role="option"
                      aria-selected={isSel}
                      disabled={disabled}
                      onClick={() => {
                        onSelect(r.build.id);
                        setOpen(false);
                      }}
                      className="min-w-0 flex-1 text-left"
                    >
                      <span className="flex items-center gap-1.5">
                        <span className="truncate text-[13px] font-medium text-fg">
                          {r.label}
                        </span>
                        {r.recommended ? (
                          <span className="shrink-0 rounded bg-accent/20 px-1 py-px text-[10px] font-semibold text-accent">
                            Recommended
                          </span>
                        ) : null}
                      </span>
                      <span className="block truncate text-[11px] text-faint">
                        {r.build.kind.replace("_", " ")} ·{" "}
                        {r.build.version_range ?? "latest"}
                        {r.build.release_date ? ` · ${r.build.release_date}` : ""}
                      </span>
                    </button>
                    <span className="shrink-0 font-mono text-[11px] text-faint">
                      {r.score}
                    </span>
                    {isSel ? <Check size={13} className="shrink-0 text-accent" /> : null}
                    {onDownload ? (
                      <button
                        type="button"
                        title="Download this build to the cache"
                        aria-label="Download build"
                        onClick={() => onDownload(r.build.id)}
                        className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded text-dim hover:bg-surface2 hover:text-fg"
                      >
                        <Download size={13} />
                      </button>
                    ) : null}
                  </div>
                </li>
              );
            })}
          </motion.ul>
        ) : null}
      </AnimatePresence>
    </div>
  );
}

export function AntiCheatBanner({ reason }: { reason: string | null }) {
  if (!reason) return null;
  return (
    <div className="flex items-start gap-2.5 rounded-[10px] border border-danger/30 bg-danger/10 px-3 py-2.5">
      <ShieldAlert size={16} className="mt-px shrink-0 text-danger" />
      <div className="min-w-0">
        <p className="text-[13px] font-medium text-danger">Attach blocked</p>
        <p className="text-[12px] leading-snug text-dim">{reason}</p>
      </div>
    </div>
  );
}

export function MismatchBanner({ label }: { label: string }) {
  return (
    <div className="rounded-[10px] border border-warn/30 bg-warn/10 px-3 py-2.5">
      <p className="text-[13px] font-medium text-warn">Version mismatch — {label}</p>
      <p className="mt-0.5 text-[12px] leading-snug text-dim">
        The selected trainer was not built for this game executable. You can still
        attach it, but options may do nothing or crash the game.
      </p>
    </div>
  );
}
