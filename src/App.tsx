import { useCallback, useEffect, useRef, useState } from "react";
import * as api from "./lib/api";
import { useLookup } from "./lib/useLookup";
import { TopBar } from "./components/TopBar";
import { SourceStage } from "./components/SourceStage";
import { ExportPane, type Notice, type Phase } from "./components/ExportPane";
import { OverwriteModal } from "./components/OverwriteModal";
import { games, initialSettings, type BuildOptions, type GameId, type GameSettings,
  type OutputPreview, type Settings, type Stage } from "./types/packager";

interface Pending { options: BuildOptions; preview: OutputPreview }
type DirectoryKey = "source_dir" | "output_dir";

function formatBytes(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let i = 0;
  while (value >= 1024 && i < units.length - 1) { value /= 1024; i++; }
  return `${value.toFixed(value >= 100 ? 0 : 1)} ${units[i]}`;
}

export default function App() {
  const [settings, setSettings] = useState(initialSettings);
  const latest = useRef(settings);
  const [ready, setReady] = useState(false);
  const [phase, setPhaseState] = useState<Phase>("idle");
  const phaseRef = useRef<Phase>("idle");
  const [stage, setStage] = useState<Stage>();
  const [percent, setPercent] = useState(0);
  const [notice, setNotice] = useState<Notice>();
  const [maximized, setMaximized] = useState(false);
  const [pending, setPending] = useState<Pending>();
  const [drag, setDrag] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const game = settings.active_game;
  const form = settings.games[game];
  const locked = !ready || phase !== "idle";
  const phaseTo = (value: Phase) => { phaseRef.current = value; setPhaseState(value); };
  const showError = useCallback((e: unknown) => setNotice({ kind: "error", text: String(e) }), []);

  useEffect(() => {
    if (!api.native) { setReady(true); return; }
    let live = true;
    api.loadSettings().then((saved) => {
      if (live) { latest.current = saved; setSettings(saved); }
    }).catch((e: unknown) => { if (live) showError(e); }).finally(() => { if (live) setReady(true); });
    const closing = api.onClose(showError);
    const syncMax = () => { void api.isWindowMaximized().then((v) => { if (live) setMaximized(v); }).catch(() => {}); };
    syncMax();
    const resized = api.onWindowResized(syncMax);
    const focus = () => setRefresh((r) => r + 1);
    window.addEventListener("focus", focus);
    return () => {
      live = false;
      void closing.then((off) => off()).catch(showError);
      void resized.then((off) => off()).catch(() => {});
      window.removeEventListener("focus", focus);
    };
  }, [showError]);

  const update = useCallback((change: (old: Settings) => Settings) => {
    const value = change(latest.current);
    latest.current = value;
    setSettings(value);
    if (api.native) void api.saveSettings(value).catch(showError);
  }, [showError]);

  const editGame = useCallback((id: GameId, changes: Partial<GameSettings>) => {
    update((s) => ({ ...s, games: { ...s.games, [id]: { ...s.games[id], ...changes } } }));
    setStage(undefined);
    setNotice(undefined);
  }, [update]);

  useEffect(() => { document.documentElement.dataset.theme = settings.theme; }, [settings.theme]);

  const info = useLookup(api.native ? JSON.stringify([game, refresh]) : null, () => api.info(game));
  const scan = useLookup(api.native && form.source_dir.trim() ? JSON.stringify([game, form.source_dir, refresh]) : null,
    () => api.scan(game, form.source_dir), 180);
  const preview = useLookup(api.native && form.mod_name ? JSON.stringify([game, form.output_dir, form.mod_name, form.auto_number, refresh]) : null,
    () => api.preview(form.output_dir, form.mod_name, form.auto_number), 100);

  useEffect(() => {
    if (!api.native || locked) return;
    let live = true;
    const subscription = api.onDrop((value) => { if (live) setDrag(value); }, async (paths) => {
      if (!live) return;
      try {
        if (paths.length !== 1 || !await api.isDirectory(paths[0])) throw new Error("请拖入一个资源文件夹。");
        if (live && latest.current.active_game === game && phaseRef.current === "idle") editGame(game, { source_dir: paths[0] });
      } catch (e) { if (live) showError(e); }
    });
    return () => { live = false; setDrag(false); void subscription.then((off) => off()).catch(showError); };
  }, [game, locked, editGame, showError]);

  const browse = async (field: DirectoryKey) => {
    try {
      const path = await api.browse(field === "source_dir" ? "选择源目录" : "选择输出目录");
      if (path && latest.current.active_game === game && phaseRef.current === "idle") editGame(game, { [field]: path });
    } catch (e) { showError(e); }
  };

  const openDir = (path: string) => { void api.openDirectory(path).catch(showError); };
  const openDropDir = (path: string) => { void api.openAssetDropDir(path, game).catch(showError); };
  const useDefaultWs = async () => {
    try {
      const dir = await api.defaultWorkspace(game);
      if (latest.current.active_game === game && phaseRef.current === "idle") editGame(game, { source_dir: dir });
    } catch (e) { showError(e); }
  };

  const buildId = useRef(0);
  const run = async (job: Pending) => {
    setPending(undefined);
    setNotice(undefined);
    phaseTo("starting");
    setStage("Preparing");
    setPercent(0);
    const id = ++buildId.current;
    let receivedTerminal = false;
    let replied = false;
    try {
      const result = await api.startBuild(job.options, job.preview.existing, (event) => {
        if (id !== buildId.current || receivedTerminal) return;
        if (!replied) {
          if (phaseRef.current === "starting") phaseTo("running");
          setStage(event.stage);
          setPercent(event.percent);
        }
        receivedTerminal = ["Completed", "Cancelled", "Failed"].includes(event.stage);
      });
      replied = true;
      setStage("Completed");
      setPercent(100);
      setNotice({
        kind: "success",
        text: `已发布 ${job.preview.name} · ${formatBytes(result.total_bytes)}`,
        openDir: result.output_dir,
      });
    } catch (e) {
      replied = true;
      const cancelled = String(e) === "构建已取消。";
      setStage(cancelled ? "Cancelled" : "Failed");
      if (!cancelled) setNotice({ kind: "error", text: String(e) });
    } finally { phaseTo("idle"); setRefresh((r) => r + 1); }
  };

  const start = async () => {
    if (phaseRef.current !== "idle") return;
    setNotice(undefined);
    phaseTo("checking");
    const options: BuildOptions = { game, ...form };
    try {
      const resolved = await api.preview(options.output_dir, options.mod_name, options.auto_number);
      const job = { options, preview: resolved };
      if (resolved.existing.length) { setPending(job); phaseTo("confirm"); }
      else await run(job);
    } catch (e) { phaseTo("idle"); setStage("Failed"); showError(e); }
  };

  const cancel = async () => {
    if (phaseRef.current !== "running") return;
    phaseTo("cancelling");
    await api.cancelBuild().catch((e: unknown) => {
      if (phaseRef.current === "cancelling") phaseTo("running");
      showError(e);
    });
  };

  const canStart = ready && api.native && Boolean(form.source_dir.trim() && form.output_dir.trim() && form.mod_name.trim());

  return <div className={`studio-shell ${maximized ? "is-max" : ""}`} data-game={game}>
    <TopBar game={game} theme={settings.theme} locked={locked} maximized={maximized}
      onGame={(active_game) => { if (active_game !== game) { update((s) => ({ ...s, active_game })); setStage(undefined); setNotice(undefined); } }}
      onTheme={() => { if (ready) update((s) => ({ ...s, theme: s.theme === "dark" ? "light" : "dark" })); }}
      onMinimize={() => { if (api.native) void api.minimizeWindow().catch(showError); }}
      onMaximize={() => { if (api.native) void api.toggleMaximizeWindow().catch(showError); }}
      onClose={() => { if (api.native) void api.closeWindow().catch(showError); }} />

    <main className="split-canvas">
      <SourceStage path={form.source_dir} root={games[game].root} dropSubpath={games[game].dropSubpath}
        scan={scan} drag={drag} disabled={locked}
        onBrowse={() => void browse("source_dir")} onOpenDrop={() => openDropDir(form.source_dir)}
        onUseDefault={() => void useDefaultWs()}
        onUseSuggested={(suggested) => editGame(game, { source_dir: suggested })}
        onClear={() => editGame(game, { source_dir: "" })} />

      <ExportPane game={game} form={form} preview={preview} detected={info.data?.detected_output}
        phase={phase} stage={stage} percent={percent} notice={notice} canStart={canStart} disabled={locked}
        onEdit={(changes) => editGame(game, changes)}
        onBrowseOutput={() => void browse("output_dir")} onOpenOutput={() => openDir(form.output_dir)}
        onOpenPath={openDir} onStart={() => void start()} onCancel={() => void cancel()} />
    </main>

    {pending && <OverwriteModal dir={pending.options.output_dir} files={pending.preview.existing}
      onDismiss={() => { setPending(undefined); phaseTo("idle"); }}
      onConfirm={() => { if (phaseRef.current === "confirm") void run(pending); }} />}
  </div>;
}
