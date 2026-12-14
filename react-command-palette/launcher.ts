import { invoke, type BackendResult } from "./bridge";
export interface CommandRecord { id: string; title: string; category: string; alias: string | null; shortcut: string | null; last_used_ms: number | null }
export interface LauncherDocument { version: number; records: Record<string, CommandRecord>; favorites: string[]; recents: string[]; record_history: boolean; show_details: boolean }
export interface LauncherSnapshot { document: LauncherDocument; load_error: string | null }
export type LauncherMutation = { kind: "favorite"; id: string; enabled: boolean } | { kind: "alias"; id: string; alias: string | null } | { kind: "history_enabled" | "show_details"; enabled: boolean } | { kind: "clear_history" } | { kind: "remove_command"; id: string };
export type LauncherAction = "primary" | "reveal" | "copy_path";
export interface ActionResponse { success: boolean; detail: string; dismiss: boolean; warning: string | null }
export interface CommandCustomization { result: BackendResult; available: boolean; alias: string | null; shortcut: string | null; favorite: boolean; binding_error: string | null }
export interface BindingStatus { target: { kind: "summon" } | { kind: "command"; id: string }; shortcut: string; registered: boolean; error: string | null }
export const getLauncher = () => invoke<LauncherSnapshot>("get_launcher_state");
export const updateLauncher = (mutation: LauncherMutation) => invoke<LauncherSnapshot>("update_launcher", { mutation });
export const listCommands = (query = "") => invoke<CommandCustomization[]>("list_launcher_commands", { query });
export const executeLauncher = (id: string, action: LauncherAction) => invoke<ActionResponse>("execute_launcher_action", { id, action });
export const setShortcut = (id: string, shortcut: string | null) => invoke<BindingStatus[]>("set_command_shortcut", { id, shortcut });
export const customizable = (id: string) => /^(app:|file:|sys:|launcher:settings$)/.test(id);
export const isMac = /Mac/.test(navigator.platform);
export const modifierLabel = isMac ? "⌘" : "Ctrl";
