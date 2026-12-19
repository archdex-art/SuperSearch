/**
 * Tauri IPC bridge for the React front-end.
 *
 * In a Tauri window it calls the real Rust commands; in a plain browser
 * (`npm run dev`) it falls back to mock data so the UI is still developable.
 */
import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen, type UnlistenFn } from "@tauri-apps/api/event";
import type { LauncherDocument, LauncherMutation } from "./launcher";

export const isTauri =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Backend search result (mirrors src-tauri SearchResult). */
export interface BackendResult {
  id: string;
  title: string;
  subtitle: string;
  category: string;
  icon: string;
  score: number;
  /**
   * For extension results (`category === "Extension"`, id `ext:<id>::<title>`),
   * the declared action to run via `execute_extension_action`. Absent otherwise.
   */
  action?: unknown | null;
  /** True for JS extensions that must be launched via `launch_extension` + Hydrator. */
  is_js?: boolean;
  home_section?: string | null;
  icon_path?: string | null;
  completion?: string | null;
}

/** Result of `execute_action` (mirrors src-tauri ExecuteActionResponse). */
export interface ExecuteActionResponse {
  action_id: string;
  acknowledged: boolean;
  /** Whether the underlying OS call actually succeeded. */
  success: boolean;
  title: string;
  category: string;
  detail: string;
  backend: string;
}

/** Extension query hit (mirrors ExtensionQueryHit). */
export interface ExtensionHit {
  extension_id: string;
  title: string;
  subtitle: string;
  action: unknown | null;
}

/** Persisted app settings (mirrors the Rust settings store). */
export interface AppSettings {
  toggle_shortcut: string;
  hide_on_blur: boolean;
  theme: "dark" | "light";
  accent_color?: string | null;
}

/** A requested permission, rendered in the consent dialog. */
export interface PermissionInfo {
  permission: string;
  justification: string;
}

/** Installed-extension summary (mirrors ExtensionInfo). */
export interface ExtensionInfo {
  id: string;
  name: string;
  version: string;
  author?: string | null;
  description?: string | null;
  kind: "script" | "wasm";
  enabled: boolean;
  /** User has trusted this (unsandboxed) script extension to run. */
  trusted: boolean;
  /** A script that still needs an explicit trust grant before it will run. */
  needs_trust: boolean;
  permissions: PermissionInfo[];
}

export async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (isTauri) return tauriInvoke<T>(cmd, args);
  return mock(cmd, args) as T;
}

export async function listen<T = unknown>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  if (isTauri) return tauriListen<T>(event, (e) => cb(e.payload));
  const listener = (e: Event) => cb((e as CustomEvent<T>).detail);
  window.addEventListener(event, listener);
  return () => window.removeEventListener(event, listener);
}

// ── Browser-dev mocks ──────────────────────────────────────────────────────
const MOCK: BackendResult[] = [
  { id: "app:/Applications/Apple Music.app", title: "Apple Music", subtitle: "/Applications/Apple Music.app", category: "Application", icon: "🎵", score: 0.9 },
  { id: "app:/Applications/Visual Studio Code.app", title: "Visual Studio Code", subtitle: "/Applications/Visual Studio Code.app", category: "Application", icon: "🧩", score: 0.85 },
  { id: "app:/Applications/Slack.app", title: "Slack", subtitle: "/Applications/Slack.app", category: "Application", icon: "💬", score: 0.8 },
  { id: "app:/Applications/Figma.app", title: "Figma", subtitle: "/Applications/Figma.app", category: "Application", icon: "🎨", score: 0.75 },
  { id: "sys:lock", title: "Lock Screen", subtitle: "Lock the screen immediately", category: "System", icon: "🔒", score: 0.0 },
  { id: "sys:dark_mode", title: "Toggle Dark Mode", subtitle: "Switch appearance", category: "System", icon: "🌗", score: 0.0 },
  { id: "sys:screenshot", title: "Screenshot", subtitle: "Capture the screen", category: "System", icon: "📸", score: 0.0 },
  { id: "launcher:settings", title: "Open Settings", subtitle: "Customize SuperSearch", category: "Command", icon: "", score: 1 },
];

let previewDocument: LauncherDocument = { version: 1, records: {}, favorites: [], recents: [], record_history: true, show_details: false };
const previewSnapshot = () => ({ document: structuredClone(previewDocument), load_error: null });
function previewChanged() { window.dispatchEvent(new CustomEvent("supersearch://launcher-changed", { detail: previewSnapshot() })); }

function mock(cmd: string, args?: Record<string, unknown>): unknown {
  const q = String((args?.query as string) ?? "").toLowerCase();
  switch (cmd) {
    case "search_query": {
      if (q.startsWith("/")) {
        const raw = String(args?.query ?? "").trim().slice(1);
        const target = raw.startsWith('"') ? raw.slice(1).split('"')[0] : raw.split(/\s/, 1)[0];
        const task = raw.startsWith('"')
          ? (raw.includes('"', 1) ? raw.slice(raw.indexOf('"', 1) + 1).trim() : "")
          : raw.slice(target.length).trim();
        if (task) return [{ id: `appcmd:${target}|${task}`, title: `Execute in ${target}`, subtitle: task, category: "Command", icon: "", score: 2 }];
        return MOCK.filter(r => r.id.startsWith("app:") && r.title.toLowerCase().includes(target.toLowerCase()))
          .map(r => ({ ...r, completion: `/${/\s/.test(r.title) ? `"${r.title}"` : r.title} `, subtitle: "Tab to select this app, then type what to do" }));
      }
      if (!q) {
        const seen = new Set<string>();
        return [
          ...previewDocument.favorites.map(id => ({ id, section: "favorites" })),
          ...previewDocument.recents.map(id => ({ id, section: "recent" })),
          ...MOCK.filter(r => r.id.startsWith("app:") || r.id === "launcher:settings").sort((a, b) => a.title.localeCompare(b.title)).map(r => ({ id: r.id, section: "suggestions" })),
        ].flatMap(({ id, section }) => {
          const row = MOCK.find(r => r.id === id);
          if (!row || seen.has(id)) return [];
          seen.add(id);
          return [{ ...row, home_section: section }];
        });
      }
      return MOCK.filter(r => `${r.title} ${r.subtitle}`.toLowerCase().includes(q) || previewDocument.records[r.id]?.alias === q)
        .sort((a, b) => Number(previewDocument.records[b.id]?.alias === q) - Number(previewDocument.records[a.id]?.alias === q) || b.score - a.score);
    }
    case "get_launcher_state": return previewSnapshot();
    case "get_launcher_notice": return null;
    case "get_shortcut_status": return [];
    case "get_application_icon": return null;
    case "begin_shortcut_capture": return "preview-capture";
    case "end_shortcut_capture": return [];
    case "open_settings_window": window.open("/settings.html", "supersearch-settings"); return null;
    case "reset_launcher":
      previewDocument = { version: 1, records: {}, favorites: [], recents: [], record_history: true, show_details: false }; previewChanged(); return previewSnapshot();
    case "list_launcher_commands":
      return MOCK.filter(r => r.title.toLowerCase().includes(q)).map(result => ({ result, available: true, alias: previewDocument.records[result.id]?.alias ?? null, shortcut: previewDocument.records[result.id]?.shortcut ?? null, favorite: previewDocument.favorites.includes(result.id), binding_error: null }));
    case "set_command_shortcut": {
      const id = String(args?.id);
      const row = MOCK.find(r => r.id === id);
      if (!row) throw new Error("Unknown preview command");
      const record = previewDocument.records[id] ??= { id, title: row.title, category: row.category, alias: null, shortcut: null, last_used_ms: null };
      record.shortcut = args?.shortcut as string | null;
      previewChanged(); return [];
    }
    case "update_launcher": {
      const mutation = args?.mutation as LauncherMutation;
      if ("id" in mutation) {
        const row = MOCK.find(r => r.id === mutation.id);
        if (!row) throw new Error("Unknown preview command");
        const record = previewDocument.records[row.id] ??= { id: row.id, title: row.title, category: row.category, alias: null, shortcut: null, last_used_ms: null };
        if (mutation.kind === "favorite") { previewDocument.favorites = previewDocument.favorites.filter(id => id !== row.id); if (mutation.enabled) previewDocument.favorites.push(row.id); }
        if (mutation.kind === "alias") {
          const alias = mutation.alias?.trim().toLowerCase() || null;
          if (alias && (alias.length > 32 || /\s/.test(alias) || /^[/$]/.test(alias))) throw new Error("Use 1–32 characters without spaces or a leading / or $.");
          if (alias && Object.values(previewDocument.records).some(r => r.id !== row.id && r.alias === alias)) throw new Error("Alias already assigned");
          record.alias = alias;
        }
        if (mutation.kind === "remove_command") { delete previewDocument.records[row.id]; previewDocument.favorites = previewDocument.favorites.filter(id => id !== row.id); previewDocument.recents = previewDocument.recents.filter(id => id !== row.id); }
      } else if (mutation.kind === "show_details") previewDocument.show_details = mutation.enabled;
      else if (mutation.kind === "history_enabled") previewDocument.record_history = mutation.enabled;
      else if (mutation.kind === "clear_history") previewDocument.recents = [];
      previewChanged(); return previewSnapshot();
    }
    case "execute_launcher_action":
    case "open_calculator":
      return { success: false, detail: "Native actions require the desktop app. This is a browser preview.", dismiss: false, warning: null };
    case "query_extensions":
      return [];
    case "agent_query":
      return { query: q, intent: "Mock", plan_description: q, total_steps: 1, steps: [], success: true, summary: `Mock ran: ${q}`, duration_ms: 12 };
    case "agent_check":
      return /^open |^launch |^search /.test(q);
    case "execute_action":
      return { action_id: String(args?.request ? (args.request as { action_id: string }).action_id : ""), acknowledged: true, success: true, title: "Mock", category: "Mock", detail: "✓ Mock completed", backend: "mock" };
    case "execute_extension_action":
    case "hide_window":
      return null;
    case "get_settings":
      return { toggle_shortcut: "Alt+Space", hide_on_blur: true, theme: "dark", accent_color: null };
    case "list_extensions":
      return [
        {
          id: "ddg", name: "DuckDuckGo", version: "1.0.0", author: "demo",
          description: "Instant answers", kind: "script", enabled: true,
          trusted: false, needs_trust: true,
          permissions: [{ permission: "NetworkConnect", justification: "fetch answers" }],
        },
      ];
    case "install_extension":
      return "installed-id";
    case "set_extension_enabled":
    case "set_extension_trusted":
    case "uninstall_extension":
    case "update_settings":
      return null;
    default:
      return null;
  }
}
