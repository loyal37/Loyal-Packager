import { useCallback, useEffect, useRef, useState } from "react";
import { Check, CircleAlert, ExternalLink, LoaderCircle, Play, Square } from "lucide-react";
import * as api from "./lib/api";
import { useLookup } from "./lib/useLookup";
import { TopBar } from "./components/TopBar";
import { SourceCard } from "./components/SourceCard";
import { OutputSection } from "./components/OutputSection";
import { SettingsModal } from "./components/SettingsModal";
import { OverwriteModal } from "./components/OverwriteModal";
import { games, initialSettings, type BuildOptions, type GameId, type GameSettings,
  type OutputPreview, type Settings, type Stage } from "./types/packager";

type Phase = "idle" | "checking" | "confirm" | "starting" | "running" | "cancelling";
interface Pending { options: BuildOptions; preview: OutputPreview }
interface Notice { kind: "success" | "error"; text: string; openDir?: string }
type DirectoryKey = "source_dir" | "output_dir";

const stageLabels: Record<Stage, string> = {
  Preparing: "准备资源", Copying: "复制副本", PrePackFix: "预打包修复", Packaging: "生成 IoStore",
  Verifying: "验证容器", Publishing: "发布三件套", Completed: "打包完成", Failed: "构建失败", Cancelled: "已取消",
};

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
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [maximized, setMaximized] = useState(false);
  const [pending, setPending] = useState<Pending>();
  const [drag, setDrag] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const game = settings.active_game;
  const form = settings.games[game];
  const locked = !ready || phase !== "idle";
  const running = phase === "starting" || phase === "running" || phase === "cancelling";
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

  const info = useLookup(api.native ? JSON.stringify([game, refresh, settingsOpen]) : null, () => api.info(game));
  const scan = useLookup(api.native && form.source_dir.trim() ? JSON.stringify([game, form.source_dir, refresh]) : null,
    () => api.scan(game, form.source_dir), 200);
  const preview = useLookup(api.native && form.mod_name ? JSON.stringify([game, form.output_dir, form.mod_name, form.auto_number, refresh]) : null,
    () => api.preview(form.output_dir, form.mod_name, form.auto_number), 110);

  useEffect(() => {
    if (!api.native || locked || settingsOpen) return;
    let live = true;
    const subscription = api.onDrop((value) => { if (live) setDrag(value); }, async (paths) => {
      if (!live) return;
      try {
        if (paths.length !== 1 || !await api.isDirectory(paths[0])) throw new Error("请拖入一个资源文件夹。");
        if (live && latest.current.active_game === game && phaseRef.current === "idle") editGame(game, { source_dir: paths[0] });
      } catch (e) { if (live) showError(e); }
    });
    return () => { live = false; setDrag(false); void subscription.then((off) => off()).catch(showError); };
  }, [game, locked, settingsOpen, editGame, showError]);

  const browse = async (field: DirectoryKey) => {
    try {
      const path = await api.browse(field === "source_dir" ? "选择源目录" : "选择输出目录");
      if (path && latest.current.active_game === game && phaseRef.current === "idle") editGame(game, { [field]: path });
    } catch (e) { showError(e); }
  };
  const openDir = (path: string) => { void api.openDirectory(path).catch(showError); };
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
        text: `已生成 ${job.preview.name} · ${formatBytes(result.total_bytes)}${result.verified ? "" : "（校验含警告）"}`,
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
      if (resolved.existing.length) { setSettingsOpen(false); setPending(job); phaseTo("confirm"); }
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

  return <div className={`app-frame ${maximized ? "maximized" : ""}`} data-game={game}>
    <TopBar game={game} theme={settings.theme} locked={locked} maximized={maximized}
      onGame={(active_game) => { if (active_game !== game) { update((s) => ({ ...s, active_game })); setStage(undefined); setNotice(undefined); } }}
      onTheme={() => { if (ready) update((s) => ({ ...s, theme: s.theme === "dark" ? "light" : "dark" })); }}
      onSettings={() => setSettingsOpen(true)}
      onMinimize={() => { if (api.native) void api.minimizeWindow().catch(showError); }}
      onMaximize={() => { if (api.native) void api.toggleMaximizeWindow().catch(showError); }}
      onClose={() => { if (api.native) void api.closeWindow().catch(showError); }} />
    <main className="workspace">
      <div className="workspace-card">
        <SourceCard path={form.source_dir} root={games[game].root} scan={scan} drag={drag} disabled={locked}
          onPath={(source_dir) => editGame(game, { source_dir })} onBrowse={() => void browse("source_dir")} onOpen={() => openDir(form.source_dir)} />
        <OutputSection game={game} form={form} preview={preview} detected={info.data?.detected_output} disabled={locked}
          onEdit={(changes) => editGame(game, changes)} onBrowse={() => void browse("output_dir")} onOpen={() => openDir(form.output_dir)} />
        <div className="card-footer">
          {running && <div className="progress-track" role="progressbar" aria-label="打包进度" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
            <div style={{ width: `${percent}%` }} />
          </div>}
          {notice && !running && <div className={`inline-notice ${notice.kind}`} title={notice.text}>
            {notice.kind === "success" ? <Check size={13} /> : <CircleAlert size={13} />}
            <span>{notice.text}</span>
            {notice.openDir && <button type="button" className="notice-link" onClick={() => openDir(notice.openDir!)}><ExternalLink size={12} /> 打开</button>}
          </div>}
          {running ? <div className="run-row">
            <div className="run-status"><LoaderCircle className="spin accent-text" size={14} /><span>{phase === "cancelling" ? "正在取消…" : stage ? stageLabels[stage] : "准备中"}</span><code>{percent}%</code></div>
            <button type="button" className="build-button cancel" disabled={phase !== "running"} onClick={() => void cancel()}><Square size={12} /> 取消</button>
          </div> : <button type="button" className="build-button full" disabled={!canStart || phase !== "idle"} onClick={() => void start()}>
            <Play size={14} fill="currentColor" /> 开始打包
          </button>}
        </div>
      </div>
    </main>
    {settingsOpen && <SettingsModal game={game} info={info} strict={form.verify_strict} locked={locked}
      onToggle={() => editGame(game, { verify_strict: !form.verify_strict })} onDismiss={() => setSettingsOpen(false)} />}
    {pending && <OverwriteModal dir={pending.options.output_dir} files={pending.preview.existing}
      onDismiss={() => { setPending(undefined); phaseTo("idle"); }} onConfirm={() => { if (phaseRef.current === "confirm") void run(pending); }} />}
  </div>;
}
