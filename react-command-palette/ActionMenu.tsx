import { useEffect, useRef, useState } from "react";
import type { BackendResult } from "./bridge";
import { customizable, isMac, type LauncherAction, type LauncherSnapshot, setShortcut, updateLauncher } from "./launcher";
import { ShortcutRecorder } from "./settings/ShortcutRecorder";

export function ActionMenu({ result, snapshot, onClose, onExecute, onChanged }: { result: BackendResult; snapshot: LauncherSnapshot | null; onClose: () => void; onExecute: (action: LauncherAction) => Promise<void>; onChanged: () => void }) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [editor, setEditor] = useState<"alias" | "shortcut" | null>(null);
  const [alias, setAlias] = useState(snapshot?.document.records[result.id]?.alias ?? "");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const running = useRef(false);
  const doc = snapshot?.document;
  const edit = async (operation: () => Promise<unknown>, close = true) => {
    if (running.current) return;
    running.current = true; setBusy(true); setError(null);
    try { await operation(); onChanged(); if (close) onClose(); }
    catch (e) { setError(String(e)); }
    finally { running.current = false; setBusy(false); }
  };
  const path = /^(app:|file:)/.test(result.id);
  const actions: { title: string; run: () => void }[] = [
    { title: path ? "Open" : "Run Command", run: () => void edit(() => onExecute("primary")) },
    ...(path ? [{ title: "Copy Path", run: () => void edit(() => onExecute("copy_path")) }, ...(isMac ? [{ title: "Reveal in Finder", run: () => void edit(() => onExecute("reveal")) }] : [])] : []),
    ...(customizable(result.id) ? [
      { title: doc?.favorites.includes(result.id) ? "Remove from Favorites" : "Add to Favorites", run: () => void edit(() => updateLauncher({ kind: "favorite", id: result.id, enabled: !doc?.favorites.includes(result.id) })) },
      { title: doc?.records[result.id]?.alias ? "Edit Alias" : "Set Alias", run: () => setEditor("alias") },
      { title: doc?.records[result.id]?.shortcut ? "Edit Shortcut" : "Set Shortcut", run: () => setEditor("shortcut") },
    ] : []),
    { title: doc?.show_details ? "Hide Details" : "Show Details", run: () => void edit(() => updateLauncher({ kind: "show_details", enabled: !doc?.show_details })) },
  ];
  const filtered = actions.filter(a => a.title.toLowerCase().includes(query.toLowerCase()));
  useEffect(() => { input.current?.focus(); }, [editor]);
  return <section className="action-menu" role="dialog" aria-label={`Actions for ${result.title}`} onKeyDown={e => {
    e.stopPropagation();
    if (e.nativeEvent.isComposing) return;
    if (e.key === "Escape") { e.preventDefault(); if (editor) setEditor(null); else onClose(); }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") { e.preventDefault(); onClose(); return; }
    if (editor || e.target !== input.current || e.repeat) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); setIndex(i => filtered.length ? (i + (e.key === "ArrowDown" ? 1 : -1) + filtered.length) % filtered.length : 0); }
    if (e.key === "Enter") { e.preventDefault(); if (!busy) filtered[index]?.run(); }
  }}>
    <div className="action-heading"><span>{editor ? editor === "alias" ? "Command alias" : "Global shortcut" : result.title}</span><button aria-label="Close actions" onClick={onClose}>Esc</button></div>
    {editor === "alias" ? <form onSubmit={e => { e.preventDefault(); void edit(() => updateLauncher({ kind: "alias", id: result.id, alias: alias.trim() || null })); }}>
      <label htmlFor="command-alias">Type an alias to find this command</label>
      <input id="command-alias" ref={input} value={alias} onChange={e => setAlias(e.target.value)} maxLength={64} placeholder="e.g. work" autoComplete="off" />
      <p className="secondary-text">Leave empty to remove the alias.</p>
      <button className="launcher-button" disabled={busy}>Save alias</button>
    </form> : editor === "shortcut" ? <ShortcutRecorder value={doc?.records[result.id]?.shortcut ?? null} onSave={async value => { await setShortcut(result.id, value); onChanged(); }} onCancel={() => {}} /> : <>
      <input ref={input} aria-label="Search actions" placeholder="Search actions…" value={query} onChange={e => { setQuery(e.target.value); setIndex(0); }} role="combobox" aria-expanded aria-controls="action-list" aria-activedescendant={filtered[index] ? `action-${index}` : undefined} />
      <ul id="action-list" role="listbox" aria-label="Command actions">{filtered.map((action, i) => <li key={action.title} role="option" aria-selected={i === index} id={`action-${i}`}><button disabled={busy} className={i === index ? "selected" : ""} onMouseMove={() => setIndex(i)} onClick={action.run}>{action.title}{i === index && <kbd>↵</kbd>}</button></li>)}</ul>
      {!filtered.length && <p className="secondary-text">No matching actions</p>}
    </>}
    {error && <p role="alert" className="launcher-error">{error}</p>}
  </section>;
}
