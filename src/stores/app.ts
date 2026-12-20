import { create } from "zustand";
import { api, events } from "../lib/tauri";
import type {
  AttachStateEvent,
  BootstrapView,
  CatalogPage,
  GameDetailView,
  InteractionView,
  LibraryEntry,
  OverlayPayload,
  SettingsView,
  SyncProgress,
} from "../lib/types";

export type Route =
  | { name: "library" }
  | { name: "discover" }
  | { name: "settings" }
  | { name: "game"; id: number };

interface AppStore {
  booted: boolean;
  bootError: string | null;
  settings: SettingsView | null;
  library: LibraryEntry[];
  catalog: CatalogPage | null;
  sync: SyncProgress[];
  detail: GameDetailView | null;
  /// Route game id the current `detail` was fetched for (may differ from
  /// `detail.game.id` after a local→catalog merge during hydration).
  detailFor: number | null;
  overlay: OverlayPayload | null;
  attachEvents: Record<number, AttachStateEvent>;
  route: Route;
  paletteOpen: boolean;
  toast: string | null;
  busy: boolean;

  setRoute: (route: Route) => void;
  setPaletteOpen: (open: boolean) => void;
  showToast: (msg: string | null) => void;
  setBusy: (busy: boolean) => void;

  bootstrap: () => Promise<void>;
  refreshLibrary: () => Promise<void>;
  refreshDetail: (gameId: number) => Promise<void>;
  refreshOverlay: () => Promise<void>;
  applySettings: (s: SettingsView) => void;
  applyInteraction: (v: InteractionView) => void;
  initEvents: () => Promise<() => void>;
}

function errText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

export const useAppStore = create<AppStore>((set, get) => ({
  booted: false,
  bootError: null,
  settings: null,
  library: [],
  catalog: null,
  sync: [],
  detail: null,
  detailFor: null,
  overlay: null,
  attachEvents: {},
  route: { name: "library" },
  paletteOpen: false,
  toast: null,
  busy: false,

  setRoute: (route) => set({ route, paletteOpen: false }),
  setPaletteOpen: (paletteOpen) => set({ paletteOpen }),
  showToast: (toast) => set({ toast }),
  setBusy: (busy) => set({ busy }),

  bootstrap: async () => {
    try {
      const b: BootstrapView = await api.bootstrap();
      set({
        booted: true,
        bootError: null,
        settings: b.settings,
        library: b.library,
        catalog: b.catalog,
        sync: b.sync,
      });
    } catch (e) {
      set({ booted: true, bootError: errText(e) });
    }
  },

  refreshLibrary: async () => {
    try {
      const b = await api.bootstrap();
      set({
        settings: b.settings,
        library: b.library,
        catalog: b.catalog,
        sync: b.sync,
      });
    } catch {
      /* keep last good state; next event/refresh will heal */
    }
  },

  refreshDetail: async (gameId) => {
    try {
      const detail = await api.getGameDetail(gameId);
      const route = get().route;
      if (route.name === "game" && route.id === gameId) {
        set({ detail, detailFor: gameId });
      }
    } catch (e) {
      get().showToast(errText(e));
    }
  },

  refreshOverlay: async () => {
    try {
      const overlay = await api.getOverlayPayload();
      set({ overlay });
    } catch {
      /* overlay may not be queried in main window context */
    }
  },

  applySettings: (settings) => set({ settings }),

  applyInteraction: (v) => {
    const { detail } = get();
    if (detail && detail.game.id === v.game_id) {
      set({ detail: { ...detail, attachment: v } });
    }
    void get().refreshOverlay();
  },

  initEvents: async () => {
    const unlisteners: Array<() => void> = [];
    unlisteners.push(
      await events.onAttachState((e) => {
        set((s) => ({
          attachEvents: { ...s.attachEvents, [e.game_id]: e },
        }));
        void get().refreshLibrary();
        const route = get().route;
        if (route.name === "game" && route.id === e.game_id) {
          void get().refreshDetail(e.game_id);
        }
      }),
    );
    unlisteners.push(
      await events.onSyncProgress((p) => {
        set((s) => {
          const rest = s.sync.filter((x) => x.source !== p.source);
          return { sync: [...rest, p] };
        });
        if (p.state === "done" || p.state === "error") {
          void get().refreshLibrary();
        }
      }),
    );
    unlisteners.push(
      await events.onOptionState((v) => {
        get().applyInteraction(v);
      }),
    );
    unlisteners.push(
      await events.onOverlayPayload((p) => {
        set({ overlay: p });
      }),
    );
    unlisteners.push(
      await events.onAttachError(({ reason }) => {
        // Download/attach failures are advisory — surface the honest reason
        // once, without flipping the game into the red "Blocked" state.
        if (!reason.includes("anti-cheat") && !reason.includes("blocked while")) {
          get().showToast(reason);
        }
      }),
    );
    return () => unlisteners.forEach((u) => u());
  },
}));

export function showError(e: unknown): void {
  useAppStore.getState().showToast(errText(e));
}

export function formatBytes(bytes: number): string {
  if (bytes === 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  const i = Math.min(units.length - 1, Math.floor(Math.log(bytes) / Math.log(1024)));
  const v = bytes / Math.pow(1024, i);
  return `${v.toFixed(v >= 100 ? 0 : 1)} ${units[i]}`;
}

export function formatHotkeyChord(e: KeyboardEvent): string | null {
  const key = e.key;
  if (["Control", "Alt", "Shift", "Meta"].includes(key)) return null;
  let name = key;
  if (key === " ") name = "Space";
  else if (key.length === 1) name = key.toUpperCase();
  else if (key === "Escape") name = "Esc";
  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Win");
  parts.push(name);
  return parts.join("+");
}
