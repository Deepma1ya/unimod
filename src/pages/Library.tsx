import { useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {motion} from "framer-motion";
import { Library, Search, ScanSearch, Upload, FolderSearch, Link2 } from "lucide-react";
import { useAppStore, showError } from "../stores/app";
import { api } from "../lib/tauri";
import type { DetectedEntry } from "../lib/types";
import { LibraryCard } from "../components/GameCard";
import { EmptyState, Button, Spinner } from "../components/ui";
import { Modal } from "../components/Modal";
import { cn } from "../components/ui";

const CARD_H = 212;
const GAP = 16;

export function LibraryPage() {
  const library = useAppStore((s) => s.library);
  const booted = useAppStore((s) => s.booted);
  const setRoute = useAppStore((s) => s.setRoute);
  const refreshLibrary = useAppStore((s) => s.refreshLibrary);
  const showToast = useAppStore((s) => s.showToast);

  const [query, setQuery] = useState("");
  const [scanOpen, setScanOpen] = useState(false);
  const [detected, setDetected] = useState<DetectedEntry[] | null>(null);
  const [scanning, setScanning] = useState(false);
  const [importing, setImporting] = useState(false);
  const [bindingPath, setBindingPath] = useState<string | null>(null);

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const widthRef = useRef<HTMLDivElement | null>(null);
  const [width, setWidth] = useState(900);

  useEffect(() => {
    const el = widthRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setWidth(el.clientWidth));
    ro.observe(el);
    setWidth(el.clientWidth);
    return () => ro.disconnect();
  }, []);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return library;
    return library.filter(
      (e) =>
        e.game.title.toLowerCase().includes(q) ||
        e.binding.exe_path.toLowerCase().includes(q) ||
        (e.top_label ?? "").toLowerCase().includes(q),
    );
  }, [library, query]);

  const cols = Math.max(1, Math.floor((width + GAP) / (240 + GAP)));
  const rows = Math.ceil(filtered.length / cols);
  const virtualizer = useVirtualizer({
    count: rows,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => CARD_H + GAP,
    overscan: 2,
  });

  const attachedCount = library.filter((e) => e.state === "attached").length;
  const readyCount = library.filter((e) => e.state === "ready" || e.state === "waiting").length;
  const mismatchCount = library.filter((e) => e.state === "mismatch").length;
  const blockedCount = library.filter((e) => e.state === "blocked").length;

  const runScan = async () => {
    setScanning(true);
    try {
      const found = await api.scanInstalled();
      setDetected(found);
    } catch (e) {
      showError(e);
    } finally {
      setScanning(false);
    }
  };

  const openScan = () => {
    setScanOpen(true);
    void runScan();
  };

  const bindDetected = async (d: DetectedEntry) => {
    setBindingPath(d.exe_path);
    try {
      const b = await api.bindExe(d.game_id, d.exe_path, d.build_id);
      showToast(`Bound ${d.title}`);
      setScanOpen(false);
      await refreshLibrary();
      setRoute({ name: "game", id: b.game_id });
    } catch (e) {
      showError(e);
    } finally {
      setBindingPath(null);
    }
  };

  const importTrainer = async () => {
    setImporting(true);
    try {
      const path = await api.pickTrainerFile();
      if (!path) return;
      const outcome = await api.importLocal(path, null);
      showToast(outcome.message);
      await refreshLibrary();
      setRoute({ name: "game", id: outcome.game_id });
    } catch (e) {
      showError(e);
    } finally {
      setImporting(false);
    }
  };

  return (
    <div className="flex h-full min-w-0 flex-col">
      {/* Header */}
      <div className="flex items-center gap-3 px-5 pb-3 pt-4">
        <div className="min-w-0 flex-1">
          <h1 className="flex items-center gap-2 text-[15px] font-semibold text-fg">
            <Library size={16} className="text-dim" /> Library
          </h1>
          <p className="text-[12px] text-faint">Bound games — attach from here or open a game to drive its options.</p>
        </div>
        <div className="relative w-56 shrink-0">
          <Search size={14} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-faint" />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search library…"
            className="h-8 w-full rounded-md border border-line bg-surface pl-8 pr-2.5 text-[13px] text-fg outline-none placeholder:text-faint focus:border-line2"
          />
        </div>
        <Button variant="secondary" onClick={openScan} disabled={scanning}>
          {scanning ? <Spinner /> : <ScanSearch size={14} />} Scan installed
        </Button>
        <Button variant="primary" onClick={() => void importTrainer()} disabled={importing}>
          {importing ? <Spinner /> : <Upload size={14} />} Import trainer
        </Button>
      </div>

      {/* Stat strip */}
      <div className="mx-5 mb-3 grid grid-cols-4 gap-2">
        <Stat label="Games bound" value={library.length} />
        <Stat label="Attached" value={attachedCount} tone="text-ok" />
        <Stat label="Ready / waiting" value={readyCount} tone="text-dim" />
        <Stat
          label="Attention"
          value={mismatchCount + blockedCount}
          tone={mismatchCount + blockedCount > 0 ? "text-warn" : "text-dim"}
        />
      </div>

      <div ref={widthRef} className="min-h-0 flex-1 px-5 pb-5">
        {!booted ? (
          <div className="flex h-full items-center justify-center text-dim"><Spinner className="h-5 w-5" /></div>
        ) : filtered.length === 0 ? (
          library.length === 0 ? (
            <EmptyState
              title="No games in your library yet"
              hint="Scan for installed games, import a trainer file (.exe, .CT or .toml), or browse Discover and bind an executable to a catalog entry."
              action={
                <div className="flex gap-2">
                  <Button variant="secondary" onClick={openScan}><FolderSearch size={14} /> Scan installed</Button>
                  <Button variant="primary" onClick={() => void importTrainer()}><Upload size={14} /> Import trainer</Button>
                </div>
              }
            />
          ) : (
            <EmptyState title="No games match your search" hint="Try a different title or executable name." />
          )
        ) : (
          <div ref={scrollRef} className="h-full overflow-y-auto pr-1">
            <div
              className="relative w-full"
              style={{ height: virtualizer.getTotalSize() + CARD_H + GAP }}
            >
              {virtualizer.getVirtualItems().map((vi) => {
                const start = vi.index * cols;
                const slice = filtered.slice(start, start + cols);
                return (
                  <div
                    key={vi.key}
                    className="absolute inset-x-0"
                    style={{ transform: `translateY(${vi.start}px)` }}
                  >
                    <div
                      className="grid pb-4"
                      style={{
                        gridTemplateColumns: `repeat(${cols}, minmax(240px, 1fr))`,
                        gap: GAP,
                      }}
                    >
                      {slice.map((entry) => (
                        <LibraryCard
                          key={entry.game.id}
                          entry={entry}
                          onOpen={(id) => setRoute({ name: "game", id })}
                        />
                      ))}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>

      <Modal open={scanOpen} onClose={() => setScanOpen(false)} title="Installed games" wide>
        <div className="px-4 py-3">
          {scanning && detected === null ? (
            <div className="flex items-center gap-2 py-8 text-dim"><Spinner /> Scanning launchers…</div>
          ) : detected && detected.length === 0 ? (
            <p className="py-8 text-center text-[13px] text-dim">
              No installed games were found under Steam, Epic, GOG, Xbox, Ubisoft, EA or Rockstar.
            </p>
          ) : (
            <div className="flex flex-col gap-1.5">
              {(detected ?? []).map((d) => (
                <div
                  key={d.exe_path}
                  className="flex items-center gap-3 rounded-[10px] border border-line bg-surface px-3 py-2"
                >
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-[13px] font-medium text-fg">{d.title}</p>
                    <p className="truncate font-mono text-[11px] text-faint" title={d.exe_path}>
                      {d.exe_path}
                    </p>
                    <p className="text-[11px] text-faint">
                      {d.launcher}
                      {d.build_id ? ` · build ${d.build_id}` : ""}
                    </p>
                  </div>
                  {d.bound ? (
                    <span className="shrink-0 rounded-md bg-ok/15 px-2 py-1 text-[11px] font-medium text-ok">
                      Bound
                    </span>
                  ) : (
                    <Button
                      variant="secondary"
                      disabled={bindingPath === d.exe_path}
                      onClick={() => void bindDetected(d)}
                    >
                      {bindingPath === d.exe_path ? <Spinner /> : <Link2 size={13} />}
                      Bind
                    </Button>
                  )}
                </div>
              ))}
            </div>
          )}
          <div className="mt-3 flex items-center justify-between border-t border-line pt-3">
            <p className="text-[11px] text-faint">Bind fingerprints the executable (PE version + SHA-256) and matches catalog builds.</p>
            <Button variant="ghost" onClick={() => void runScan()} disabled={scanning}>
              {scanning ? <Spinner /> : null} Rescan
            </Button>
          </div>
        </div>
      </Modal>
    </div>
  );
}

function Stat({ label, value, tone }: { label: string; value: number; tone?: string }) {
  return (
    <motion.div
      initial={{ opacity: 0, y: 3 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.14 }}
      className={cn("rounded-[10px] border border-line bg-raised px-3 py-2.5")}
    >
      <p className={cn("text-[18px] font-semibold leading-5", tone ?? "text-fg")}>{value}</p>
      <p className="mt-0.5 text-[11px] uppercase tracking-wide text-faint">{label}</p>
    </motion.div>
  );
}
