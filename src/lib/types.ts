// Mirrors of the Rust serde structs in the Tauri shell (snake_case on the
// wire — serde keeps the Rust field names, so these types do too).

export type BuildKind =
  | "standalone"
  | "auto_updating"
  | "cheat_table"
  | "native"
  | "local";

export type OptionKind = "toggle" | "slider" | "number" | "submenu";

export type AttachState =
  | "idle"
  | "resolving"
  | "ready"
  | "waiting"
  | "attached"
  | "mismatch"
  | "blocked"
  | "detaching";

export interface OptionDef {
  ordinal: number;
  label: string;
  hotkey: string | null;
  group: string;
  has_submenu: boolean;
  kind: OptionKind;
}

export interface Game {
  id: number;
  title: string;
  slug: string;
  cover_url: string | null;
  hero_url: string | null;
  aliases: string | null;
  source_id: string;
}

export interface TrainerBuild {
  id: number;
  game_id: number;
  source_id: string;
  kind: BuildKind;
  version_range: string | null;
  option_count: number | null;
  release_date: string | null;
  download_url: string | null;
  filename: string | null;
  file_size: string | null;
  sha256: string | null;
  options: OptionDef[];
}

export interface Binding {
  game_id: number;
  exe_path: string;
  exe_version: string | null;
  product_version: string | null;
  pe_timestamp: number | null;
  file_size: number | null;
  sha256: string | null;
  steam_buildid: string | null;
  selected_build_id: number | null;
  auto_attach: boolean;
}

export interface Preset {
  id: number;
  game_id: number;
  name: string;
  payload: string;
  updated_at: string;
}

export interface SettingsView {
  overlay_hotkey: string;
  panic_hotkey: string;
  auto_attach_default: boolean;
  start_in_tray: boolean;
  minimize_to_tray: boolean;
  check_updates: boolean;
  defender_excluded: boolean;
  cheat_engine_path: string;
  cheat_engine_detected: string | null;
  overlay_collapsed: boolean;
  update_channel_ready: boolean;
  app_version: string;
  data_dir: string;
  cache_dir: string;
}

export interface SyncProgress {
  source: string;
  state: "idle" | "running" | "done" | "error";
  page: number;
  total_pages: number;
  cards: number;
  details: number;
  message: string;
}

export interface SourceCount {
  source_id: string;
  label: string;
  count: number;
}

export interface CatalogCard {
  game: Game;
  build_count: number;
  sources: string[];
  option_count: number | null;
  updated: string | null;
  game_version: string | null;
  bound: boolean;
}

export interface CatalogPage {
  items: CatalogCard[];
  total_games: number;
  counts: SourceCount[];
}

export interface RankedBuild {
  build: TrainerBuild;
  score: number;
  label: string;
  recommended: boolean;
}

export interface LibraryEntry {
  game: Game;
  binding: Binding;
  build_count: number;
  selected_build: TrainerBuild | null;
  top_label: string | null;
  recommended: boolean;
  state: AttachState;
  state_label: string;
  mode_label: string | null;
  last_played: number | null;
  update_available: boolean;
}

export interface CatalogMeta {
  source_url: string | null;
  option_count: number | null;
  updated: string | null;
  game_version: string | null;
  hydrated: boolean;
}

export interface ActiveOptionView {
  ordinal: number;
  id: string;
  label: string;
  hotkey: string | null;
  kind: OptionKind;
  active: boolean;
  value: number;
}

export interface InteractionView {
  game_id: number;
  build_id: number;
  kind: BuildKind;
  kind_label: string;
  mode_label: string;
  pid: number;
  options: ActiveOptionView[];
  notes: string[];
}

export interface OverlayEntry {
  game_id: number;
  game_title: string;
  kind: BuildKind;
  mode_label: string;
  pid: number;
  options: ActiveOptionView[];
  notes: string[];
}

export interface OverlayPayload {
  visible: boolean;
  collapsed: boolean;
  entries: OverlayEntry[];
}

export interface AttachStateEvent {
  game_id: number;
  state: AttachState;
  state_label: string;
  blocked_reason: string | null;
}

export interface BootstrapView {
  settings: SettingsView;
  library: LibraryEntry[];
  catalog: CatalogPage;
  sync: SyncProgress[];
}

export interface GameDetailView {
  game: Game;
  binding: Binding | null;
  builds: RankedBuild[];
  selected_build_id: number | null;
  recommended_build_id: number | null;
  state: AttachState;
  state_label: string;
  blocked_reason: string | null;
  meta: CatalogMeta;
  attachment: InteractionView | null;
  presets: Preset[];
  last_played: number | null;
}

export interface DetectedEntry {
  title: string;
  exe_path: string;
  launcher: string;
  build_id: string | null;
  game_id: number | null;
  bound: boolean;
}

export interface HydrateOutcome {
  hydrated: boolean;
  builds_added: number;
  message: string | null;
}

export interface ImportOutcome {
  game_id: number;
  build_id: number;
  kind: BuildKind;
  message: string;
}

export interface StorageInfo {
  cache_bytes: number;
  cache_files: number;
  data_bytes: number;
  db_bytes: number;
  games: number;
  builds: number;
  bindings: number;
  presets: number;
  cache_dir: string;
  data_dir: string;
}

export interface UpdateInfo {
  configured: boolean;
  available: boolean;
  version: string | null;
  current_version: string;
  notes: string | null;
  date: string | null;
}

export const SOURCE_LABELS: Record<string, string> = {
  fling: "FLiNG",
  gcm: "GCM",
  local: "Local",
  ct: ".CT",
};

export function sourceLabel(id: string): string {
  return SOURCE_LABELS[id] ?? id;
}

export function kindLabel(kind: BuildKind): string {
  switch (kind) {
    case "standalone":
      return "Standalone";
    case "auto_updating":
      return "Auto-updating";
    case "cheat_table":
      return "Cheat table";
    case "native":
      return "Native";
    case "local":
      return "Local";
  }
}
