import { useEffect, useId, useRef, type ReactNode } from "react";
import { X } from "lucide-react";

export function Switch({ label, checked, onChange, disabled = false }: {
  label: string; checked: boolean; disabled?: boolean; onChange: () => void;
}) {
  return <button type="button" className="switch-control" role="switch" aria-checked={checked}
    disabled={disabled} onClick={onChange}>
    <span>{label}</span><span className="switch-track" aria-hidden="true"><i /></span>
  </button>;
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
      <div className="modal-heading"><h2 id={id}>{title}</h2><button type="button" className="icon-button" onClick={onDismiss} aria-label="关闭"><X size={16} /></button></div>
      {children}
    </div>
  </dialog>;
}
