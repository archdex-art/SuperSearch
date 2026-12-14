import { useEffect, useState } from "react";
import type { Settings } from "../types";
import { Card, Row, SectionHeading, Toggle } from "../ui";
import { ShortcutRecorder } from "../ShortcutRecorder";
import { getLauncher, updateLauncher, type LauncherSnapshot, type BindingStatus } from "../../launcher";
import { invoke, listen } from "../../bridge";

export function GeneralPane({ settings, onChange }: { settings: Settings; onChange: (patch: Partial<Settings>) => Promise<void> }) {
  const [snapshot, setSnapshot] = useState<LauncherSnapshot | null>(null);
  const [statuses, setStatuses] = useState<BindingStatus[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<"history" | "reset" | null>(null);
  useEffect(() => {
    let live = true;
    const subscriptions = [listen<LauncherSnapshot>("supersearch://launcher-changed", s => { if (live) setSnapshot(s); }), listen<BindingStatus[]>("supersearch://shortcut-status", s => { if (live) setStatuses(s); })];
    void Promise.all(subscriptions).then(async () => {
      const [snapshot, statuses] = await Promise.all([getLauncher(), invoke<BindingStatus[]>("get_shortcut_status")]);
      if (live) { setSnapshot(snapshot); setStatuses(statuses ?? []); }
    }).catch(e => { if (live) setError(String(e)); });
    return () => { live = false; subscriptions.forEach(p => void p.then(un => un())); };
  }, []);
  const summonError = statuses.find(s => s.target.kind === "summon")?.error;
  return <div className="flex flex-col gap-6">
    <div><SectionHeading>Global shortcut</SectionHeading><Card><Row><span className="flex flex-col gap-1"><span className="text-sm font-medium">Summon SuperSearch</span><span className="secondary-text">Available from any application</span></span><ShortcutRecorder clearable={false} value={settings.toggle_shortcut} onSave={async value => { if (value) await onChange({ toggle_shortcut: value }); }} onCancel={() => {}}/></Row>{summonError && <p role="alert" className="launcher-error">{summonError}</p>}</Card></div>
    <div><SectionHeading>Behavior</SectionHeading><Card><Toggle checked={settings.hide_on_blur} onChange={hide_on_blur => { void onChange({ hide_on_blur }).catch(e => setError(String(e))); }} label="Hide when SuperSearch loses focus" description="Dismiss the palette when you switch to another app"/></Card></div>
    {snapshot && <div><SectionHeading>Recent commands</SectionHeading><Card><Toggle checked={snapshot.document.record_history} disabled={!!snapshot.load_error} onChange={enabled => { void updateLauncher({ kind: "history_enabled", enabled }).then(setSnapshot).catch(e => setError(String(e))); }} label="Remember recently used commands" description="Only successful app, file, and system-command launches. Search queries are not saved."/><button className="launcher-button my-3" disabled={!!snapshot.load_error} onClick={() => setConfirm("history")}>Clear recent history</button></Card></div>}
    {snapshot?.load_error && <div role="alert"><p className="launcher-error">Launcher data could not be loaded: {snapshot.load_error}</p><p className="secondary-text">Resetting creates a backup of the original file and clears launcher customization.</p><button className="launcher-button mt-3" onClick={() => setConfirm("reset")}>Reset launcher data</button></div>}
    {confirm && <div className="launcher-notice"><span>{confirm === "history" ? "Clear recent commands? Favorites and aliases will stay." : "Reset launcher data? Favorites, aliases, shortcuts, and history will be cleared."}</span><button onClick={() => { const operation = confirm === "history" ? updateLauncher({ kind: "clear_history" }) : invoke<LauncherSnapshot>("reset_launcher"); void operation.then(s => { setSnapshot(s); setConfirm(null); }).catch(e => setError(String(e))); }}>Confirm</button><button onClick={() => setConfirm(null)}>Cancel</button></div>}
    {error && <p role="alert" className="launcher-error">{error}</p>}
  </div>;
}
