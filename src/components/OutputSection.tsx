import { ArrowDownToLine, ArrowRight, CircleAlert, FolderCheck, Hash } from "lucide-react";
import type { GameId, GameSettings, Lookup, OutputPreview } from "../types/packager";
import { PathField, Switch } from "./Controls";

export function OutputSection({ game, form, preview, detected, disabled, onEdit, onBrowse, onOpen }: {
  game: GameId; form: GameSettings; preview: Lookup<OutputPreview>; detected?: string | null; disabled: boolean;
  onEdit: (changes: Partial<GameSettings>) => void; onBrowse: () => void; onOpen: () => void;
}) {
  const exists = Boolean(preview.data?.existing.length);
  return <>
    <section className="form-section">
      <div className="field-heading"><label htmlFor="output-dir">输出目录</label>
        {game === "silver_palace" && detected && detected !== form.output_dir &&
          <button type="button" className="detected-pill" title={detected} disabled={disabled} onClick={() => onEdit({ output_dir: detected })}><FolderCheck size={11} /> 自动填入 MOD 目录</button>}
      </div>
      <PathField id="output-dir" label="输出目录" value={form.output_dir} placeholder="选择三件套输出目录" disabled={disabled}
        icon={<ArrowDownToLine size={15} />} onChange={(output_dir) => onEdit({ output_dir })} onBrowse={onBrowse} onOpen={onOpen} />
    </section>
    <section className="form-section name-section">
      <div className="field-heading"><label htmlFor="mod-name">模组名称</label>
        <Switch label="自动编号" checked={form.auto_number} disabled={disabled} onChange={() => onEdit({ auto_number: !form.auto_number })} />
      </div>
      <div className="path-field"><span className="field-glyph"><Hash size={14} /></span>
        <input id="mod-name" value={form.mod_name} placeholder="例如 elyms_P" disabled={disabled}
          spellCheck={false} autoComplete="off" onChange={(e) => onEdit({ mod_name: e.target.value })} />
      </div>
      {(preview.error || preview.data) && <div className={`output-preview helper ${exists || preview.error ? "warning" : ""}`} title={preview.data?.existing.join(" · ") || preview.error}>
        {exists || preview.error ? <CircleAlert size={12} /> : <ArrowRight size={12} />}
        {preview.error ? <span>{preview.error}</span> : preview.data &&
          <><code>{preview.data.name}.<span>{"{pak, utoc, ucas}"}</span></code>{exists && <span className="overwrite-hint">将覆盖</span>}</>}
      </div>}
    </section>
  </>;
}
