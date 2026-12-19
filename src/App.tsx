import { useEffect } from "react";
import { motion, AnimatePresence } from "framer-motion";
import { Library, Compass, Settings as SettingsIcon, Search, PanelTopOpen, TriangleAlert } from "lucide-react";
import { useAppStore } from "./stores/app";
import { api } from "./lib/tauri";
import { LibraryPage } from "./pages/Library";
import { DiscoverPage } from "./pages/Discover";
import { SettingsPage } from "./pages/Settings";
import { GameDetailPage } from "./pages/GameDetail";
import { CommandPalette } from "./components/CommandPalette";
import { Spinner, cn } from "./components/ui";

export default function App() {
  const route = useAppStore((s) => s.route);
  const setRoute = useAppStore((s) => s.setRoute);
  const booted = useAppStore((s) => s.booted);
  const bootError = useAppStore((s) => s.bootError);
  const settings = useAppStore((s) => s.settings);
  const bootstrap = useAppStore((s) => s.bootstrap);
  const initEvents = useAppStore((s) => s.initEvents);
  const toast = useAppStore((s) => s.toast);
  const showToast = useAppStore((s) => s.showToast);
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  const overlay = useAppStore((s) => s.overlay);

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    void bootstrap();
    void initEvents().then((u) => {
      cleanup = u;
    });
    return () => cleanup?.();
  }, [bootstrap, initEvents]);

  // Auto-hide toasts.
  useEffect(() => {
    if (!toast) return;
    const t = window.setTimeout(() => showToast(null), 4200);
    return () => window.clearTimeout(t);
  }, [toast, showToast]);

  // Ctrl+K command palette (fixed chord; the Rust side owns overlay/panic).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen(!useAppStore.getState().paletteOpen);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setPaletteOpen]);

  const attachedCount = overlay?.entries.length ?? 0;

  return (
    <div className="flex h-screen bg-canvas text-fg">
      {/* Sidebar */}
      <aside className="flex w-[200px] shrink-0 flex-col border-r border-line bg-raised">
        <div data-tauri-drag-region className="flex h-12 items-center gap-2 px-3.5">
          <span className="flex h-6 w-6 items-center justify-center rounded-md bg-accent text-[12px] font-bold text-white">
            U
          </span>
          <span className="text-[14px] font-semibold tracking-tight">UNIMOD</span>
          <span className="ml-auto font-mono text-[10px] text-faint">
            {settings?.app_version ?? ""}
          </span>
        </div>

        <nav className="flex flex-col gap-0.5 px-2 pt-1">
          <NavItem
            active={route.name === "library"}
            icon={<Library size={15} />}
            label="Library"
            onClick={() => setRoute({ name: "library" })}
          />
          <NavItem
            active={route.name === "discover"}
            icon={<Compass size={15} />}
            label="Discover"
            onClick={() => setRoute({ name: "discover" })}
          />
          <NavItem
            active={route.name === "settings"}
            icon={<SettingsIcon size={15} />}
            label="Settings"
            onClick={() => setRoute({ name: "settings" })}
          />
        </nav>

        <button
          type="button"
          onClick={() => setPaletteOpen(true)}
          className="mx-2 mt-3 flex h-8 items-center gap-2 rounded-md border border-line bg-surface px-2.5 text-[12px] text-faint transition-colors hover:bg-surface2 hover:text-dim"
        >
          <Search size={13} />
          <span className="flex-1 text-left">Search games…</span>
          <kbd className="rounded border border-line2 bg-raised px-1 font-mono text-[10px]">Ctrl K</kbd>
        </button>

        <div className="mt-auto px-2 pb-2">
          <button
            type="button"
            onClick={() => void api.toggleOverlay().catch(() => undefined)}
            className="flex w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-[12px] text-dim transition-colors hover:bg-surface hover:text-fg"
            title={`Toggle overlay (${settings?.overlay_hotkey ?? "Alt+M"})`}
          >
            <PanelTopOpen size={14} />
            <span className="flex-1">In-game overlay</span>
            {attachedCount > 0 ? (
              <span className="rounded-full bg-accent px-1.5 py-px text-[10px] font-semibold text-white">
                {attachedCount}
              </span>
            ) : null}
            <kbd className="font-mono text-[10px] text-faint">{settings?.overlay_hotkey ?? "Alt+M"}</kbd>
          </button>
          <p className="px-2.5 pt-1 text-[10px] leading-snug text-faint">
            Single-player trainers only — UNIMOD refuses memory-writing modes while an anti-cheat runs.
          </p>
        </div>
      </aside>

      {/* Main */}
      <main className="relative min-w-0 flex-1">
        {!booted ? (
          <div className="flex h-full flex-col items-center justify-center gap-3 text-dim">
            <Spinner className="h-6 w-6" />
            <p className="text-[13px]">Opening your library…</p>
          </div>
        ) : bootError ? (
          <div className="flex h-full items-center justify-center px-8">
            <div className="max-w-md rounded-[14px] border border-danger/30 bg-danger/10 px-4 py-4 text-center">
              <TriangleAlert size={20} className="mx-auto text-danger" />
              <p className="mt-2 text-[14px] font-medium text-fg">UNIMOD could not start its catalog</p>
              <p className="mt-1 break-words text-[12px] leading-relaxed text-dim">{bootError}</p>
              <button
                type="button"
                onClick={() => void bootstrap()}
                className="mt-3 inline-flex h-8 items-center rounded-md bg-accent px-3 text-[13px] font-medium text-white hover:bg-accent/90"
              >
                Retry
              </button>
            </div>
          </div>
        ) : (
          <AnimatePresence mode="wait">
            <motion.div
              key={route.name === "game" ? `game-${route.id}` : route.name}
              initial={{ opacity: 0, y: 3 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -3 }}
              transition={{ duration: 0.13 }}
              className="h-full"
            >
              {route.name === "library" && <LibraryPage />}
              {route.name === "discover" && <DiscoverPage />}
              {route.name === "settings" && <SettingsPage />}
              {route.name === "game" && <GameDetailPage gameId={route.id} />}
            </motion.div>
          </AnimatePresence>
        )}
      </main>

      <CommandPalette />

      <AnimatePresence>
        {toast ? (
          <motion.div
            initial={{ opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 6 }}
            transition={{ duration: 0.16 }}
            className="fixed bottom-4 left-1/2 z-[70] max-w-[min(560px,90vw)] -translate-x-1/2"
          >
            <button
              type="button"
              onClick={() => showToast(null)}
              className="block w-full rounded-[10px] border border-line2 bg-surface2 px-3.5 py-2.5 text-left text-[13px] leading-snug text-fg shadow-2xl"
            >
              {toast}
            </button>
          </motion.div>
        ) : null}
      </AnimatePresence>
    </div>
  );
}

function NavItem({
  active,
  icon,
  label,
  onClick,
}: {
  active: boolean;
  icon: React.ReactNode;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn(
        "flex h-8 items-center gap-2.5 rounded-md px-2.5 text-[13px] font-medium transition-colors",
        active ? "bg-surface2 text-fg" : "text-dim hover:bg-surface hover:text-fg",
      )}
    >
      <span className={active ? "text-fg" : "text-faint"}>{icon}</span>
      {label}
    </button>
  );
}
