import { Box, Wrench } from "lucide-react";
import { games, type GameId, type GameInfo, type Lookup } from "../types/packager";
import { Modal, Switch } from "./Controls";

export function SettingsModal({ game, info, strict, locked, onToggle, onDismiss }: {
  game: GameId; info: Lookup<GameInfo>; strict: boolean; locked: boolean; onToggle: () => void; onDismiss: () => void;
}) {
  const p = info.data?.profile;
  return <Modal title="设置" onDismiss={onDismiss}>
    <div className="profile-summary"><Box size={18} /><div><strong>{p?.display_name ?? games[game].fullName}</strong>
      <code>{p?.engine_version ?? games[game].engine} <span> / </span> {p?.expected_root ?? games[game].root}</code></div></div>
    <h3 className="modal-label"><Wrench size={13} /> 工具状态</h3>
    <div className="tool-list">
      {info.data?.tools.map((tool) => <div className="tool-row" key={tool.name} title={tool.path || undefined}>
        <div><code>{tool.name}</code>{tool.path && <small>{tool.path}</small>}</div>
        <span className={tool.path ? "tool-ready" : tool.required ? "warning" : "muted"}><i className={`dot ${tool.path ? "ready" : tool.required ? "missing" : "pending"}`} />
          {tool.path ? "就绪" : tool.required ? "缺失" : "预留"}</span>
      </div>)}
      {!info.data && <p className="muted">{info.error || (info.loading ? "正在检查工具…" : "等待桌面工具连接")}</p>}
    </div>
    <div className="verify-setting"><Switch label="严格校验 (retoc verify)" checked={game === "nte" || strict}
      disabled={locked || game === "nte"} onChange={onToggle} />
      <p>{game === "nte" ? "NTE 始终在完整性校验失败时停止发布。" : "SP 当前为 UE5.4 实验通道（预留魔改修复钩子）。启用后校验失败将停止发布。"}</p>
    </div>
  </Modal>;
}
