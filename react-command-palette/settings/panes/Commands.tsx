import { useEffect, useState } from "react";
import { listen } from "../../bridge";
import { listCommands, setShortcut, updateLauncher, type CommandCustomization } from "../../launcher";
import { ShortcutRecorder } from "../ShortcutRecorder";

export function CommandsPane() {
  const [query, setQuery] = useState("");
  const [rows, setRows] = useState<CommandCustomization[]>([]);
  const [revision, setRevision] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    let live = true;
    setLoading(true);
    const timer = setTimeout(() => { void listCommands(query).then(rows => { if (live) { setRows(rows); setLoading(false); } }).catch(e => { if (live) { setError(String(e)); setLoading(false); } }); }, 60);
    return () => { live = false; clearTimeout(timer); };
  }, [query, revision]);
  useEffect(() => {
    let live = true;
    const subscriptions = ["supersearch://launcher-changed", "supersearch://shortcut-status"].map(event => listen(event, () => { if (live) setRevision(n => n + 1); }));
    return () => { live = false; subscriptions.forEach(p => { void p.then(un => un()); }); };
  }, []);
  const mutate = async (operation: () => Promise<unknown>) => {
    setError(null);
    try { await operation(); setRevision(n => n + 1); } catch (e) { setError(String(e)); }
  };
  return <div className="command-settings">
    <p className="secondary-text">Pin your most-used commands, give them aliases, or run them with a global shortcut.</p>
    <input aria-label="Search commands to customize" placeholder="Filter commands…" value={query} onChange={e => setQuery(e.target.value)}/>
    {error && <p role="alert" className="launcher-error">{error}</p>}
    {loading && <p role="status" className="secondary-text">Loading commands…</p>}
    <div className="command-settings-list">{rows.map(row => <details key={row.result.id} className="command-setting"><summary>{row.result.title} <span className="secondary-text">{!row.available ? "Unavailable" : row.favorite ? "Favorite" : row.result.category}{row.alias ? ` · ${row.alias}` : ""}</span></summary><div className="command-setting-content">
      <p className="secondary-text">{row.result.subtitle || row.result.id}</p>
      {!row.available && <p className="secondary-text">The original target no longer exists. Remove its customization or restore it at the same path.</p>}
      {row.binding_error && <p role="alert" className="launcher-error">{row.binding_error}</p>}
      <button className="launcher-button" disabled={!row.available && !row.favorite} onClick={() => void mutate(() => updateLauncher({ kind: "favorite", id: row.result.id, enabled: !row.favorite }))}>{row.favorite ? "Remove from Favorites" : "Add to Favorites"}</button>
      <form onSubmit={e => { e.preventDefault(); const data = new FormData(e.currentTarget); void mutate(() => updateLauncher({ kind: "alias", id: row.result.id, alias: String(data.get("alias") ?? "").trim() || null })); }}><label>Alias<input key={row.alias} name="alias" defaultValue={row.alias ?? ""} placeholder="No alias" autoComplete="off"/></label><button className="launcher-button">Save</button></form>
      <ShortcutRecorder value={row.shortcut} onSave={async shortcut => { await setShortcut(row.result.id, shortcut); setRevision(n => n + 1); }} onCancel={() => {}}/>
      <button className="launcher-button" onClick={() => void mutate(() => updateLauncher({ kind: "remove_command", id: row.result.id }))}>Remove customization</button>
    </div></details>)}</div>
    {!loading && !rows.length && <p className="secondary-text">No commands match this filter.</p>}
  </div>;
}
