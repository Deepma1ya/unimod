import { useEffect, useState } from "react";
import { motion, AnimatePresence } from "framer-motion";
import { ChevronsDownUp, Expand, Gamepad2, Minus, X } from "lucide-react";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";
import { api, events } from "./lib/tauri";
import type { OverlayPayload, InteractionView } from "./lib/types";
import { OptionRow } from "./components/OptionRow";
import { Spinner } from "./components/ui";
import { cn } from "./components/ui";

export function OverlayApp() {
  const [payload, setPayload] = useState<OverlayPayload | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    (async () => {
      try {
        const initial = await api.getOverlayPayload();
        if (!cancelled) setPayload(initial);
      } catch (e) {
        if (!cancelled) setError(String(e));
      }
      try {
        unlisten = await events.onOverlayPayload((p) => setPayload(p));
      } catch {
        /* events are best-effort in the overlay */
      }
    })();
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        void api.hideOverlay().catch(() => undefined);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const applyView = (v: InteractionView) => {
    setPayload((prev) => {
      if (!prev) return prev;
      const entries = prev.entries.map((entry) =>
        entry.game_id === v.game_id
          ? { ...entry, kind: v.kind, mode_label: v.mode_label, pid: v.pid, options: v.options, notes: v.notes }
          : entry,
      );
      return { ...prev, entries };
    });
  };

  const toggle = async (gameId: number, optionId: string) => {
    setBusy(true);
    try {
      applyView(await api.toggleOption(gameId, optionId));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const setValue = async (gameId: number, optionId: string, value: number) => {
    setBusy(true);
    try {
      applyView(await api.setOptionValue(gameId, optionId, value));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const openMain = async () => {
    try {
      const main = await WebviewWindow.getByLabel("main");
      await main?.show();
      await main?.setFocus();
    } catch {
      /* panel stays */
    }
    void api.hideOverlay().catch(() => undefined);
  };

  if (!payload) {
    return (
      <div className="flex h-screen items-center justify-center bg-transparent text-dim">
        {error ? (
          <p className="max-w-[280px] px-4 text-center text-[12px]">{error}</p>
        ) : (
          <Spinner className="h-5 w-5" />
        )}
      </div>
    );
  }

  if (payload.collapsed) {
    return (
      <button
        type="button"
        aria-label="Expand UNIMOD overlay"
        title="UNIMOD"
        onClick={() => void api.setOverlayCollapsed(false).catch(() => undefined)}
        className="flex h-11 w-11 items-center justify-center rounded-full border border-line2 bg-[#09090b]/85 text-[13px] font-bold text-fg shadow-2xl backdrop-blur-xl"
      >
        U
      </button>
    );
  }

  return (
    <div className="h-screen w-[340px] overflow-hidden rounded-[14px] border border-line2 bg-[#09090b]/80 shadow-2xl backdrop-blur-xl">
      <div
        data-tauri-drag-region
        className="flex h-11 select-none items-center gap-2 border-b border-line px-3"
      >
        <span className="flex h-5 w-5 items-center justify-center rounded bg-accent text-[10px] font-bold text-white">
          U
        </span>
        <span className="flex-1 truncate text-[12px] font-semibold tracking-wide text-fg">
          UNIMOD
        </span>
        <span className="text-[10px] text-faint">{payload.entries.length} attached</span>
        <button
          type="button"
          aria-label="Collapse overlay"
          title="Collapse"
          onClick={() => void api.setOverlayCollapsed(true).catch(() => undefined)}
          className="inline-flex h-6 w-6 items-center justify-center rounded text-dim hover:bg-surface2 hover:text-fg"
        >
          <Minus size={13} />
        </button>
        <button
          type="button"
          aria-label="Open UNIMOD"
          title="Open UNIMOD"
          onClick={() => void openMain()}
          className="inline-flex h-6 w-6 items-center justify-center rounded text-dim hover:bg-surface2 hover:text-fg"
        >
          <Expand size={13} />
        </button>
        <button
          type="button"
          aria-label="Hide overlay"
          title="Hide (Esc)"
          onClick={() => void api.hideOverlay().catch(() => undefined)}
          className="inline-flex h-6 w-6 items-center justify-center rounded text-dim hover:bg-surface2 hover:text-fg"
        >
          <X size={13} />
        </button>
      </div>

      <div className="max-h-[calc(100vh-44px)] overflow-y-auto">
        {payload.entries.length === 0 ? (
          <div className="flex flex-col items-center gap-2 px-4 py-10 text-center">
            <Gamepad2 size={20} className="text-faint" />
            <p className="text-[13px] font-medium text-fg">Nothing attached</p>
            <p className="text-[12px] leading-snug text-dim">
              Attach a trainer from UNIMOD and its options appear here, in game.
            </p>
          </div>
        ) : (
          payload.entries.map((entry) => (
            <section key={entry.game_id} className="border-b border-line last:border-b-0">
              <div className="flex items-center gap-2 px-3 pb-1 pt-2.5">
                <p className="min-w-0 flex-1 truncate text-[13px] font-semibold text-fg">
                  {entry.game_title}
                </p>
                <span className="shrink-0 text-[10px] text-faint">
                  {entry.mode_label} · {entry.pid}
                </span>
              </div>
              <AnimatePresence initial={false}>
                {entry.options.length === 0 ? (
                  <p className="px-3 pb-3 text-[12px] leading-snug text-dim">
                    Hotkey-driven trainer — use its own chords while attached.
                  </p>
                ) : (
                  entry.options.map((o) => (
                    <motion.div key={o.id} initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
                      <OptionRow
                        option={o}
                        disabled={busy}
                        onToggle={(id) => void toggle(entry.game_id, id)}
                        onSetValue={(id, v) => void setValue(entry.game_id, id, v)}
                      />
                    </motion.div>
                  ))
                )}
              </AnimatePresence>
              {entry.notes.length > 0 ? (
                <div className="px-3 pb-2.5">
                  {entry.notes.map((n, i) => (
                    <p key={i} className="text-[11px] leading-snug text-faint">{n}</p>
                  ))}
                </div>
              ) : null}
            </section>
          ))
        )}
        <div className="flex items-center justify-between px-3 py-2 text-[10px] text-faint">
          <button
            type="button"
            className="inline-flex items-center gap-1 hover:text-dim"
            onClick={() => void api.setOverlayCollapsed(true).catch(() => undefined)}
          >
            <ChevronsDownUp size={12} /> Collapse
          </button>
          <span className={cn(busy && "opacity-60")}>Esc hides · Alt+M toggles</span>
        </div>
      </div>
    </div>
  );
}
