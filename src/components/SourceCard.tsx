import { CircleAlert, Files, FolderInput } from "lucide-react";
import { PathField } from "./Controls";
import type { Lookup, ScanReport } from "../types/packager";

export function SourceCard({ path, root, scan, drag, disabled, onPath, onBrowse, onOpen }: {
  path: string; root: string; scan: Lookup<ScanReport>; drag: boolean; disabled: boolean;
  onPath: (path: string) => void; onBrowse: () => void; onOpen: () => void;
}) {
  const report = scan.data;
  const warning = scan.error || report?.warnings.join(" · ");
  const hasSummary = Boolean(report || scan.error || scan.loading);
  return <section className={`form-section source-section ${drag ? "dragging" : ""}`}>
    <div className="field-heading"><label htmlFor="source-dir">源目录</label></div>
    <PathField id="source-dir" label="源目录" value={path} placeholder={drag ? "松开以填入文件夹" : `拖入或选择资源目录 (${root})`}
      disabled={disabled} icon={<FolderInput size={16} />} onChange={onPath} onBrowse={onBrowse} onOpen={onOpen} />
    {hasSummary && <div className={`source-summary helper ${warning ? "warning" : ""}`} title={warning || (report ? `${report.uexp_count} .uexp · ${report.ubulk_count} .ubulk · ${report.total_bytes} B` : "")}>
      {warning ? <CircleAlert size={12} /> : <Files size={12} />}
      <span>{report ? `${report.file_count} 个文件 · ${report.uasset_count} uasset${warning ? ` · ${warning}` : ""}` :
        scan.error || "扫描中…"}</span>
    </div>}
  </section>;
}
