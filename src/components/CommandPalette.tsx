import { useEffect, useMemo, useRef, useState } from "react";
import { motion, AnimatePresence } from "framer-motion";
import {
  Search,
  CornerDownLeft,
  Library,
  Compass,
  Settings as SettingsIcon,
  RefreshCw,
} from "lucide-react";
import { useAppStore } from "../stores/app";
import { api } from "../lib/tauri";
import type { CatalogCard } from "../lib/types";
import { cn } from "./ui";

interface PaletteItem {
  key: string;
  title: string;
  hint: string;
  icon: string | null;
  kind: "nav" | "game" | "action";
  run: () => void;
}

/** Small cover/icon with a predictable letter fallback — never a broken img. */
function CoverIcon({ src, title }: { src: string | null; title: string }) {
  const [broken, setBroken] = useState(false);
  useEffect(() => setBroken(false), [src]);
  if (src && !broken) {
    return (
      <img
        src={src}
        alt=""
        draggable={false}
        onError={() => setBroken(true)}
        className="h-9 w-9 shrink-0 rounded-md border border-line object-cover"
      />
    );
  }
  return (
    <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-md border border-line bg-gradient-to-br from-surface2 to-surface text-[13px] font-semibold text-dim">
      {title.trim().slice(0, 1).toUpperCase() || "?"}
    </span>
  );
}

/** Faint poster backdrop behind the whole palette, faded left→right. */
function PosterBackdrop({ posters }: { posters: string[] }) {
  if (posters.length === 0) return null;
  return (
    <div aria-hidden className="pointer-events-none absolute inset-0 overflow-hidden rounded-[16px]">
      <div className="absolute inset-0 flex">
        {posters.slice(0, 4).map((src, i) => (
          <img
            key={`${src}-${i}`}
            src={src}
            alt=""
            draggable={false}
            className="h-full flex-1 object-cover opacity-[0.13]"
            style={{ maskImage: "linear-gradient(to right, transparent, black 45%, black 55%, transparent)" }}
          />
        ))}
      </div>
      <div className="absolute inset-0 bg-gradient-to-b from-raised/70 via-raised/90 to-raised" />
    </div>
  );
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
        .searchCatalog(q, [], 40)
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
      icon: null,
      kind: "nav",
      run: () => setRoute({ name: "library" }),
    });
    out.push({
      key: "nav-discover",
      title: "Go to Discover",
      hint: "View",
      icon: null,
      kind: "nav",
      run: () => setRoute({ name: "discover" }),
    });
    out.push({
      key: "nav-settings",
      title: "Go to Settings",
      hint: "View",
      icon: null,
      kind: "nav",
      run: () => setRoute({ name: "settings" }),
    });
    if ((catalog?.total_games ?? 0) === 0) {
      const running = sync.some((s) => s.state === "running");
      out.push({
        key: "action-sync",
        title: running ? "Syncing FLiNG + GCM catalogs…" : "Catalog empty — sync FLiNG + GCM now",
        hint: "Sync",
        icon: null,
        kind: "action",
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
        icon: e.game.cover_url ?? e.game.hero_url,
        kind: "game",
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
        icon: c.game.cover_url,
        kind: "game",
        run: () => setRoute({ name: "game", id: c.game.id }),
      });
      if (out.length >= 60) break;
    }
    return out;
  }, [query, library, catalog, remote, sync, setRoute, setOpen]);

  // Posters for the backdrop: prefer the current result set so search feels
  // themed to what the operator is looking for.
  const posters = useMemo(
    () => items.filter((i) => i.kind === "game").map((i) => i.icon).filter((x): x is string => !!x),
    [items],
  );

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
          className="fixed inset-0 z-[60] flex items-start justify-center bg-black/65 pt-[4vh] backdrop-blur-[2px]"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) setOpen(false);
          }}
        >
          <motion.div
            initial={{ opacity: 0, y: 6, scale: 0.99 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 4, scale: 0.99 }}
            transition={{ duration: 0.13 }}
            className="relative flex h-[min(86vh,860px)] w-[min(880px,94vw)] flex-col overflow-hidden rounded-[16px] border border-line2 bg-raised shadow-2xl"
          >
            <PosterBackdrop posters={posters} />

            <div className="relative z-10 flex h-14 shrink-0 items-center gap-3 border-b border-line px-4">
              <Search size={19} className="shrink-0 text-faint" />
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
                placeholder="Search every game — Ctrl+K"
                className="min-w-0 flex-1 bg-transparent text-[17px] text-fg outline-none placeholder:text-faint"
              />
              <kbd className="rounded border border-line2 bg-surface px-1.5 py-0.5 font-mono text-[10px] text-faint">
                esc
              </kbd>
            </div>

            <div ref={listRef} className="relative z-10 min-h-0 flex-1 overflow-y-auto p-2">
              {items.length === 0 ? (
                <div className="flex h-full flex-col items-center justify-center gap-2">
                  <Search size={24} className="text-faint" />
                  <p className="text-[14px] text-fg">No matches for “{query}”</p>
                  <p className="text-[12px] text-faint">Try fewer words, or sync the catalog from Discover.</p>
                </div>
              ) : (
                <div className="flex flex-col gap-0.5">
                  {items.map((item, i) => (
                    <button
                      key={item.key}
                      type="button"
                      data-index={i}
                      onMouseEnter={() => setIndex(i)}
                      onClick={() => item.run()}
                      className={cn(
                        "flex w-full items-center gap-3 rounded-[10px] px-3 py-2 text-left transition-colors",
                        i === index ? "bg-surface2/90" : "hover:bg-surface/70",
                      )}
                    >
                      {item.kind === "game" ? (
                        <CoverIcon src={item.icon} title={item.title} />
                      ) : item.kind === "action" ? (
                        <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-md bg-accent/20 text-accent">
                          <RefreshCw size={16} />
                        </span>
                      ) : (
                        <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-md border border-line bg-surface text-dim">
                          {item.key === "nav-library" ? (
                            <Library size={15} />
                          ) : item.key === "nav-discover" ? (
                            <Compass size={15} />
                          ) : (
                            <SettingsIcon size={15} />
                          )}
                        </span>
                      )}
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-[15px] font-medium text-fg">{item.title}</span>
                        {item.kind === "game" ? (
                          <span className="block text-[11px] text-faint">Open game</span>
                        ) : null}
                      </span>
                      <span className="shrink-0 text-[12px] text-dim">{item.hint}</span>
                      {i === index ? <CornerDownLeft size={15} className="shrink-0 text-faint" /> : null}
                    </button>
                  ))}
                </div>
              )}
            </div>

            <div className="relative z-10 flex shrink-0 items-center gap-4 border-t border-line px-4 py-2 text-[11px] text-faint">
              <span>↑↓ navigate</span>
              <span>↵ open</span>
              <span className="ml-auto">{items.length} results · Ctrl+K</span>
            </div>
          </motion.div>
        </motion.div>
      ) : null}
    </AnimatePresence>
  );
}
