import { Copy, Minus, Moon, Square, Sun, X } from "lucide-react";
import icon from "../../src-tauri/icons/128x128.png";
import { games, type GameId, type Theme } from "../types/packager";

export function TopBar({ game, theme, locked, maximized, onGame, onTheme, onMinimize, onMaximize, onClose }: {
  game: GameId; theme: Theme; locked: boolean; maximized: boolean;
  onGame: (game: GameId) => void; onTheme: () => void;
  onMinimize: () => void; onMaximize: () => void; onClose: () => void;
}) {
  return <header className="titlebar" data-tauri-drag-region onDoubleClick={(e) => {
    if ((e.target as HTMLElement).closest("button")) return;
    onMaximize();
  }}>
    <div className="titlebar-brand" data-tauri-drag-region>
      <img src={icon} alt="" width="20" height="20" draggable={false} />
      <span data-tauri-drag-region>Loyal Packager</span>
    </div>

    <div className="mode-switcher" role="group" aria-label="选择游戏">
      {(Object.keys(games) as GameId[]).map((id) => (
        <button type="button" key={id} data-game={id} aria-pressed={game === id} disabled={locked} onClick={() => onGame(id)}>
          {games[id].label}
        </button>
      ))}
    </div>

    <div className="titlebar-controls">
      <button type="button" className="chrome-btn" onClick={onTheme} title="切换浅色 / 深色" aria-label="切换主题">
        {theme === "dark" ? <Sun size={14} /> : <Moon size={14} />}
      </button>
      <span className="chrome-sep" />
      <button type="button" className="chrome-btn" onClick={onMinimize} title="最小化" aria-label="最小化">
        <Minus size={14} />
      </button>
      <button type="button" className="chrome-btn" onClick={onMaximize} title={maximized ? "还原" : "最大化"} aria-label={maximized ? "还原" : "最大化"}>
        {maximized ? <Copy size={11.5} /> : <Square size={11.5} />}
      </button>
      <button type="button" className="chrome-btn chrome-close" onClick={onClose} title="关闭" aria-label="关闭">
        <X size={14} />
      </button>
    </div>
  </header>;
}
