import { useEffect, useMemo, useRef, useState } from "react";
import { motion, AnimatePresence } from "framer-motion";
import { Search, CornerDownLeft, Library, Compass, Settings as SettingsIcon } from "lucide-react";
import { useAppStore } from "../stores/app";
import { api } from "../lib/tauri";
import type { CatalogCard } from "../lib/types";
import { cn } from "./ui";

interface PaletteItem {
  key: string;
  title: string;
  hint: string;
  run: () => void;
}

export function CommandPalette() {
  const open = useAppStore((s) => s.paletteOpen);
  const setOpen = useAppStore((s) => s.setPaletteOpen);
  const setRoute = useAppStore((s) => s.setRoute);
  const library = useAppStore((s) => s.library);
  const catalog = useAppStore((s) => s.catalog);
  const sync = useAppStore((s) => s.sync);

  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [remote, setRemote] = useState<CatalogCard[]>([]);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (open) {
      setQuery("");
      setIndex(0);
      setRemote([]);
      requestAnimationFrame(() => inputRef.current?.focus());
    }
  }, [open]);

  // Debounced remote search so the palette can jump to unbound catalog games.
  // Re-run the remote search whenever a background sync makes progress or
  // completes, so results typed during the first-run sync appear on their own.
  const syncSignature = sync.map((s) => `${s.state}:${s.cards}:${s.page}`).join("|");

  useEffect(() => {
    if (!open) return;
    const q = query.trim();
    if (q.length < 2) {
      setRemote([]);
      return;
    }
    const t = window.setTimeout(() => {
      api
        .searchCatalog(q, [], 24)
        .then((page) => setRemote(page.items))
        .catch(() => setRemote([]));
    }, 120);
    return () => window.clearTimeout(t);
  }, [query, open, syncSignature]);

  const items = useMemo<PaletteItem[]>(() => {
    const q = query.trim().toLowerCase();
    const out: PaletteItem[] = [];
    out.push({
      key: "nav-library",
      title: "Go to Library",
      hint: "View",
      run: () => setRoute({ name: "library" }),
    });
    out.push({
      key: "nav-discover",
      title: "Go to Discover",
      hint: "View",
      run: () => setRoute({ name: "discover" }),
    });
    out.push({
      key: "nav-settings",
      title: "Go to Settings",
      hint: "View",
      run: () => setRoute({ name: "settings" }),
    });
    if ((catalog?.total_games ?? 0) === 0) {
      const running = sync.some((s) => s.state === "running");
      out.push({
        key: "action-sync",
        title: running ? "Syncing FLiNG + GCM catalogs…" : "Catalog empty — sync FLiNG + GCM now",
        hint: "Sync",
        run: () => {
          void api.syncProviders(null).catch(() => undefined);
          setOpen(false);
        },
      });
    }
    const seen = new Set<string>();
    for (const e of library) {
      if (seen.has(`g${e.game.id}`)) continue;
      seen.add(`g${e.game.id}`);
      if (q && !e.game.title.toLowerCase().includes(q)) continue;
      out.push({
        key: `lib-${e.game.id}`,
        title: e.game.title,
        hint: e.state_label,
        run: () => setRoute({ name: "game", id: e.game.id }),
      });
    }
    const pool = remote.length > 0 ? remote : (catalog?.items ?? []);
    for (const c of pool) {
      if (seen.has(`g${c.game.id}`)) continue;
      seen.add(`g${c.game.id}`);
      if (q && remote.length === 0 && !c.game.title.toLowerCase().includes(q)) continue;
      out.push({
        key: `cat-${c.game.id}`,
        title: c.game.title,
        hint: c.bound ? "In library" : "Catalog",
        run: () => setRoute({ name: "game", id: c.game.id }),
      });
      if (out.length >= 24) break;
    }
    return out;
  }, [query, library, catalog, remote, sync, setRoute, setOpen]);

  useEffect(() => {
    setIndex(0);
  }, [query]);

  useEffect(() => {
    listRef.current
      ?.querySelector(`[data-index="${index}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [index]);

  const confirm = () => {
    const item = items[index];
    if (item) item.run();
  };

  return (
    <AnimatePresence>
      {open ? (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.1 }}
          className="fixed inset-0 z-[60] flex items-start justify-center bg-black/60 pt-[12vh] backdrop-blur-[2px]"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) setOpen(false);
          }}
        >
          <motion.div
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 4 }}
            transition={{ duration: 0.13 }}
            className="w-[min(600px,92vw)] overflow-hidden rounded-[14px] border border-line2 bg-raised shadow-2xl"
          >
            <div className="flex h-12 items-center gap-2.5 border-b border-line px-3.5">
              <Search size={16} className="shrink-0 text-faint" />
              <input
                ref={inputRef}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "ArrowDown") {
                    e.preventDefault();
                    setIndex((i) => Math.min(items.length - 1, i + 1));
                  } else if (e.key === "ArrowUp") {
                    e.preventDefault();
                    setIndex((i) => Math.max(0, i - 1));
                  } else if (e.key === "Enter") {
                    e.preventDefault();
                    confirm();
                  } else if (e.key === "Escape") {
                    setOpen(false);
                  }
                }}
                placeholder="Search games, jump to a view…"
                className="min-w-0 flex-1 bg-transparent text-[14px] text-fg outline-none placeholder:text-faint"
              />
              <kbd className="rounded border border-line2 bg-surface px-1.5 py-0.5 font-mono text-[10px] text-faint">
                esc
              </kbd>
            </div>
            <div ref={listRef} className="max-h-[46vh] overflow-y-auto p-1.5">
              {items.length === 0 ? (
                <p className="px-3 py-8 text-center text-[13px] text-faint">No matches</p>
              ) : (
                items.map((item, i) => (
                  <button
                    key={item.key}
                    type="button"
                    data-index={i}
                    onMouseEnter={() => setIndex(i)}
                    onClick={() => item.run()}
                    className={cn(
                      "flex w-full items-center gap-2.5 rounded-md px-2.5 py-2 text-left",
                      i === index ? "bg-surface2" : "hover:bg-surface",
                    )}
                  >
                    {item.key.startsWith("nav-") ? (
                      item.key === "nav-library" ? (
                        <Library size={14} className="shrink-0 text-dim" />
                      ) : item.key === "nav-discover" ? (
                        <Compass size={14} className="shrink-0 text-dim" />
                      ) : (
                        <SettingsIcon size={14} className="shrink-0 text-dim" />
                      )
                    ) : (
                      <span className="flex h-5 w-5 shrink-0 items-center justify-center rounded bg-surface text-[9px] font-bold text-dim">
                        {item.title.slice(0, 1).toUpperCase()}
                      </span>
                    )}
                    <span className="min-w-0 flex-1 truncate text-[13px] text-fg">{item.title}</span>
                    <span className="shrink-0 text-[11px] text-faint">{item.hint}</span>
                    {i === index ? <CornerDownLeft size={13} className="shrink-0 text-faint" /> : null}
                  </button>
                ))
              )}
            </div>
            <div className="flex items-center gap-3 border-t border-line px-3.5 py-2 text-[11px] text-faint">
              <span>↑↓ navigate</span>
              <span>↵ open</span>
              <span className="ml-auto">Ctrl+K</span>
            </div>
          </motion.div>
        </motion.div>
      ) : null}
    </AnimatePresence>
  );
}
