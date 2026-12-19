import { useCallback, useEffect, useState } from "react";
import { motion } from "framer-motion";
import {
  Settings as SettingsIcon,
  RefreshCw,
  FolderOpen,
  Trash2,
  ShieldCheck,
  ShieldOff,
  Keyboard,
  HardDrive,
  RefreshCcw,
} from "lucide-react";
import { useAppStore, showError, formatBytes } from "../stores/app";
import { api } from "../lib/tauri";
import type { SettingsView, StorageInfo, UpdateInfo } from "../lib/types";
import { Button, Card, SectionTitle, Spinner, Toggle } from "../components/ui";
import { HotkeyCaptureButton } from "../components/HotkeyCapture";
import { ConfirmInline } from "../components/Modal";

function ToggleRow({
  label,
  hint,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  hint?: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <div className="flex items-center gap-3 border-b border-line px-3.5 py-2.5 last:border-b-0">
      <div className="min-w-0 flex-1">
        <p className="text-[13px] font-medium text-fg">{label}</p>
        {hint ? <p className="text-[12px] leading-snug text-faint">{hint}</p> : null}
      </div>
      <Toggle checked={checked} disabled={disabled} ariaLabel={label} onChange={onChange} />
    </div>
  );
}

export function SettingsPage() {
  const settings = useAppStore((s) => s.settings);
  const applySettings = useAppStore((s) => s.applySettings);
  const sync = useAppStore((s) => s.sync);
  const showToast = useAppStore((s) => s.showToast);
  const refreshLibrary = useAppStore((s) => s.refreshLibrary);

  const [storage, setStorage] = useState<StorageInfo | null>(null);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [checking, setChecking] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const [confirmDefenderOff, setConfirmDefenderOff] = useState(false);
  const [syncBusy, setSyncBusy] = useState(false);
  const [cePathDraft, setCePathDraft] = useState<string | null>(null);

  const loadStorage = useCallback(async () => {
    try {
      setStorage(await api.getStorageInfo());
    } catch (e) {
      showError(e);
    }
  }, []);

  useEffect(() => {
    void loadStorage();
  }, [loadStorage]);

  const setBool = async (key: string, value: boolean) => {
    setBusyKey(key);
    try {
      const next: SettingsView = await api.setSetting(key, value ? "true" : "false");
      applySettings(next);
    } catch (e) {
      showError(e);
    } finally {
      setBusyKey(null);
    }
  };

  const setHotkey = async (key: string, chord: string) => {
    setBusyKey(key);
    try {
      const next = await api.setSetting(key, chord);
      applySettings(next);
      showToast("Hotkey saved");
    } catch (e) {
      showError(e);
    } finally {
      setBusyKey(null);
    }
  };

  const defenderToggle = async (add: boolean) => {
    setBusyKey("defender");
    try {
      const ok = await api.defenderExclusion(add);
      const next = await api.getSettings();
      applySettings(next);
      showToast(ok ? "Cache folder excluded in Defender" : "Defender exclusion removed");
      void loadStorage();
    } catch (e) {
      showError(e);
    } finally {
      setBusyKey(null);
      setConfirmDefenderOff(false);
    }
  };

  const checkUpdates = async () => {
    setChecking(true);
    try {
      const info = await api.checkUpdates();
      setUpdate(info);
      if (!info.configured) showToast("Update channel is not configured for this build");
      else if (!info.available) showToast(`UNIMOD ${info.current_version} is up to date`);
    } catch (e) {
      showError(e);
    } finally {
      setChecking(false);
    }
  };

  const installUpdate = async () => {
    setInstalling(true);
    try {
      const msg = await api.installUpdate();
      showToast(msg);
    } catch (e) {
      showError(e);
    } finally {
      setInstalling(false);
    }
  };

  const clearCache = async () => {
    setBusyKey("clear");
    try {
      const info = await api.clearCache();
      setStorage(info);
      setConfirmClear(false);
      showToast("Trainer cache cleared");
      await refreshLibrary();
    } catch (e) {
      showError(e);
    } finally {
      setBusyKey(null);
    }
  };

  const syncSource = async (source: string | null) => {
    setSyncBusy(true);
    try {
      const snap = await api.syncProviders(source);
      useAppStore.setState({ sync: snap });
    } catch (e) {
      showError(e);
    } finally {
      setSyncBusy(false);
    }
  };

  const saveCePath = async () => {
    if (cePathDraft === null) return;
    setBusyKey("cepath");
    try {
      const next = await api.setSetting("cheat_engine_path", cePathDraft);
      applySettings(next);
      setCePathDraft(null);
      showToast("Cheat Engine path saved");
    } catch (e) {
      showError(e);
    } finally {
      setBusyKey(null);
    }
  };

  const pickCePath = async () => {
    try {
      const path = await api.pickGameExe();
      if (path) setCePathDraft(path);
    } catch (e) {
      showError(e);
    }
  };

  if (!settings) {
    return (
      <div className="flex h-full items-center justify-center text-dim">
        <Spinner className="h-5 w-5" />
      </div>
    );
  }

  const fling = sync.find((s) => s.source === "fling");
  const gcm = sync.find((s) => s.source === "gcm");

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto max-w-[760px] px-5 pb-10 pt-4">
        <h1 className="flex items-center gap-2 text-[15px] font-semibold text-fg">
          <SettingsIcon size={16} className="text-dim" /> Settings
        </h1>
        <p className="mt-0.5 text-[12px] text-faint">
          Persisted locally in the UNIMOD catalog database. Version {settings.app_version}.
        </p>

        <motion.div initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.16 }} className="mt-5 flex flex-col gap-5">
          {/* Sources */}
          <section>
            <SectionTitle>Trainer sources</SectionTitle>
            <Card className="overflow-hidden">
              <SourceRow
                name="FLiNG Trainer"
                detail={
                  fling?.state === "running"
                    ? `Syncing page ${fling.page}/${fling.total_pages || "…"}`
                    : fling?.state === "done"
                      ? `Indexed ${fling.cards} games`
                      : "Index + per-game option lists from flingtrainer.com"
                }
                busy={syncBusy}
                running={fling?.state === "running"}
                onSync={() => void syncSource("fling")}
              />
              <SourceRow
                name="Game Cheats Manager"
                detail={
                  gcm?.state === "running"
                    ? `Syncing… ${gcm.cards} trainers`
                    : gcm?.state === "done"
                      ? `Indexed ${gcm.cards} trainers`
                      : "Static JSON index of standalone trainer builds"
                }
                busy={syncBusy}
                running={gcm?.state === "running"}
                onSync={() => void syncSource("gcm")}
              />
              <div className="flex items-center gap-3 px-3.5 py-2.5">
                <div className="min-w-0 flex-1">
                  <p className="text-[13px] font-medium text-fg">Local &amp; .CT files</p>
                  <p className="text-[12px] text-faint">Imported from disk — no network. Use “Import trainer” in the Library.</p>
                </div>
              </div>
            </Card>
          </section>

          {/* Hotkeys */}
          <section>
            <SectionTitle>
              <span className="inline-flex items-center gap-1.5"><Keyboard size={12} /> Hotkeys</span>
            </SectionTitle>
            <Card className="overflow-hidden">
              <div className="flex items-center gap-3 border-b border-line px-3.5 py-2.5">
                <div className="min-w-0 flex-1">
                  <p className="text-[13px] font-medium text-fg">In-game overlay</p>
                  <p className="text-[12px] text-faint">Toggle the frameless overlay (Alt+M default).</p>
                </div>
                <HotkeyCaptureButton
                  value={settings.overlay_hotkey}
                  disabled={busyKey === "overlay_hotkey"}
                  onChange={(c) => void setHotkey("overlay_hotkey", c)}
                />
              </div>
              <div className="flex items-center gap-3 border-b border-line px-3.5 py-2.5">
                <div className="min-w-0 flex-1">
                  <p className="text-[13px] font-medium text-fg">Panic detach</p>
                  <p className="text-[12px] text-faint">Detach every trainer and hide the overlay instantly.</p>
                </div>
                <HotkeyCaptureButton
                  value={settings.panic_hotkey}
                  disabled={busyKey === "panic_hotkey"}
                  onChange={(c) => void setHotkey("panic_hotkey", c)}
                />
              </div>
              <div className="flex items-center gap-3 px-3.5 py-2.5">
                <div className="min-w-0 flex-1">
                  <p className="text-[13px] font-medium text-fg">Command palette</p>
                  <p className="text-[12px] text-faint">Fixed chord — press Ctrl+K anywhere in UNIMOD.</p>
                </div>
                <span className="inline-flex h-8 items-center rounded-md border border-line bg-surface px-2.5 font-mono text-[12px] text-dim">
                  Ctrl+K
                </span>
              </div>
            </Card>
          </section>

          {/* Behaviour */}
          <section>
            <SectionTitle>Behaviour</SectionTitle>
            <Card className="overflow-hidden">
              <ToggleRow
                label="Auto-attach checked games"
                hint="When a bound game starts and auto-attach is on for that binding, launch its selected trainer."
                checked={settings.auto_attach_default}
                disabled={busyKey === "auto_attach_default"}
                onChange={(v) => void setBool("auto_attach_default", v)}
              />
              <ToggleRow
                label="Start in tray"
                hint="Launch minimized to the system tray without showing the main window."
                checked={settings.start_in_tray}
                disabled={busyKey === "start_in_tray"}
                onChange={(v) => void setBool("start_in_tray", v)}
              />
              <ToggleRow
                label="Close button hides to tray"
                hint="The X button hides UNIMOD instead of quitting. Quit fully from the tray menu."
                checked={settings.minimize_to_tray}
                disabled={busyKey === "minimize_to_tray"}
                onChange={(v) => void setBool("minimize_to_tray", v)}
              />
              <ToggleRow
                label="Check for updates"
                hint="Allow manual update checks from this page."
                checked={settings.check_updates}
                disabled={busyKey === "check_updates"}
                onChange={(v) => void setBool("check_updates", v)}
              />
            </Card>
          </section>

          {/* Cheat Engine */}
          <section>
            <SectionTitle>Cheat Engine (.CT companion)</SectionTitle>
            <Card className="p-3.5">
              <div className="flex flex-col gap-2">
                <div className="flex items-center gap-2">
                  <input
                    value={cePathDraft ?? settings.cheat_engine_path}
                    onChange={(e) => setCePathDraft(e.target.value)}
                    placeholder="C:\\Program Files\\Cheat Engine 7.5\\CheatEngine.exe"
                    className="h-8 min-w-0 flex-1 rounded-md border border-line bg-surface px-2.5 font-mono text-[12px] text-fg outline-none placeholder:text-faint focus:border-line2"
                  />
                  <Button variant="secondary" onClick={() => void pickCePath()}>Browse…</Button>
                  <Button
                    variant="primary"
                    disabled={busyKey === "cepath" || cePathDraft === null}
                    onClick={() => void saveCePath()}
                  >
                    {busyKey === "cepath" ? <Spinner /> : null} Save
                  </Button>
                </div>
                <p className="text-[12px] text-faint">
                  {settings.cheat_engine_detected ? (
                    <>
                      Detected: <span className="font-mono text-dim">{settings.cheat_engine_detected}</span>
                    </>
                  ) : (
                    "Cheat Engine was not found in the usual install locations — set the path manually to attach .CT tables."
                  )}
                </p>
              </div>
            </Card>
          </section>

          {/* Windows / Defender */}
          <section>
            <SectionTitle>Windows</SectionTitle>
            <Card className="overflow-hidden">
              <div className="flex items-center gap-3 px-3.5 py-2.5">
                <div className="min-w-0 flex-1">
                  <p className="flex items-center gap-1.5 text-[13px] font-medium text-fg">
                    {settings.defender_excluded ? <ShieldCheck size={14} className="text-ok" /> : <ShieldOff size={14} className="text-faint" />}
                    Defender exclusion for the trainer cache
                  </p>
                  <p className="text-[12px] leading-snug text-faint">
                    Adds only the UNIMOD cache folder to Defender exclusions via an
                    elevated Add-MpPreference. You will get a UAC prompt.
                    {settings.defender_excluded ? " Currently excluded." : ""}
                  </p>
                </div>
                <Toggle
                  checked={settings.defender_excluded}
                  disabled={busyKey === "defender"}
                  ariaLabel="Defender exclusion"
                  onChange={(v) => {
                    if (v) void defenderToggle(true);
                    else setConfirmDefenderOff(true);
                  }}
                />
              </div>
              <ConfirmInline
                open={confirmDefenderOff}
                text="Remove the Defender exclusion for the UNIMOD cache folder?"
                confirmLabel="Remove exclusion"
                busy={busyKey === "defender"}
                onCancel={() => setConfirmDefenderOff(false)}
                onConfirm={() => void defenderToggle(false)}
              />
            </Card>
          </section>

          {/* Updates */}
          <section>
            <SectionTitle>Updates</SectionTitle>
            <Card className="p-3.5">
              <div className="flex items-center gap-3">
                <div className="min-w-0 flex-1">
                  <p className="text-[13px] font-medium text-fg">UNIMOD {settings.app_version}</p>
                  <p className="text-[12px] text-faint">
                    {!settings.update_channel_ready
                      ? "No update endpoint is configured in this build."
                      : update?.available
                        ? `Version ${update.version} is available${update.date ? ` (${update.date})` : ""}.`
                        : update
                          ? "You are on the latest configured release."
                          : "Check the configured release channel for a newer build."}
                  </p>
                  {update?.notes ? (
                    <pre className="mt-2 max-h-32 overflow-y-auto whitespace-pre-wrap rounded-md border border-line bg-surface px-2.5 py-2 font-mono text-[11px] leading-relaxed text-dim">
                      {update.notes}
                    </pre>
                  ) : null}
                </div>
                {update?.available ? (
                  <Button variant="primary" onClick={() => void installUpdate()} disabled={installing}>
                    {installing ? <Spinner /> : <RefreshCcw size={13} />} Install update
                  </Button>
                ) : (
                  <Button variant="secondary" onClick={() => void checkUpdates()} disabled={checking || !settings.check_updates}>
                    {checking ? <Spinner /> : <RefreshCw size={13} />} Check now
                  </Button>
                )}
              </div>
            </Card>
          </section>

          {/* Storage */}
          <section>
            <SectionTitle>
              <span className="inline-flex items-center gap-1.5"><HardDrive size={12} /> Storage</span>
            </SectionTitle>
            <Card className="p-3.5">
              {storage ? (
                <div className="flex flex-col gap-1.5 text-[12px] text-dim">
                  <StorageRow k="Trainer cache" v={`${formatBytes(storage.cache_bytes)} · ${storage.cache_files} files`} />
                  <StorageRow k="App data" v={formatBytes(storage.data_bytes)} />
                  <StorageRow k="Catalog database" v={formatBytes(storage.db_bytes)} />
                  <StorageRow
                    k="Catalog"
                    v={`${storage.games} games · ${storage.builds} builds · ${storage.bindings} bindings · ${storage.presets} presets`}
                  />
                  <p className="mt-1 break-all font-mono text-[11px] text-faint">{storage.cache_dir}</p>
                  <div className="mt-2 flex gap-2">
                    <Button
                      variant="secondary"
                      onClick={() => void api.revealPath(storage.cache_dir).catch(showError)}
                    >
                      <FolderOpen size={13} /> Open cache folder
                    </Button>
                    <Button variant="danger" disabled={busyKey === "clear"} onClick={() => setConfirmClear(true)}>
                      <Trash2 size={13} /> Clear cache
                    </Button>
                  </div>
                  <ConfirmInline
                    open={confirmClear}
                    text={`Delete ${storage.cache_files} cached trainer files (${formatBytes(storage.cache_bytes)})? Downloaded builds will be fetched again on demand.`}
                    confirmLabel="Clear cache"
                    danger
                    busy={busyKey === "clear"}
                    onCancel={() => setConfirmClear(false)}
                    onConfirm={() => void clearCache()}
                  />
                </div>
              ) : (
                <div className="flex items-center gap-2 text-dim"><Spinner /> Measuring storage…</div>
              )}
            </Card>
          </section>
        </motion.div>
      </div>
    </div>
  );
}

function SourceRow({
  name,
  detail,
  busy,
  running,
  onSync,
}: {
  name: string;
  detail: string;
  busy: boolean;
  running?: boolean;
  onSync: () => void;
}) {
  return (
    <div className="flex items-center gap-3 border-b border-line px-3.5 py-2.5 last:border-b-0">
      <div className="min-w-0 flex-1">
        <p className="text-[13px] font-medium text-fg">{name}</p>
        <p className="truncate text-[12px] text-faint">{detail}</p>
      </div>
      <Button variant="ghost" className="border border-line2" disabled={busy || running} onClick={onSync}>
        {running || busy ? <Spinner /> : <RefreshCw size={12} />} Sync now
      </Button>
    </div>
  );
}

function StorageRow({ k, v }: { k: string; v: string }) {
  return (
    <div className="flex items-baseline justify-between gap-3">
      <span className="shrink-0 text-faint">{k}</span>
      <span className="truncate text-right text-fg">{v}</span>
    </div>
  );
}
