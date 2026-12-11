import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import type { BuildOptions, BuildProgress, BuildResult, GameId, GameInfo, OutputPreview, ScanReport, Settings } from "../types/packager";

export const native = isTauri();
export const loadSettings = () => invoke<Settings>("load_settings");
let queue = Promise.resolve();
let revision = 0;
export function saveSettings(settings: Settings) {
  const current = ++revision;
  queue = queue.catch(() => {}).then(async () => {
    if (current === revision) await invoke("save_settings", { settings });
  });
  return queue;
}

export const info = (game: GameId) => invoke<GameInfo>("game_info", { game });
export const scan = (game: GameId, path: string) => invoke<ScanReport>("scan_source_dir", { game, path });
export const preview = (outputDir: string, modName: string, autoNumber: boolean) =>
  invoke<OutputPreview>("preview_output", { outputDir, modName, autoNumber });
export const browse = (title: string) => open({ directory: true, multiple: false, title });
export const defaultWorkspace = (game: GameId) => invoke<string>("default_workspace", { game });
export const openDirectory = (path: string) => invoke<void>("open_directory", { path });
export const openAssetDropDir = (path: string, game: GameId) => invoke<void>("open_asset_drop_dir", { path, game });
export const isDirectory = (path: string) => invoke<boolean>("is_directory", { path });
export const cancelBuild = () => invoke<void>("cancel_build");
export const minimizeWindow = () => getCurrentWindow().minimize();
export const toggleMaximizeWindow = () => getCurrentWindow().toggleMaximize();
export const isWindowMaximized = () => getCurrentWindow().isMaximized();
export const onWindowResized = (cb: () => void) => getCurrentWindow().onResized(cb);
export const closeWindow = () => getCurrentWindow().close();
export function startBuild(options: BuildOptions, approved: string[], receive: (event: BuildProgress) => void) {
  const onEvent = new Channel<BuildProgress>();
  onEvent.onmessage = receive;
  return invoke<BuildResult>("start_build", { options, approved, onEvent });
}
export const onDrop = (highlight: (v: boolean) => void, drop: (paths: string[]) => void) =>
  getCurrentWebview().onDragDropEvent(({ payload }) => {
    highlight(payload.type === "enter" || payload.type === "over");
    if (payload.type === "drop") drop(payload.paths);
  });
export const onClose = (onError: (e: unknown) => void) =>
  getCurrentWindow().onCloseRequested(async (event) => {
    event.preventDefault();
    try { await queue; } catch (error) { onError(error); }
    await invoke("close_workspace");
  });
