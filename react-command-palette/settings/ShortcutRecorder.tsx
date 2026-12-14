import { useEffect, useRef, useState } from "react";
import { invoke } from "../bridge";
import type { BindingStatus } from "../launcher";

export function ShortcutRecorder({ value, onSave, onCancel, clearable = true }: { value: string | null; onSave: (value: string | null) => Promise<void>; onCancel: () => void; clearable?: boolean }) {
  const [capturing, setCapturing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const capture = useRef<string | null>(null);
  const save = useRef(onSave);
  save.current = onSave;
  const cancel = useRef(onCancel);
  cancel.current = onCancel;

  useEffect(() => {
    if (!capturing) return;
    let live = true;
    let pending = false;
    const release = async () => {
      const id = capture.current;
      capture.current = null;
      if (id !== null) {
        const statuses = await invoke<BindingStatus[]>("end_shortcut_capture", { capture_id: id });
        const failures = statuses?.filter(s => s.error).map(s => s.error).join("; ");
        if (failures) throw new Error(failures);
      }
    };
    const stop = () => { setCapturing(false); cancel.current(); };
    const keydown = async (e: KeyboardEvent) => {
      e.preventDefault(); e.stopPropagation();
      if (e.isComposing || pending || capture.current === null) return;
      if (e.key === "Escape") { stop(); return; }
      if (["Meta", "Control", "Alt", "Shift"].includes(e.key)) return;
      const mods = [e.metaKey && "Super", e.ctrlKey && "Control", e.altKey && "Alt", e.shiftKey && "Shift"].filter(Boolean);
      if (!mods.length) { setError("Include Command, Control, Option, or Shift."); return; }
      const key = e.code === "Space" ? "Space" : /^Key[A-Z]$/.test(e.code) ? e.code.slice(3) : /^Digit[0-9]$/.test(e.code) ? e.code.slice(5) : e.key;
      pending = true; setBusy(true); setError(null);
      try { await save.current([...mods, key].join("+")); await release(); setCapturing(false); }
      catch (e) { setError(String(e)); }
      finally { pending = false; setBusy(false); }
    };
    void invoke<string>("begin_shortcut_capture").then(async id => {
      if (!live) { await invoke("end_shortcut_capture", { capture_id: id }); return; }
      capture.current = id;
    }).catch(e => { setError(String(e)); setCapturing(false); });
    window.addEventListener("keydown", keydown, true);
    window.addEventListener("blur", stop);
    return () => {
      live = false;
      window.removeEventListener("keydown", keydown, true);
      window.removeEventListener("blur", stop);
      void release().catch(e => setError(String(e)));
    };
  }, [capturing]);

  return <div className="shortcut-recorder">
    <div className="flex items-center gap-2">
      <button type="button" className="launcher-button" disabled={busy} onClick={() => { setError(null); setCapturing(v => !v); }}>
        {busy ? "Saving…" : capturing ? "Press shortcut · Esc to cancel" : value || "Record shortcut"}
      </button>
      {clearable && value && !capturing && <button type="button" className="launcher-button" disabled={busy} onClick={async () => { setBusy(true); setError(null); try { await onSave(null); } catch (e) { setError(String(e)); } finally { setBusy(false); } }}>Clear</button>}
    </div>
    {error && <p role="alert" className="launcher-error">{error}</p>}
  </div>;
}
