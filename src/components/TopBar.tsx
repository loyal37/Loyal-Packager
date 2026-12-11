import { Copy, Minus, Moon, Settings2, Square, Sun, X } from "lucide-react";
import icon from "../../src-tauri/icons/128x128.png";
import { games, type GameId, type Theme } from "../types/packager";

export function TopBar({ game, theme, locked, maximized, onGame, onTheme, onSettings, onMinimize, onMaximize, onClose }: {
  game: GameId; theme: Theme; locked: boolean; maximized: boolean;
  onGame: (game: GameId) => void; onTheme: () => void; onSettings: () => void;
  onMinimize: () => void; onMaximize: () => void; onClose: () => void;
}) {
  return <header className="topbar" data-tauri-drag-region onDoubleClick={(e) => {
    if ((e.target as HTMLElement).closest("button")) return;
    onMaximize();
  }}>
    <div className="brand" data-tauri-drag-region>
      <img src={icon} alt="" width="24" height="24" draggable={false} />
      <span data-tauri-drag-region>Loyal Packager</span>
    </div>
    <div className="game-switch" role="group" aria-label="选择游戏">
      {(Object.keys(games) as GameId[]).map((id) => <button type="button" key={id} data-game={id}
        aria-pressed={game === id} disabled={locked} onClick={() => onGame(id)}>
        {games[id].label}
      </button>)}
    </div>
    <div className="top-actions">
      <button type="button" className="icon-button" onClick={onTheme} title="切换主题" aria-label="切换主题">
        {theme === "dark" ? <Sun size={15} /> : <Moon size={15} />}
      </button>
      <button type="button" className="icon-button" onClick={onSettings} title="设置" aria-label="设置">
        <Settings2 size={15} />
      </button>
      <span className="top-divider" />
      <button type="button" className="icon-button win-btn" onClick={onMinimize} title="最小化" aria-label="最小化">
        <Minus size={15} />
      </button>
      <button type="button" className="icon-button win-btn" onClick={onMaximize} title={maximized ? "还原" : "最大化"} aria-label={maximized ? "还原" : "最大化"}>
        {maximized ? <Copy size={12} /> : <Square size={12} />}
      </button>
      <button type="button" className="icon-button win-btn win-close" onClick={onClose} title="关闭" aria-label="关闭">
        <X size={15} />
      </button>
    </div>
  </header>;
}
