import { FileWarning } from "lucide-react";
import { Modal } from "./Controls";

export function OverwriteModal({ dir, files, onConfirm, onDismiss }: {
  dir: string; files: string[]; onConfirm: () => void; onDismiss: () => void;
}) {
  return <Modal title="覆盖已有文件？" onDismiss={onDismiss}>
    <p className="modal-description">目标目录已有以下文件。继续打包会在验证完成后替换它们。</p>
    <code className="overwrite-dir">{dir}</code>
    <ul className="overwrite-files">{files.map((name) => <li key={name}><FileWarning size={15} />{name}</li>)}</ul>
    <div className="modal-actions"><button type="button" className="secondary-button" onClick={onDismiss}>返回</button>
      <button type="button" className="build-button" onClick={onConfirm}>覆盖并打包</button></div>
  </Modal>;
}
