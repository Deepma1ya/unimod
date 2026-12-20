import { motion } from "framer-motion";
import { Gamepad2, ArrowDownCircle } from "lucide-react";
import type { LibraryEntry, CatalogCard } from "../lib/types";
import { StatusChip, SourceBadge } from "./StatusChip";
import { cn } from "./ui";

function initials(title: string): string {
  const parts = title.replace(/[^A-Za-z0-9 ]/g, " ").split(/\s+/).filter(Boolean);
  return (parts[0]?.[0] ?? "?").toUpperCase() + (parts[1]?.[0] ?? "").toUpperCase();
}

function Cover({
  title,
  coverUrl,
  className,
}: {
  title: string;
  coverUrl: string | null;
  className?: string;
}) {
  if (coverUrl) {
    return (
      <img
        src={coverUrl}
        alt=""
        loading="lazy"
        draggable={false}
        className={cn("h-full w-full object-cover", className)}
        onError={(e) => {
          (e.target as HTMLImageElement).style.display = "none";
        }}
      />
    );
  }
  return (
    <div className="flex h-full w-full items-center justify-center bg-gradient-to-br from-surface2 to-raised">
      <span className="text-2xl font-semibold text-faint">{initials(title)}</span>
    </div>
  );
}

export function LibraryCard({
  entry,
  onOpen,
}: {
  entry: LibraryEntry;
  onOpen: (gameId: number) => void;
}) {
  return (
    <motion.button
      type="button"
      layout
      initial={{ opacity: 0, y: 4 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.16 }}
      onClick={() => onOpen(entry.game.id)}
      className="group flex h-[212px] w-full flex-col overflow-hidden rounded-[14px] border border-line bg-raised text-left transition-colors hover:border-line2 hover:bg-surface"
    >
      <div className="relative h-[104px] shrink-0 overflow-hidden">
        <Cover title={entry.game.title} coverUrl={entry.game.cover_url ?? entry.game.hero_url} />
        <div className="absolute inset-0 bg-gradient-to-t from-black/55 via-transparent to-black/15" />
        <div className="absolute left-2 top-2">
          <StatusChip state={entry.state} label={entry.state_label} />
        </div>
        {entry.update_available ? (
          <span className="absolute right-2 top-2 inline-flex items-center gap-1 rounded-md bg-accent px-1.5 py-0.5 text-[10px] font-semibold text-white">
            <ArrowDownCircle size={11} /> Update
          </span>
        ) : null}
      </div>
      <div className="flex min-w-0 flex-1 flex-col px-3 py-2.5">
        <p className="truncate text-[14px] font-medium text-fg">{entry.game.title}</p>
        <p className="mt-0.5 truncate text-[12px] text-dim">
          {entry.top_label ?? (entry.build_count === 0 ? "No builds yet" : `${entry.build_count} builds`)}
        </p>
        <div className="mt-auto flex items-center justify-between gap-2 pt-1">
          <span className="truncate text-[11px] text-faint">
            {entry.binding.exe_version
              ? `v${entry.binding.exe_version}`
              : entry.mode_label ?? "—"}
          </span>
          <span className="inline-flex items-center gap-1 text-[11px] text-faint group-hover:text-dim">
            <Gamepad2 size={12} />
            {entry.build_count}
          </span>
        </div>
      </div>
    </motion.button>
  );
}

export function CatalogCardRow({
  card,
  onOpen,
}: {
  card: CatalogCard;
  onOpen: (gameId: number) => void;
}) {
  return (
    <motion.button
      type="button"
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      transition={{ duration: 0.12 }}
      onClick={() => onOpen(card.game.id)}
      className="group relative flex w-full items-center gap-3 overflow-hidden rounded-[10px] border border-line bg-raised px-3 py-2.5 text-left transition-colors hover:border-line2 hover:bg-surface"
    >
      {/* Faded poster backdrop for this row — art fades in from the left. */}
      {card.game.cover_url ? (
        <img
          src={card.game.cover_url}
          alt=""
          draggable={false}
          aria-hidden
          className="pointer-events-none absolute inset-y-0 left-0 w-2/3 object-cover opacity-[0.14]"
          style={{ maskImage: "linear-gradient(to right, black, transparent)" }}
        />
      ) : null}
      <div className="relative h-12 w-20 shrink-0 overflow-hidden rounded-md">
        <Cover title={card.game.title} coverUrl={card.game.cover_url} />
      </div>
      <div className="relative z-10 min-w-0 flex-1">
        <p className="truncate text-[14px] font-medium text-fg">{card.game.title}</p>
        <p className="truncate text-[12px] text-dim">
          {card.game_version ? `Game v${card.game_version} · ` : ""}
          {card.build_count} builds
          {card.option_count ? ` · ${card.option_count} options` : ""}
          {card.updated ? ` · ${card.updated}` : ""}
        </p>
      </div>
      <div className="relative z-10 flex shrink-0 items-center gap-1.5">
        {card.sources.map((s) => (
          <SourceBadge key={s} source={s} />
        ))}
        <span
          className={cn(
            "ml-1 rounded-md px-2 py-0.5 text-[11px] font-medium",
            card.bound ? "bg-ok/15 text-ok" : "bg-surface text-faint border border-line",
          )}
        >
          {card.bound ? "In library" : "Browse"}
        </span>
      </div>
    </motion.button>
  );
}
