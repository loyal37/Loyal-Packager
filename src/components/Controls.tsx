import { useEffect, useId, useRef, type ReactNode } from "react";
import { ExternalLink, FolderOpen, X } from "lucide-react";

export function Switch({ label, checked, onChange, disabled = false }: {
  label: string; checked: boolean; disabled?: boolean; onChange: () => void;
}) {
  return <button type="button" className="switch-control" role="switch" aria-checked={checked}
    disabled={disabled} onClick={onChange}>
    <span>{label}</span><span className="switch-track" aria-hidden="true"><i /></span>
  </button>;
}

export function PathField({ id, label, value, placeholder, disabled, icon, onChange, onBrowse, onOpen }: {
  id: string; label: string; value: string; placeholder: string; disabled: boolean; icon: ReactNode;
  onChange: (value: string) => void; onBrowse: () => void; onOpen: () => void;
}) {
  return <div className="path-field">
    <span className="field-glyph">{icon}</span>
    <input id={id} value={value} placeholder={placeholder} disabled={disabled} spellCheck={false}
      autoComplete="off" onChange={(e) => onChange(e.target.value)} />
    <button type="button" className="icon-button field-action" title={`浏览${label}`} aria-label={`浏览${label}`}
      disabled={disabled} onClick={onBrowse}><FolderOpen size={16} /></button>
    <span className="field-divider" />
    <button type="button" className="icon-button field-action" title={`在资源管理器打开${label}`}
      aria-label={`在资源管理器打开${label}`} disabled={!value.trim()} onClick={onOpen}><ExternalLink size={14} /></button>
  </div>;
}

export function Modal({ title, onDismiss, children }: { title: string; onDismiss: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const dialog = ref.current!;
    const previous = document.activeElement;
    dialog.showModal();
    return () => { dialog.close(); if (previous instanceof HTMLElement) previous.focus(); };
  }, []);
  return <dialog ref={ref} className="modal" aria-labelledby={id}
    onCancel={(e) => { e.preventDefault(); onDismiss(); }}
    onClick={(e) => { if (e.target === e.currentTarget) onDismiss(); }}>
    <div className="modal-body">
      <div className="modal-heading"><h2 id={id}>{title}</h2><button type="button" className="icon-button" onClick={onDismiss} aria-label="关闭"><X size={17} /></button></div>
      {children}
    </div>
  </dialog>;
}
