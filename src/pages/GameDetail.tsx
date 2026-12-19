import { useEffect, useMemo, useState } from "react";
import { motion } from "framer-motion";
import {
  ArrowLeft,
  Play,
  Square,
  Link2,
  Unlink,
  Download,
  Save,
  Trash2,
  Gauge,
  FileBox,
  ShieldAlert,
} from "lucide-react";
import { useAppStore, showError } from "../stores/app";
import { api } from "../lib/tauri";
import { kindLabel, sourceLabel } from "../lib/types";
import { StatusChip } from "../components/StatusChip";
import { VersionSelect, AntiCheatBanner, MismatchBanner } from "../components/VersionSelect";
import { OptionRow } from "../components/OptionRow";
import { Button, Card, SectionTitle, Spinner, Toggle, HotkeyChip } from "../components/ui";
import { ConfirmInline } from "../components/Modal";
import { cn } from "../components/ui";

export function GameDetailPage({ gameId }: { gameId: number }) {
  const detail = useAppStore((s) => s.detail);
  const detailFor = useAppStore((s) => s.detailFor);
  const refreshDetail = useAppStore((s) => s.refreshDetail);
  const refreshLibrary = useAppStore((s) => s.refreshLibrary);
  const setRoute = useAppStore((s) => s.setRoute);
  const showToast = useAppStore((s) => s.showToast);
  const overlayHotkey = useAppStore((s) => s.settings?.overlay_hotkey ?? "Alt+M");

  const [busy, setBusy] = useState(false);
  const [presetName, setPresetName] = useState("");
  const [savingPreset, setSavingPreset] = useState(false);
  const [confirmUnbind, setConfirmUnbind] = useState(false);
  const [hydrating, setHydrating] = useState(false);

  useEffect(() => {
    void refreshDetail(gameId);
  }, [gameId, refreshDetail]);

  const d =
    detail && (detail.game.id === gameId || detailFor === gameId) ? detail : null;

  // A local duplicate may have merged into its catalog twin during
  // hydration — follow the merge so later actions target the owning row.
  useEffect(() => {
    if (d && d.game.id !== gameId) {
      setRoute({ name: "game", id: d.game.id });
    }
  }, [d, gameId, setRoute]);
  const attachment = d?.attachment ?? null;
  const selected = useMemo(() => {
    if (!d) return null;
    return d.builds.find((b) => b.build.id === d.selected_build_id) ?? d.builds[0] ?? null;
  }, [d]);

  if (!d) {
    return (
      <div className="flex h-full items-center justify-center text-dim">
        <Spinner className="h-5 w-5" />
      </div>
    );
  }

  const isAttached = d.state === "attached" || attachment !== null;
  const blocked = d.state === "blocked";
  const mismatch =
    selected !== undefined &&
    selected !== null &&
    selected.score < 600 &&
    d.binding !== null;

  const attach = async () => {
    setBusy(true);
    try {
      await api.attachGame(gameId);
      await refreshDetail(gameId);
      await refreshLibrary();
      showToast("Attached");
    } catch (e) {
      showError(e);
      await refreshDetail(gameId);
    } finally {
      setBusy(false);
    }
  };

  const detach = async () => {
    setBusy(true);
    try {
      await api.detachGame(gameId);
      await refreshDetail(gameId);
      await refreshLibrary();
      showToast("Detached");
    } catch (e) {
      showError(e);
    } finally {
      setBusy(false);
    }
  };

  const bindExe = async () => {
    setBusy(true);
    try {
      const path = await api.pickGameExe();
      if (!path) return;
      await api.bindExe(gameId, path, null);
      showToast("Executable bound — builds re-matched");
      await refreshDetail(gameId);
      await refreshLibrary();
    } catch (e) {
      showError(e);
    } finally {
      setBusy(false);
    }
  };

  const unbind = async () => {
    setBusy(true);
    try {
      await api.unbindGame(gameId);
      setConfirmUnbind(false);
      showToast("Unbound");
      await refreshDetail(gameId);
      await refreshLibrary();
    } catch (e) {
      showError(e);
    } finally {
      setBusy(false);
    }
  };

  const selectBuild = async (buildId: number) => {
    try {
      await api.selectBuild(gameId, buildId);
      await refreshDetail(gameId);
    } catch (e) {
      showError(e);
    }
  };

  const downloadBuild = async (buildId: number) => {
    try {
      showToast("Downloading build to cache…");
      const path = await api.downloadBuild(buildId);
      showToast(`Saved ${path.split("\\").pop() ?? path}`);
    } catch (e) {
      showError(e);
    }
  };

  const hydrate = async () => {
    setHydrating(true);
    try {
      const out = await api.hydrateGame(gameId);
      if (out.message) showToast(out.message);
      await refreshDetail(gameId);
    } catch (e) {
      showError(e);
    } finally {
      setHydrating(false);
    }
  };

  const toggleOption = async (optionId: string) => {
    try {
      const v = await api.toggleOption(gameId, optionId);
      useAppStore.getState().applyInteraction(v);
    } catch (e) {
      showError(e);
    }
  };

  const setOptionValue = async (optionId: string, value: number) => {
    try {
      const v = await api.setOptionValue(gameId, optionId, value);
      useAppStore.getState().applyInteraction(v);
    } catch (e) {
      showError(e);
    }
  };

  const savePreset = async () => {
    if (!attachment) {
      showError("Attach the trainer before saving a preset.");
      return;
    }
    const name = presetName.trim();
    if (!name) {
      showError("Name the preset first.");
      return;
    }
    setSavingPreset(true);
    try {
      const payload: Record<string, number> = {};
      for (const o of attachment.options) {
        if (o.active) payload[o.id] = o.kind === "toggle" ? 1 : o.value;
      }
      await api.savePreset(gameId, name, JSON.stringify(payload));
      setPresetName("");
      showToast(`Preset “${name}” saved`);
      await refreshDetail(gameId);
    } catch (e) {
      showError(e);
    } finally {
      setSavingPreset(false);
    }
  };

  const applyPreset = async (presetId: number) => {
    try {
      const v = await api.applyPreset(gameId, presetId);
      useAppStore.getState().applyInteraction(v);
      showToast("Preset applied");
    } catch (e) {
      showError(e);
    }
  };

  const deletePreset = async (presetId: number) => {
    try {
      await api.deletePreset(presetId);
      await refreshDetail(gameId);
    } catch (e) {
      showError(e);
    }
  };

  const hero = d.game.hero_url ?? d.game.cover_url;

  return (
    <div className="h-full overflow-y-auto">
      <div className="relative">
        <div className="h-[168px] w-full overflow-hidden bg-surface">
          {hero ? (
            <img src={hero} alt="" className="h-full w-full object-cover" draggable={false} />
          ) : (
            <div className="flex h-full w-full items-center justify-center bg-gradient-to-br from-surface2 via-raised to-canvas">
              <span className="text-5xl font-semibold text-faint/60">
                {d.game.title.slice(0, 2).toUpperCase()}
              </span>
            </div>
          )}
          <div className="absolute inset-0 bg-gradient-to-t from-canvas via-canvas/30 to-transparent" />
        </div>
        <button
          type="button"
          onClick={() => setRoute({ name: "library" })}
          className="absolute left-4 top-4 inline-flex h-8 items-center gap-1.5 rounded-md border border-line2 bg-canvas/70 px-2.5 text-[12px] text-dim backdrop-blur hover:text-fg"
        >
          <ArrowLeft size={13} /> Library
        </button>
      </div>

      <div className="mx-auto grid max-w-[1240px] grid-cols-[1fr_380px] gap-5 px-5 pb-10 pt-2 max-[1100px]:grid-cols-1">
        {/* Left column */}
        <motion.div initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.16 }} className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="text-[20px] font-semibold text-fg">{d.game.title}</h1>
            <span className="rounded border border-line bg-raised px-1.5 py-px text-[10px] font-semibold uppercase text-dim">
              {sourceLabel(d.game.source_id)}
            </span>
            <StatusChip state={d.state} label={d.state_label} />
          </div>
          <p className="mt-1 text-[12px] text-faint">
            {d.meta.game_version ? `Game v${d.meta.game_version} · ` : ""}
            {d.builds.length} builds · {d.meta.option_count ?? "—"} options indexed
            {d.last_played ? ` · last played ${new Date(d.last_played * 1000).toLocaleDateString()}` : ""}
          </p>

          <div className="mt-4 flex flex-col gap-3">
            <AntiCheatBanner reason={blocked ? (d.blocked_reason ?? "An anti-cheat is active in this game.") : null} />
            {mismatch && selected ? <MismatchBanner label={selected.label} /> : null}
            {attachment?.notes.map((n, i) => (
              <div key={i} className="rounded-[10px] border border-line bg-raised px-3 py-2 text-[12px] leading-snug text-dim">
                {n}
              </div>
            ))}
          </div>

          <div className="mt-5">
            <SectionTitle
              right={
                d.builds.length === 0 ? (
                  <Button variant="ghost" onClick={() => void hydrate()} disabled={hydrating}>
                    {hydrating ? <Spinner /> : null} Fetch trainers
                  </Button>
                ) : undefined
              }
            >
              Options
            </SectionTitle>
            <Card className="overflow-hidden">
              {attachment ? (
                attachment.options.length === 0 ? (
                  <p className="px-4 py-6 text-[13px] leading-relaxed text-dim">
                    This trainer has no per-option list — it reacts to its own hotkeys
                    directly while attached{attachment.mode_label ? ` (${attachment.mode_label})` : ""}.
                    Use the trainer window or its advertised chords below.
                  </p>
                ) : (
                  attachment.options.map((o) => (
                    <OptionRow
                      key={o.id}
                      option={o}
                      disabled={busy}
                      onToggle={(id) => void toggleOption(id)}
                      onSetValue={(id, v) => void setOptionValue(id, v)}
                    />
                  ))
                )
              ) : (
                <p className="px-4 py-6 text-[13px] leading-relaxed text-dim">
                  Attach a trainer to drive its options here. Hotkey trainers are
                  pulsed through their own advertised chords; native TOML trainers
                  write memory directly; .CT tables run inside Cheat Engine.
                </p>
              )}
            </Card>
          </div>

          <div className="mt-5">
            <SectionTitle>Presets</SectionTitle>
            <Card className="p-3">
              <div className="flex items-center gap-2">
                <input
                  value={presetName}
                  onChange={(e) => setPresetName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") void savePreset();
                  }}
                  placeholder="Preset name — e.g. Story casual"
                  className="h-8 min-w-0 flex-1 rounded-md border border-line bg-surface px-2.5 text-[13px] text-fg outline-none placeholder:text-faint focus:border-line2"
                />
                <Button variant="secondary" onClick={() => void savePreset()} disabled={savingPreset || !attachment}>
                  {savingPreset ? <Spinner /> : <Save size={13} />} Save current
                </Button>
              </div>
              {!attachment ? (
                <p className="mt-2 text-[12px] text-faint">Attach first — a preset is a snapshot of the live option state.</p>
              ) : null}
              <div className="mt-2 flex flex-col">
                {d.presets.length === 0 ? (
                  <p className="px-1 py-2 text-[12px] text-faint">No presets yet for this game.</p>
                ) : (
                  d.presets.map((p) => (
                    <div key={p.id} className="flex items-center gap-2 border-b border-line px-1 py-2 last:border-b-0">
                      <div className="min-w-0 flex-1">
                        <p className="truncate text-[13px] font-medium text-fg">{p.name}</p>
                        <p className="text-[11px] text-faint">{p.updated_at}</p>
                      </div>
                      <Button variant="ghost" onClick={() => void applyPreset(p.id)} disabled={!attachment}>
                        Apply
                      </Button>
                      <button
                        type="button"
                        aria-label={`Delete preset ${p.name}`}
                        onClick={() => void deletePreset(p.id)}
                        className="inline-flex h-7 w-7 items-center justify-center rounded-md text-faint hover:bg-surface2 hover:text-danger"
                      >
                        <Trash2 size={13} />
                      </button>
                    </div>
                  ))
                )}
              </div>
            </Card>
          </div>
        </motion.div>

        {/* Right rail */}
        <motion.aside
          initial={{ opacity: 0, y: 4 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.16, delay: 0.04 }}
          className="flex min-w-0 flex-col gap-4"
        >
          <Card className="p-3.5">
            <SectionTitle>Trainer build</SectionTitle>
            <VersionSelect
              builds={d.builds}
              selectedId={d.selected_build_id}
              disabled={busy}
              onSelect={(id) => void selectBuild(id)}
              onDownload={(id) => void downloadBuild(id)}
            />
            {selected ? (
              <div className="mt-2.5 flex flex-col gap-1 text-[12px] text-dim">
                <Row k="Kind" v={kindLabel(selected.build.kind)} />
                <Row k="Source" v={sourceLabel(selected.build.source_id)} />
                <Row k="Match" v={`${selected.label} (${selected.score})`} />
                {selected.build.release_date ? <Row k="Released" v={selected.build.release_date} /> : null}
                {selected.build.file_size ? <Row k="Size" v={selected.build.file_size} /> : null}
                {selected.build.sha256 ? (
                  <Row k="SHA-256" v={`${selected.build.sha256.slice(0, 16)}…`} mono />
                ) : null}
                {selected.build.filename ? <Row k="File" v={selected.build.filename} mono /> : null}
              </div>
            ) : null}
            <div className="mt-3 flex gap-2">
              <Button
                variant="ghost"
                className="flex-1 border border-line2"
                disabled={!selected || busy}
                onClick={() => selected && void downloadBuild(selected.build.id)}
              >
                <Download size={13} /> Download
              </Button>
              {d.meta.source_url ? (
                <Button
                  variant="ghost"
                  className="border border-line2"
                  onClick={() => void api.openExternal(d.meta.source_url!).catch(showError)}
                >
                  Source page
                </Button>
              ) : null}
            </div>
          </Card>

          <Card className="p-3.5">
            <SectionTitle>Game executable</SectionTitle>
            {d.binding ? (
              <div className="flex flex-col gap-1 text-[12px] text-dim">
                <Row k="Version" v={d.binding.exe_version ? `v${d.binding.exe_version}` : "—"} />
                {d.binding.product_version ? <Row k="Product" v={d.binding.product_version} /> : null}
                <Row k="SHA-256" v={`${(d.binding.sha256 ?? "—").slice(0, 16)}…`} mono />
                <p className="mt-1 break-all font-mono text-[11px] leading-relaxed text-faint" title={d.binding.exe_path}>
                  {d.binding.exe_path}
                </p>
                <label className="mt-2 flex items-center justify-between gap-2">
                  <span className="text-[12px] text-dim">Auto-attach when the game starts</span>
                  <Toggle
                    checked={d.binding.auto_attach}
                    ariaLabel="Auto-attach"
                    onChange={(v) => {
                      void api
                        .setAutoAttach(gameId, v)
                        .then(() => refreshDetail(gameId))
                        .catch(showError);
                    }}
                  />
                </label>
                <div className="mt-2 flex gap-2">
                  <Button variant="secondary" disabled={busy} onClick={() => void bindExe()}>
                    <Link2 size={13} /> Rebind…
                  </Button>
                  <Button variant="danger" disabled={busy || isAttached} onClick={() => setConfirmUnbind(true)}>
                    <Unlink size={13} /> Unbind
                  </Button>
                </div>
                <ConfirmInline
                  open={confirmUnbind}
                  text="Unbind this executable? Catalog matches keep, but auto-attach stops."
                  confirmLabel="Unbind"
                  danger
                  busy={busy}
                  onCancel={() => setConfirmUnbind(false)}
                  onConfirm={() => void unbind()}
                />
              </div>
            ) : (
              <div className="flex flex-col gap-2">
                <p className="text-[12px] leading-relaxed text-dim">
                  Bind the game .exe to fingerprint its version and match builds
                  against the build you actually have.
                </p>
                <Button variant="primary" disabled={busy} onClick={() => void bindExe()}>
                  <FileBox size={13} /> Choose game executable…
                </Button>
              </div>
            )}
          </Card>

          <Card className="p-3.5">
            <SectionTitle>Attach</SectionTitle>
            {attachment ? (
              <div className="flex flex-col gap-2">
                <div className="flex items-center gap-2 text-[12px] text-dim">
                  <Gauge size={13} className="text-ok" />
                  <span>
                    {attachment.mode_label} · PID {attachment.pid}
                  </span>
                </div>
                <div className="flex items-center gap-2 text-[12px] text-dim">
                  <HotkeyChip value={overlayHotkey} />
                  <span>overlay in game</span>
                </div>
                <Button variant="danger" disabled={busy} onClick={() => void detach()} className="w-full">
                  {busy ? <Spinner /> : <Square size={13} />} Detach trainer
                </Button>
              </div>
            ) : (
              <div className="flex flex-col gap-2">
                {blocked ? (
                  <p className="flex items-start gap-1.5 text-[12px] leading-snug text-danger">
                    <ShieldAlert size={13} className="mt-px shrink-0" />
                    {d.blocked_reason ?? "Blocked by the anti-cheat guardrail."}
                  </p>
                ) : null}
                <Button
                  variant="primary"
                  className="w-full"
                  disabled={busy || !d.binding}
                  onClick={() => void attach()}
                >
                  {busy ? <Spinner /> : <Play size={13} />}
                  {d.binding ? "Attach trainer" : "Bind an executable first"}
                </Button>
                <p className="text-[11px] leading-snug text-faint">
                  Single-player only. Native and .CT builds are refused while a
                  known anti-cheat is running; standalone trainers never write
                  game memory.
                </p>
              </div>
            )}
            <p className={cn("mt-2", "hidden")} aria-hidden />
          </Card>

          {d.meta.source_url ? (
            <p className="px-1 text-[11px] leading-relaxed text-faint">
              Catalog entry:{" "}
              <button
                type="button"
                className="text-dim underline-offset-2 hover:underline"
                onClick={() => void api.openExternal(d.meta.source_url!).catch(showError)}
              >
                {d.meta.source_url.replace(/^https?:\/\//, "")}
              </button>
            </p>
          ) : null}
        </motion.aside>
      </div>
    </div>
  );
}

function Row({ k, v, mono }: { k: string; v: string; mono?: boolean }) {
  return (
    <div className="flex items-baseline justify-between gap-3">
      <span className="shrink-0 text-faint">{k}</span>
      <span className={cn("min-w-0 truncate text-right text-fg", mono && "font-mono text-[11px]")}>{v}</span>
    </div>
  );
}

