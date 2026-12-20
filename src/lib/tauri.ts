import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AttachStateEvent,
  BootstrapView,
  CatalogPage,
  DetectedEntry,
  GameDetailView,
  HydrateOutcome,
  ImportOutcome,
  InteractionView,
  OverlayPayload,
  Preset,
  SettingsView,
  StorageInfo,
  SyncProgress,
  UpdateInfo,
  LibraryEntry,
  Binding,
} from "./types";

// Tauri v2 maps camelCase JS keys onto snake_case Rust parameters.
const call = <T>(cmd: string, args?: Record<string, unknown>) =>
  invoke<T>(cmd, args);

export const api = {
  bootstrap: () => call<BootstrapView>("bootstrap"),
  searchCatalog: (query: string, sources: string[], limit = 120) =>
    call<CatalogPage>("search_catalog", { query, sources, limit }),
  getGameDetail: (gameId: number) =>
    call<GameDetailView>("get_game_detail", { gameId }),
  hydrateGame: (gameId: number) =>
    call<HydrateOutcome>("hydrate_game", { gameId }),
  scanInstalled: () => call<DetectedEntry[]>("scan_installed"),
  bindExe: (
    gameId: number | null,
    exePath: string,
    steamBuildid: string | null,
  ) =>
    call<Binding>("bind_exe", {
      gameId,
      exePath,
      steamBuildid,
    }),
  unbindGame: (gameId: number) => call<void>("unbind_game", { gameId }),
  selectBuild: (gameId: number, buildId: number) =>
    call<void>("select_build", { gameId, buildId }),
  setAutoAttach: (gameId: number, enabled: boolean) =>
    call<void>("set_auto_attach", { gameId, enabled }),
  importLocal: (path: string, gameId: number | null) =>
    call<ImportOutcome>("import_local", { path, gameId }),
  listPresets: (gameId: number) =>
    call<Preset[]>("list_presets", { gameId }),
  savePreset: (gameId: number, name: string, payload: string) =>
    call<Preset>("save_preset", { gameId, name, payload }),
  deletePreset: (id: number) => call<void>("delete_preset", { id }),
  applyPreset: (gameId: number, presetId: number) =>
    call<InteractionView>("apply_preset", { gameId, presetId }),

  syncProviders: (source: string | null) =>
    call<SyncProgress[]>("sync_providers", { source }),
  syncStatus: () => call<SyncProgress[]>("sync_status"),
  downloadBuild: (buildId: number) =>
    call<string>("download_build", { buildId }),

  attachGame: (gameId: number) =>
    call<InteractionView>("attach_game", { gameId }),
  detachGame: (gameId: number) => call<void>("detach_game", { gameId }),
  toggleOption: (gameId: number, optionId: string) =>
    call<InteractionView>("toggle_option", { gameId, optionId }),
  setOptionValue: (gameId: number, optionId: string, value: number) =>
    call<InteractionView>("set_option_value", { gameId, optionId, value }),
  attachStatus: (gameId: number) =>
    call<InteractionView | null>("attach_status", { gameId }),
  getOverlayPayload: () => call<OverlayPayload>("get_overlay_payload"),
  showOverlay: () => call<void>("show_overlay"),
  hideOverlay: () => call<void>("hide_overlay"),
  toggleOverlay: () => call<boolean>("toggle_overlay"),
  setOverlayCollapsed: (collapsed: boolean) =>
    call<boolean>("set_overlay_collapsed", { collapsed }),
  panicDetach: () => call<number>("panic_detach"),

  getSettings: () => call<SettingsView>("get_settings"),
  setSetting: (key: string, value: string) =>
    call<SettingsView>("set_setting", { key, value }),
  defenderExclusion: (add: boolean) =>
    call<boolean>("defender_exclusion", { add }),
  getStorageInfo: () => call<StorageInfo>("get_storage_info"),
  clearCache: () => call<StorageInfo>("clear_cache"),
  checkUpdates: () => call<UpdateInfo>("check_updates"),
  installUpdate: () => call<string>("install_update"),
  pickTrainerFile: () => call<string | null>("pick_trainer_file"),
  pickGameExe: () => call<string | null>("pick_game_exe"),
  openExternal: (url: string) => call<void>("open_external", { url }),
  revealPath: (path: string) => call<void>("reveal_path", { path }),
};

export type { LibraryEntry };

export const events = {
  onAttachState: (cb: (e: AttachStateEvent) => void) =>
    listen<AttachStateEvent>("attach-state", (ev) => cb(ev.payload)),
  onSyncProgress: (cb: (e: SyncProgress) => void) =>
    listen<SyncProgress>("sync-progress", (ev) => cb(ev.payload)),
  onOptionState: (cb: (e: InteractionView) => void) =>
    listen<InteractionView>("option-state", (ev) => cb(ev.payload)),
  onOverlayPayload: (cb: (e: OverlayPayload) => void) =>
    listen<OverlayPayload>("overlay-payload", (ev) => cb(ev.payload)),
  onAttachError: (cb: (e: { game_id: number; reason: string }) => void) =>
    listen<{ game_id: number; reason: string }>("attach-error", (ev) => cb(ev.payload)),
};

export type { UnlistenFn };
