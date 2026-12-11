import { Check, CircleAlert, ExternalLink, FolderCheck, FolderOpen, LoaderCircle, Play, Square } from "lucide-react";
import type { GameId, GameSettings, Lookup, OutputPreview, Stage } from "../types/packager";
import { Switch } from "./Controls";

export type Phase = "idle" | "checking" | "confirm" | "starting" | "running" | "cancelling";
export interface Notice { kind: "success" | "error"; text: string; openDir?: string }

const stageLabels: Record<Stage, string> = {
  Preparing: "正在准备资源", Copying: "正在复制安全副本", PrePackFix: "正在修复形态键",
  Packaging: "正在生成 IoStore", Verifying: "正在验证容器", Publishing: "正在发布三件套",
  Completed: "打包完成", Failed: "构建失败", Cancelled: "已取消",
};

export function ExportPane({
  game, form, preview, detected, phase, stage, percent, notice, canStart, disabled,
  onEdit, onBrowseOutput, onOpenOutput, onOpenPath, onStart, onCancel,
}: {
  game: GameId; form: GameSettings; preview: Lookup<OutputPreview>; detected?: string | null;
  phase: Phase; stage?: Stage; percent: number; notice?: Notice; canStart: boolean; disabled: boolean;
  onEdit: (changes: Partial<GameSettings>) => void;
  onBrowseOutput: () => void; onOpenOutput: () => void; onOpenPath: (path: string) => void;
  onStart: () => void; onCancel: () => void;
}) {
  const running = phase === "starting" || phase === "running" || phase === "cancelling";
  const exists = Boolean(preview.data?.existing.length);
  const resolvedName = preview.data?.name || form.mod_name.trim() || "Mod_P";

  return <section className="export-pane">
    <div className="export-inner">
      <div className="export-fields">
        <div className="field-block">
          <div className="field-label-row">
            <label htmlFor="output-dir">输出目录</label>
            {game === "silver_palace" && detected && detected !== form.output_dir && (
              <button type="button" className="quick-chip" disabled={disabled} title={detected}
                onClick={() => onEdit({ output_dir: detected })}>
                <FolderCheck size={12} /> 填入 MOD 目录
              </button>
            )}
          </div>
          <div className="input-shell">
            <input id="output-dir" value={form.output_dir} placeholder="选择三件套发布目录"
              disabled={disabled} spellCheck={false} autoComplete="off"
              onChange={(e) => onEdit({ output_dir: e.target.value })} />
            <button type="button" className="input-icon-btn" title="浏览输出目录" aria-label="浏览输出目录"
              disabled={disabled} onClick={onBrowseOutput}><FolderOpen size={15} /></button>
            <button type="button" className="input-icon-btn" title="在资源管理器中打开" aria-label="打开输出目录"
              disabled={!form.output_dir.trim()} onClick={onOpenOutput}><ExternalLink size={14} /></button>
          </div>
        </div>

        <div className="field-block">
          <div className="field-label-row">
            <label htmlFor="mod-name">模组名称</label>
            <Switch label="自动编号" checked={form.auto_number} disabled={disabled}
              onChange={() => onEdit({ auto_number: !form.auto_number })} />
          </div>
          <div className="input-shell">
            <input id="mod-name" value={form.mod_name} placeholder="例如 elyms_P"
              disabled={disabled} spellCheck={false} autoComplete="off"
              onChange={(e) => onEdit({ mod_name: e.target.value })} />
          </div>
          {preview.error ? (
            <div className="field-error"><CircleAlert size={13} /><span>{preview.error}</span></div>
          ) : (
            <div className="output-chips">
              {(["pak", "utoc", "ucas"] as const).map((ext) => {
                const fileName = `${resolvedName}.${ext}`;
                const willOverwrite = preview.data?.existing.includes(fileName);
                return <span key={ext} className={`file-chip ${willOverwrite ? "is-overwrite" : ""}`} title={fileName}>
                  {fileName}
                </span>;
              })}
              {exists && <span className="overwrite-tag">将覆盖</span>}
            </div>
          )}
        </div>
      </div>

      <div className="export-footer">
        {notice && !running && (
          <div className={`result-banner ${notice.kind}`} title={notice.text}>
            {notice.kind === "success" ? <Check size={14} /> : <CircleAlert size={14} />}
            <span>{notice.text}</span>
            {notice.openDir && (
              <button type="button" className="result-open" onClick={() => onOpenPath(notice.openDir!)}>
                <ExternalLink size={12} /> 打开目录
              </button>
            )}
          </div>
        )}

        {running ? (
          <div className="running-panel">
            <div className="running-header">
              <div className="running-label">
                <LoaderCircle size={14} className="spin accent-text" />
                <span>{phase === "cancelling" ? "正在取消…" : stage ? stageLabels[stage] : "正在启动…"}</span>
              </div>
              <span className="running-pct">{percent}%</span>
            </div>
            <div className="running-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
              <div style={{ width: `${percent}%` }} />
            </div>
            <button type="button" className="cancel-btn" disabled={phase !== "running"} onClick={onCancel}>
              <Square size={12} /> 取消打包
            </button>
          </div>
        ) : (
          <button type="button" className="primary-cta" disabled={!canStart || phase !== "idle"} onClick={onStart}>
            <span className="cta-orb" aria-hidden="true"><Play size={12} fill="currentColor" /></span>
            <span>开始打包</span>
          </button>
        )}
      </div>
    </div>
  </section>;
}
