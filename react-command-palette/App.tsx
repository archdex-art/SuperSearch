import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { motion, useReducedMotion } from "framer-motion";
import { invoke, listen, type BackendResult, type ExecuteActionResponse } from "./bridge";
import { ExtensionHydrator } from "./Hydrator";
import { applyAccent, applyTheme } from "./theme";
import { ActionMenu } from "./ActionMenu";
import { CommandIcon } from "./CommandIcon";
import { customizable, executeLauncher, getLauncher, isMac, modifierLabel, updateLauncher, type LauncherAction, type LauncherSnapshot } from "./launcher";
import { calculate } from "./calculator";
import type { ActionResponse } from "./launcher";
import { ExtensionManager } from "./ExtensionManager";
import { Settings } from "./Settings";

export default function App() {
  const reduced = useReducedMotion();
  const [query, setQuery] = useState("");
  const queryRef = useRef("");
  const [view, setView] = useState<"palette" | "extensions" | "settings">("palette");
  const [inputFocused, setInputFocused] = useState(false);
  const [caretAtEnd, setCaretAtEnd] = useState(true);
  const [composing, setComposing] = useState(false);
  const [inputScrolled, setInputScrolled] = useState(false);
  const [rows, setRows] = useState<BackendResult[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [status, setStatus] = useState<"loading" | "ready" | "error">("loading");
  const [resultQuery, setResultQuery] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [snapshot, setSnapshot] = useState<LauncherSnapshot | null>(null);
  const [revision, setRevision] = useState(0);
  const [actions, setActions] = useState(false);
  const [extension, setExtension] = useState<string | null>(null);
  const [closing, setClosing] = useState(false);
  const closingRef = useRef(false);
  const executing = useRef(false);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const base = useId();
  const setClosingBoth = useCallback((value: boolean) => { closingRef.current = value; setClosing(value); }, []);
  const hide = useCallback(() => setClosingBoth(true), [setClosingBoth]);
  const refresh = useCallback(() => { setRevision(n => n + 1); }, []);
  const calculation = useMemo(() => extension ? null : calculate(query), [query, extension]);
  const filtered = calculation ? [] : filter ? rows.filter(r => r.category === filter) : rows;
  const active = filtered.find(r => r.id === selected) ?? filtered[0];
  const activeIndex = active ? filtered.indexOf(active) : -1;
  const ready = !calculation && status === "ready" && resultQuery === query.trim();
  const details = snapshot?.document.show_details ?? false;
  const categories = [...new Set(rows.map(r => r.category))];
  const completion = ready && inputFocused && caretAtEnd && !inputScrolled && !composing
    && !actions && !extension && query.trim()
    && active && (active.completion
      ? active.completion !== query
      : !/^[/$]/.test(query.trim()) && customizable(active.id) && active.title.toLowerCase() !== query.trim().toLowerCase())
    ? active : null;
  const completionText = completion?.completion ?? completion?.title ?? "";
  const completionSuffix = completion
    ? completionText.toLowerCase().startsWith(query.toLowerCase())
      ? completionText.slice(query.length) : ` → ${completionText}`
    : "";
  const completionAction = completion?.completion ? "Tab to select app" : completion?.category === "System" ? "Run" : "Open";

  useEffect(() => {
    let cancelled = false;
    const q = query.trim();
    if (calculation) {
      setRows([]); setSelected(null); setResultQuery(null); setStatus("ready");
      return;
    }
    setStatus("loading");
    const timer = setTimeout(async () => {
      try {
        const results = await invoke<BackendResult[]>("search_query", { query: q });
        if (cancelled) return;
        const commands: BackendResult[] = [];
        if (q && (/^(ext|manage|plugin)/i.test(q) || "manage extensions".includes(q.toLowerCase()))) {
          commands.push({
            id: "view:extensions",
            title: "Manage Extensions",
            subtitle: "Install, enable, and trust extensions",
            icon: "🧩",
            category: "Command",
            score: 1,
          });
        }
        if (q && (/^(set|pref|config)/i.test(q) || "settings preferences".includes(q.toLowerCase()))) {
          commands.push({
            id: "view:settings",
            title: "Settings",
            subtitle: "Shortcut, theme, and behavior",
            icon: "⚙️",
            category: "Command",
            score: 1,
          });
        }
        const nextRows = [...commands, ...(results ?? [])];
        setRows(nextRows); setResultQuery(q); setStatus("ready");
        setSelected(id => nextRows.some(r => r.id === id) ? id : nextRows[0]?.id ?? null);
      } catch (e) {
        if (!cancelled) { setRows([]); setStatus("error"); setError(String(e)); }
      }
    }, q ? 60 : 0);
    return () => { cancelled = true; clearTimeout(timer); };
  }, [query, revision, calculation]);

  useEffect(() => {
    if (filter && !categories.includes(filter)) setFilter("");
  }, [rows, filter]);
  useEffect(() => { list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }); }, [active?.id]);

  useEffect(() => {
    let live = true;
    const unlisteners: (() => void)[] = [];
    const subscribe = async <T,>(name: string, callback: (value: T) => void) => {
      const un = await listen<T>(name, value => { if (live) callback(value); });
      if (live) unlisteners.push(un); else un();
    };
    const notice = async () => {
      const pending = await invoke<{ id: string; message: string } | null>("get_launcher_notice");
      if (live && pending) {
        setError(pending.message);
        await invoke("acknowledge_launcher_notice", { notice_id: pending.id });
      }
    };
    void (async () => {
      await subscribe<LauncherSnapshot>("supersearch://launcher-changed", s => { setSnapshot(s); refresh(); });
      await subscribe<{ theme?: string; accent_color?: string | null }>("supersearch://settings-changed", s => { applyTheme(s.theme); applyAccent(s.accent_color); });
      await subscribe("supersearch://reset", () => {
        setClosingBoth(false); queryRef.current = ""; setQuery(""); setRows([]); setSelected(null); setFilter(""); setResultQuery(null);
        setActions(false); setExtension(null); setError(null); refresh();
        requestAnimationFrame(() => input.current?.focus()); void notice();
      });
      await subscribe("supersearch://request-close", hide);
      await subscribe("supersearch://toggle-request", () => {
        if (closingRef.current) { setClosingBoth(false); requestAnimationFrame(() => input.current?.focus()); }
        else hide();
      });
      await subscribe("supersearch://launcher-notice", () => { void notice(); });
      const s = await getLauncher();
      const settings = await invoke<{ theme?: string; accent_color?: string | null }>("get_settings");
      if (live) { setSnapshot(s); applyTheme(settings.theme); applyAccent(settings.accent_color); input.current?.focus(); await notice(); }
    })().catch(e => { if (live) setError(String(e)); });
    return () => { live = false; unlisteners.forEach(un => un()); };
  }, [hide, refresh, setClosingBoth]);

  const closeActions = () => { setActions(false); requestAnimationFrame(() => input.current?.focus()); };
  const execute = async (row: BackendResult, action: LauncherAction = "primary") => {
    if (executing.current || closingRef.current || !ready || queryRef.current.trim() !== resultQuery) return;
    if (row.completion) {
      queryRef.current = row.completion;
      setQuery(row.completion); setSelected(row.id); setError(null);
      requestAnimationFrame(() => input.current?.focus());
      return;
    }
    executing.current = true; setBusy(true); setError(null);
    try {
      if (row.id === "view:extensions") {
        setView("extensions");
      } else if (row.id === "view:settings") {
        setView("settings");
      } else if (customizable(row.id)) {
        const response = await executeLauncher(row.id, action);
        if (!response.success) throw new Error(response.detail);
        if (response.warning) setError(`Action completed, but preferences could not be saved: ${response.warning}`);
        else if (response.dismiss) hide();
      } else if (row.is_js) {
        await invoke("launch_extension", { id: row.id.slice(4).split("::")[0] });
        setExtension(row.id.slice(4).split("::")[0]);
      } else if (row.id.startsWith("ext:") && row.action != null) {
        await invoke("execute_extension_action", { id: row.id.slice(4).split("::")[0], action: row.action }); hide();
      } else {
        const response = await invoke<ExecuteActionResponse>("execute_action", { request: { action_id: row.id } });
        if (!response.success) throw new Error(response.detail);
        hide();
      }
    } catch (e) { setError(String(e)); throw e; }
    finally { executing.current = false; setBusy(false); }
  };
  const openCalculator = async () => {
    if (calculation?.kind !== "result" || executing.current || closingRef.current) return;
    executing.current = true; setBusy(true); setError(null);
    try {
      const response = await invoke<ActionResponse>("open_calculator", { expression: calculation.nativeExpression });
      if (!response.success) throw new Error(response.detail);
      if (response.warning) setError(`Calculator opened, but preferences could not be saved: ${response.warning}`);
      else if (response.dismiss) hide();
    } catch (e) {
      setError(String(e));
    } finally {
      executing.current = false; setBusy(false);
    }
  };
  const choose = () => { if (active) void execute(active).catch(() => {}); };
  const keyboard = (e: React.KeyboardEvent) => {
    if (e.nativeEvent.isComposing || (e.repeat && e.key === "Enter")) return;
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") { e.preventDefault(); if (active && !active.completion && ready && !extension) setActions(a => !a); return; }
    if ((e.metaKey || e.ctrlKey) && e.key === ",") { e.preventDefault(); void invoke("open_settings_window").catch(e => setError(String(e))); return; }
    if (actions) return;
    if (e.key === "Escape") {
      e.preventDefault();
      if (extension) { setExtension(null); requestAnimationFrame(() => input.current?.focus()); }
      else if (!calculation && details && window.innerWidth < 640) { void updateLauncher({ kind: "show_details", enabled: false }).then(refresh).catch(e => setError(String(e))); }
      else if (query) { queryRef.current = ""; setQuery(""); setFilter(""); }
      else hide();
      return;
    }
    if (extension || e.target !== input.current) return;
    if (e.key === "Tab" && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && !e.repeat
      && completion && queryRef.current.trim() === resultQuery
      && input.current?.selectionStart === query.length && input.current.selectionEnd === query.length) {
      e.preventDefault();
      queryRef.current = completionText;
      setQuery(completionText);
      setSelected(completion.id);
      setError(null);
      return;
    }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (filtered.length) setSelected(filtered[(activeIndex + (e.key === "ArrowDown" ? 1 : -1) + filtered.length) % filtered.length].id);
    }
    if (e.key === "Home" && filtered.length) { e.preventDefault(); setSelected(filtered[0].id); }
    if (e.key === "End" && filtered.length) { e.preventDefault(); setSelected(filtered[filtered.length - 1].id); }
    if (e.key === "Enter") { e.preventDefault(); choose(); }
  };
  const labels: Record<string, string> = { favorites: "Favorites", recent: "Recently Used", suggestions: "Suggestions" };
  return <div className="launcher-window" onKeyDown={keyboard}>
    <motion.main className={`launcher-shell${calculation ? " calculator-mode" : ""}`} role="dialog" aria-label="SuperSearch" initial={false} variants={{ exit: { opacity: 0, scale: reduced ? 1 : 0.98 }, visible: { opacity: 1, scale: 1 } }} animate={closing ? "exit" : "visible"} transition={{ duration: reduced ? 0 : 0.12 }} onAnimationComplete={definition => {
      if (definition === "exit" && closingRef.current) { void invoke("hide_window").catch(e => { setClosingBoth(false); setError(String(e)); }); }
    }}>
      {view === "extensions" ? <ExtensionManager onClose={() => setView("palette")} /> : view === "settings" ? <Settings onClose={() => setView("palette")} /> : <>
      <header className="launcher-search">
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden><circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 5 5"/></svg>
        <div className="launcher-query">
          {calculation && <span className="query-measure" aria-hidden="true">{query || " "}</span>}
          {completion && <span className="query-suggestion" aria-hidden="true"><span className="completion-prefix">{query}</span><span className="completion-suffix">{completionSuffix}<span className="completion-action"> — {completionAction}</span></span></span>}
          <input ref={input} value={query} placeholder="Search apps, files, and commands…" aria-label="Search apps, files, and commands" role="combobox" aria-autocomplete="both" aria-expanded={!extension && !calculation} aria-controls={calculation ? undefined : `${base}-results`} aria-describedby={calculation ? `${base}-calculation` : completion ? `${base}-completion` : undefined} aria-activedescendant={active && !actions ? `${base}-row-${activeIndex}` : undefined} autoComplete="off" spellCheck={false}
            onFocus={() => setInputFocused(true)} onBlur={() => setInputFocused(false)}
            onSelect={e => { const el = e.currentTarget; setCaretAtEnd(el.selectionStart === el.value.length && el.selectionEnd === el.value.length); }}
            onScroll={e => setInputScrolled(e.currentTarget.scrollLeft > 0)}
            onCompositionStart={() => setComposing(true)} onCompositionEnd={() => setComposing(false)}
            onChange={e => { queryRef.current = e.target.value; setQuery(e.target.value); setSelected(null); setActions(false); setError(null); }} />
          {completion && <span id={`${base}-completion`} className="sr-only" role="status">{completion.title}. Press Tab to autofill.</span>}
        </div>
        {calculation && <output id={`${base}-calculation`} className={`calculator-answer${calculation.kind === "error" ? " calculator-error" : ""}`} aria-live="polite" aria-atomic="true">{calculation.kind === "result" ? `${query.trimEnd().endsWith("=") ? "" : "= "}${calculation.value}` : calculation.kind === "error" ? calculation.message : ""}</output>}
        {calculation && isMac && <button className="calculator-open" disabled={busy || calculation.kind !== "result"} onClick={() => void openCalculator()}>
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true"><rect x="5" y="2" width="14" height="20" rx="2"/><path d="M8 6h8v4H8zM8 14h2m4 0h2m-8 4h2m4 0h2"/></svg>
          <span>{busy ? "Opening…" : "Open in Calculator"}</span>
        </button>}
        {!calculation && categories.length > 1 && <select aria-label="Filter results" value={filter} onChange={e => { setFilter(e.target.value); setActions(false); }}><option value="">All types</option>{categories.map(c => <option key={c}>{c}</option>)}</select>}
      </header>
      {snapshot?.load_error && <div role="alert" className="launcher-notice">Saved launcher data needs recovery. Open Settings → General to reset it. {snapshot.load_error}</div>}
      {calculation ? null : extension ? <div className="extension-view"><button className="launcher-button" onClick={() => { setExtension(null); input.current?.focus(); }}>Back to search</button><ExtensionHydrator extensionId={extension}/></div> : <div className={`launcher-content ${details && active ? "with-details" : ""}`}>
        <ul ref={list} id={`${base}-results`} role="listbox" aria-label="Search results" aria-busy={status === "loading"} className="launcher-results">
          {filtered.map((row, index) => <li key={row.id} role="presentation">
            {!query && row.home_section && row.home_section !== filtered[index - 1]?.home_section && <h2 className="result-section">{labels[row.home_section] ?? row.home_section}</h2>}
            <div id={`${base}-row-${index}`} role="option" aria-selected={row.id === active?.id} className={`launcher-row ${row.id === active?.id ? "selected" : ""}`} onMouseMove={() => { if (!actions) setSelected(row.id); }}>
              <button disabled={!ready || busy} onClick={() => void execute(row).catch(() => {})}>
                <CommandIcon id={row.id} iconPath={row.icon_path} fallback={row.icon} category={row.category}/>
                <span className="result-copy"><span className="result-title">{row.title}</span><span className="result-subtitle">{row.subtitle}</span></span>
                {snapshot?.document.records[row.id]?.alias && <span className="alias-tag">{snapshot.document.records[row.id].alias}</span>}
                {completion?.id === row.id && <span className="completion-hint">Autofill <kbd>Tab</kbd></span>}
                <span className="result-category">{row.category}</span>
                {snapshot?.document.favorites.includes(row.id) && <span aria-label="Favorite" className="favorite-mark">★</span>}
              </button>
            </div>
          </li>)}
          {!filtered.length && <li className="launcher-empty" role="presentation"><strong>{status === "loading" ? "Searching…" : status === "error" ? "Search unavailable" : query ? "No results found" : "Your commands, one shortcut away"}</strong><p>{status === "error" ? "Try again or check the error below." : query ? "Try another name or choose All types." : "Search for an app or open Settings to get started."}</p>{status === "error" && <button className="launcher-button" onClick={refresh}>Try again</button>}</li>}
        </ul>
        {details && active && <aside className="launcher-details" aria-label="Command details"><button className="details-back launcher-button" onClick={() => void updateLauncher({ kind: "show_details", enabled: false }).then(refresh).catch(e => setError(String(e)))}>Back to results</button><CommandIcon id={active.id} iconPath={active.icon_path} fallback={active.icon} category={active.category}/><h2>{active.title}</h2><p>{active.subtitle}</p><dl><dt>Type</dt><dd>{active.category}</dd><dt>Alias</dt><dd>{snapshot?.document.records[active.id]?.alias || "Not assigned"}</dd><dt>Shortcut</dt><dd>{snapshot?.document.records[active.id]?.shortcut || "Not assigned"}</dd></dl></aside>}
      </div>}
      {error && <div role="alert" className="launcher-notice"><span>{error}</span><button aria-label="Dismiss error" onClick={() => setError(null)}>Dismiss</button></div>}
      {!calculation && <footer className="launcher-footer"><button aria-label="Open Settings" title={`${modifierLabel}, · Settings`} onClick={() => void invoke("open_settings_window").catch(e => setError(String(e)))}>SuperSearch</button><span className="footer-status">{busy ? "Running…" : status === "loading" ? "Searching…" : active ? `${filtered.length} results` : ""}</span><div className="footer-actions"><button onClick={choose} disabled={!active || !ready || busy || !!extension}>{active?.completion ? "Select App" : active?.id.startsWith("appcmd:") ? "Run" : "Open"} <kbd>↵</kbd></button><span className="footer-divider"/><button aria-expanded={actions} onClick={() => setActions(a => !a)} disabled={!active || !!active.completion || !ready || !!extension}>Actions <kbd>{modifierLabel} K</kbd></button></div></footer>}
      {actions && active && !active.completion && <ActionMenu key={active.id} result={active} snapshot={snapshot} onClose={closeActions} onExecute={action => execute(active, action)} onChanged={refresh}/ >}
      </>}
    </motion.main>
  </div>;
}
