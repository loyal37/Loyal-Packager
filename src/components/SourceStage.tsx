import { ArrowUpRight, CheckCircle2, CircleAlert, ExternalLink, FolderOpen, FolderUp, Package, Sparkles } from "lucide-react";
import type { Lookup, ScanReport } from "../types/packager";

function formatBytes(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let i = 0;
  while (value >= 1024 && i < units.length - 1) { value /= 1024; i++; }
  return `${value.toFixed(value >= 100 ? 0 : 1)} ${units[i]}`;
}

function folderName(path: string) {
  const cleaned = path.replace(/[\\/]+$/, "");
  const parts = cleaned.split(/[\\/]/);
  return parts[parts.length - 1] || cleaned;
}

export function SourceStage({
  path, root, dropSubpath, scan, drag, disabled,
  onBrowse, onOpenDrop, onUseDefault, onUseSuggested, onClear,
}: {
  path: string; root: string; dropSubpath: string; scan: Lookup<ScanReport>; drag: boolean; disabled: boolean;
  onBrowse: () => void; onOpenDrop: () => void; onUseDefault: () => void; onUseSuggested: (rootPath: string) => void; onClear: () => void;
}) {
  const hasPath = Boolean(path.trim());
  const report = scan.data;
  const isEmptyReadyWorkspace = Boolean(report && report.file_count === 0 && report.has_game_root);
  const warning = isEmptyReadyWorkspace ? undefined : (scan.error || report?.warnings.join(" · "));

  return <section className={`source-stage ${drag ? "is-dragging" : ""} ${hasPath ? "has-source" : ""}`}>
    <div className="stage-backdrop" aria-hidden="true" />
    <div className="stage-glow" aria-hidden="true" />
    {!hasPath ? (
      <div className="drop-wrap">
        <button type="button" className="drop-zone" disabled={disabled} onClick={onBrowse}>
          <div className="drop-icon"><FolderUp size={26} /></div>
          <strong className="drop-title">{drag ? "松开以导入资源目录" : "拖入 Cook 好的资源文件夹"}</strong>
          <span className="drop-sub">或点击此处浏览 · 建议包含 <code>{root}</code></span>
        </button>
        <button type="button" className="default-ws-btn" disabled={disabled} onClick={onUseDefault}>
          <Sparkles size={13} /> 使用工具内置目录（自动建好 {dropSubpath}）
        </button>
      </div>
    ) : (
      <div className="asset-card">
        <div className="card-ornament" aria-hidden="true"><span /></div>
        <div className="asset-top">
          <div className="asset-badge"><Package size={20} /></div>
          <div className="asset-title-group">
            <h2 title={path}>{folderName(path)}</h2>
            <p title={path}>{path}</p>
          </div>
        </div>

        <div className="asset-metrics">
          <div className="metric">
            <strong>{report ? report.uasset_count : "—"}</strong>
            <span>UASSET</span>
          </div>
          <div className="metric">
            <strong>{report ? report.uexp_count : "—"}</strong>
            <span>UEXP</span>
          </div>
          <div className="metric">
            <strong>{report ? report.ubulk_count : "—"}</strong>
            <span>UBULK</span>
          </div>
          <div className="metric">
            <strong>{report ? formatBytes(report.total_bytes) : "—"}</strong>
            <span>总大小</span>
          </div>
        </div>

        <div className={`asset-health ${warning ? "is-warn" : isEmptyReadyWorkspace ? "" : report ? "is-ok" : ""}`} title={warning || undefined}>
          {warning ? <CircleAlert size={14} /> : <CheckCircle2 size={14} />}
          <span>
            {warning
              || (isEmptyReadyWorkspace
                ? `目录已就绪 · 请将资源放到 ${dropSubpath}`
                : scan.loading
                  ? "正在扫描资源结构…"
                  : `已扫描 ${report?.file_count ?? 0} 个文件 · 结构正常`)}
          </span>
          {report?.suggested_root && !disabled && (
            <button type="button" className="fix-root-btn" title={report.suggested_root}
              onClick={() => onUseSuggested(report.suggested_root!)}>
              <ArrowUpRight size={12} /> 切到 {folderName(report.suggested_root)}
            </button>
          )}
        </div>

        <div className="asset-actions">
          <button type="button" className="ghost-btn accent-btn" onClick={onOpenDrop}><ExternalLink size={14} /> 打开放入目录</button>
          <button type="button" className="ghost-btn" disabled={disabled} onClick={onBrowse}><FolderOpen size={14} /> 更换目录</button>
          <button type="button" className="ghost-btn muted-btn" disabled={disabled} onClick={onClear}>清除</button>
        </div>

        {drag && <div className="drag-overlay"><FolderUp size={24} /><span>松开以替换当前源目录</span></div>}
      </div>
    )}
  </section>;
}
