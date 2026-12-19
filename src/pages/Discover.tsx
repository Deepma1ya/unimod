import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Compass, Search, RefreshCw } from "lucide-react";
import { useAppStore, showError } from "../stores/app";
import { api } from "../lib/tauri";
import type { CatalogCard, CatalogPage, SyncProgress } from "../lib/types";
import { CatalogCardRow } from "../components/GameCard";
import { EmptyState, Button, Spinner } from "../components/ui";
import { cn } from "../components/ui";

const SOURCE_FILTERS = [
  { id: "all", label: "All" },
  { id: "fling", label: "FLiNG" },
  { id: "gcm", label: "GCM" },
  { id: "local", label: "Local" },
  { id: "ct", label: ".CT" },
] as const;

type SortMode = "relevance" | "title" | "options" | "builds" | "updated";

export function DiscoverPage() {
  const setRoute = useAppStore((s) => s.setRoute);
  const sync = useAppStore((s) => s.sync);
  const catalog = useAppStore((s) => s.catalog);

  const [query, setQuery] = useState("");
  const [debounced, setDebounced] = useState("");
  const [sources, setSources] = useState<string[]>([]);
  const [sort, setSort] = useState<SortMode>("relevance");
  const [page, setPage] = useState<CatalogPage | null>(null);
  const [loading, setLoading] = useState(false);
  const [syncing, setSyncing] = useState<string | null>(null);

  const scrollRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const t = window.setTimeout(() => setDebounced(query), 120);
    return () => window.clearTimeout(t);
  }, [query]);

  const runSearch = useCallback(async () => {
    setLoading(true);
    try {
      const result = await api.searchCatalog(debounced, sources, 120);
      setPage(result);
    } catch (e) {
      showError(e);
    } finally {
      setLoading(false);
    }
  }, [debounced, sources]);

  useEffect(() => {
    void runSearch();
  }, [runSearch]);

  const items = useMemo(() => {
    const base = page?.items ?? [];
    const arr = [...base];
    switch (sort) {
      case "title":
        arr.sort((a, b) => a.game.title.localeCompare(b.game.title));
        break;
      case "options":
        arr.sort((a, b) => (b.option_count ?? 0) - (a.option_count ?? 0));
        break;
      case "builds":
        arr.sort((a, b) => b.build_count - a.build_count);
        break;
      case "updated":
        arr.sort((a, b) => String(b.updated ?? "").localeCompare(String(a.updated ?? "")));
        break;
      default:
        break;
    }
    return arr;
  }, [page, sort]);

  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 76,
    overscan: 6,
  });

  const counts = page?.counts ?? catalog?.counts ?? [];
  const totalGames = page?.total_games ?? catalog?.total_games ?? 0;

  const toggleSource = (id: string) => {
    if (id === "all") {
      setSources([]);
      return;
    }
    setSources((prev) => (prev.includes(id) ? prev.filter((s) => s !== id) : [...prev, id]));
  };

  const startSync = async (source: string | null) => {
    setSyncing(source ?? "all");
    try {
      const snap = await api.syncProviders(source);
      useAppStore.setState({ sync: snap });
    } catch (e) {
      showError(e);
    } finally {
      setSyncing(null);
    }
  };

  const flingSync = sync.find((s) => s.source === "fling");
  const gcmSync = sync.find((s) => s.source === "gcm");

  return (
    <div className="flex h-full min-w-0 flex-col">
      <div className="px-5 pb-3 pt-4">
        <h1 className="flex items-center gap-2 text-[15px] font-semibold text-fg">
          <Compass size={16} className="text-dim" /> Discover
        </h1>
        <p className="mt-0.5 text-[12px] text-faint">
          {totalGames.toLocaleString()} games in the local catalog — searched in SQLite, never on the network.
        </p>
      </div>

      <div className="flex flex-wrap items-center gap-2 px-5 pb-3">
        <div className="relative min-w-[220px] flex-1">
          <Search size={14} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-faint" />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search trainers — e.g. elden ring"
            className="h-8 w-full rounded-md border border-line bg-surface pl-8 pr-2.5 text-[13px] text-fg outline-none placeholder:text-faint focus:border-line2"
          />
        </div>
        <div className="flex items-center gap-1.5">
          {SOURCE_FILTERS.map((f) => {
            const active = f.id === "all" ? sources.length === 0 : sources.includes(f.id);
            const count = f.id === "all" ? undefined : counts.find((c) => c.source_id === f.id)?.count;
            return (
              <button
                key={f.id}
                type="button"
                onClick={() => toggleSource(f.id)}
                className={cn(
                  "inline-flex h-7 items-center gap-1.5 rounded-md border px-2.5 text-[12px] font-medium transition-colors",
                  active
                    ? "border-accent/50 bg-accent/15 text-accent"
                    : "border-line bg-surface text-dim hover:bg-surface2 hover:text-fg",
                )}
              >
                {f.label}
                {count !== undefined ? <span className="text-[10px] text-faint">{count.toLocaleString()}</span> : null}
              </button>
            );
          })}
        </div>
        <select
          value={sort}
          onChange={(e) => setSort(e.target.value as SortMode)}
          className="h-8 rounded-md border border-line bg-surface px-2 text-[12px] text-dim outline-none hover:text-fg"
          aria-label="Sort results"
        >
          <option value="relevance">Relevance</option>
          <option value="title">Title A–Z</option>
          <option value="options">Most options</option>
          <option value="builds">Most builds</option>
          <option value="updated">Recently updated</option>
        </select>
      </div>

      <div className="mx-5 mb-3 flex flex-wrap items-center gap-4 rounded-[10px] border border-line bg-raised px-3.5 py-2.5">
        <SyncCell
          label="FLiNG Trainer"
          progress={flingSync}
          busy={syncing === "fling" || syncing === "all"}
          onSync={() => void startSync("fling")}
        />
        <span className="h-6 w-px bg-line" />
        <SyncCell
          label="Game Cheats Manager"
          progress={gcmSync}
          busy={syncing === "gcm" || syncing === "all"}
          onSync={() => void startSync("gcm")}
        />
        <span className="ml-auto" />
        <Button variant="secondary" onClick={() => void startSync(null)} disabled={syncing !== null}>
          {syncing === "all" ? <Spinner /> : <RefreshCw size={13} />} Sync all sources
        </Button>
      </div>

      <div className="min-h-0 flex-1 px-5 pb-5">
        {loading && items.length === 0 ? (
          <div className="flex h-full items-center justify-center text-dim"><Spinner className="h-5 w-5" /></div>
        ) : items.length === 0 ? (
          <EmptyState
            title={debounced ? `No results for “${debounced}”` : "The catalog is empty"}
            hint={
              debounced
                ? "Try a shorter query, clear the source filters, or sync a source above."
                : "Sync FLiNG or GCM above to download the trainer index into your local catalog."
            }
          />
        ) : (
          <div ref={scrollRef} className="relative h-full overflow-y-auto pr-1">
            <div className="relative w-full" style={{ height: virtualizer.getTotalSize() }}>
              {virtualizer.getVirtualItems().map((vi) => {
                const card: CatalogCard = items[vi.index];
                return (
                  <div
                    key={card.game.id}
                    data-index={vi.index}
                    className="absolute inset-x-0 pb-2"
                    style={{ transform: `translateY(${vi.start}px)`, height: vi.size }}
                  >
                    <CatalogCardRow card={card} onOpen={(id) => setRoute({ name: "game", id })} />
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

function SyncCell({
  label,
  progress,
  busy,
  onSync,
}: {
  label: string;
  progress: SyncProgress | undefined;
  busy: boolean;
  onSync: () => void;
}) {
  const running = progress?.state === "running";
  const pct =
    progress && progress.total_pages > 0
      ? Math.min(100, Math.round((progress.page / progress.total_pages) * 100))
      : 0;
  return (
    <div className="flex min-w-[240px] flex-1 items-center gap-3">
      <div className="min-w-0 flex-1">
        <p className="truncate text-[12px] font-medium text-fg">{label}</p>
        <p className="truncate text-[11px] text-faint">
          {running
            ? `page ${progress.page}/${progress.total_pages || "…"} · ${progress.cards} games · ${progress.details} details`
            : progress?.state === "done"
              ? `Done — ${progress.cards} games indexed`
              : progress?.state === "error"
                ? progress.message || "Sync failed"
                : "Not synced this session"}
        </p>
        {running ? (
          <div className="mt-1 h-1 overflow-hidden rounded-full bg-surface2">
            <div className="h-full rounded-full bg-accent transition-all" style={{ width: `${pct}%` }} />
          </div>
        ) : null}
      </div>
      <Button variant="ghost" className="border border-line2" onClick={onSync} disabled={busy || running}>
        {busy || running ? <Spinner /> : <RefreshCw size={12} />} Sync
      </Button>
    </div>
  );
}
