# Raycast-Parity Launcher Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `executing-plans` for inline execution, or `subagent-driven-development` if a working agent configuration becomes available. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver the approved native launcher and keyboard workflow: persistent home results, aliases, command shortcuts, contextual actions, and a compact neutral UI.

**Architecture:** Rust owns command identity, persistence, ranking, action execution, and native shortcut registration. React renders host-provided results and customization state, owns focus/navigation, and never persists executable callbacks. Preserve the existing search providers, extension routing, platform backends, and close handoff.

**Tech Stack:** Tauri 2, Rust 2021, React 18, TypeScript, Vite 6, Tailwind, Framer Motion, existing platform backends and global-shortcut plugin.

**Spec:** `docs/superpowers/specs/2026-12-07-raycast-parity-launcher-design.md` (approved).

**Execution:** Inline is recommended. Earlier exploratory subagents failed because no model was configured; do not make their availability a prerequisite. This plan is awaiting review, not a claim of implemented behavior.

## Global Constraints

- Keep Tauri, Rust, React, and SuperSearch branding.
- macOS is the native acceptance target. Preserve existing non-macOS compilation paths and do not claim untested cross-platform behavior.
- Keep the existing 720×480 initial native window, transparent window boundary, and rounded shell.
- Use neutral dark/light surfaces, restrained accent selection, system UI typography, 44 px result rows, a 56 px search header, and a 36 px footer.
- Recents contain at most 20 successfully executed eligible commands, newest first.
- Suggestions contain up to eight installed applications ordered by display name, followed by the built-in Open Settings command; deduplicate against preceding sections.
- The 60 ms debounce and stale-response guard remain.
- At widths below 640 px, details replace the results area and expose a keyboard-accessible Back control.
- Aliases are trimmed, case-insensitive, single tokens of 1–32 Unicode characters, with no whitespace and no leading `/` or `$`.
- Browser mocks are useful for development but cannot satisfy native acceptance.
- Calculator/conversions, clipboard history, quicklinks/snippets, window management, and extension runtime repairs remain separate approved product scopes. This plan implements the launcher, not the entire parity program.
- No new general UI framework, cloud service, telemetry, marketplace, or arbitrary executable dispatch.

## Review Focus

1. Missing or renamed applications/files: never execute a different target; retain removable customization with an unavailable status. Owner: Tasks 1–2.
2. Disk failure or overlapping writes: no false saved state, lost mutations, or corrupt replacement; preserve unreadable input until explicit reset. Owner: Task 1.
3. Shortcut capture/rebinding races: no lost summon key, duplicate execution, or fake rollback success. Owner: Task 4.
4. IME composition, rapid input, and repeated Return: no execution of stale selection or duplicate dispatch. Owner: Task 5.
5. Native action succeeds but recent-history write fails: report the warning without claiming the action failed or repeating it. Owner: Task 3.

## File and dependency map

| Unit | Files | Responsibility |
| --- | --- | --- |
| Launcher data | New `src-tauri/src/launcher.rs`, `src-tauri/src/commands/launcher.rs`; existing `src-tauri/src/lib.rs`, `src-tauri/src/commands/mod.rs` | Versioned metadata, semantic mutations, host snapshots |
| Search/catalog | Existing `src-tauri/src/commands/search.rs`, `src-tauri/src/commands/system_search.rs` | Resolve stable targets, home sections, aliases, ordering |
| Execution | Existing `src-tauri/src/commands/actions.rs`; new `src-tauri/src/launcher_actions.rs` | Shared native command action execution and usage recording |
| Shortcuts | New `src-tauri/src/shortcuts.rs`; existing `src-tauri/src/settings.rs`, `src-tauri/src/commands/settings.rs`, `src-tauri/src/lib.rs` | Transactional registration, capture ownership, truthful settings save |
| App icons | New `src-tauri/src/app_icons.rs`; existing `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` | Native icon cache, scoped asset access |
| Palette | Existing `react-command-palette/App.tsx`, `bridge.ts`, `types.ts`, `CommandItem.tsx`, `DetailPane.tsx`; new `ActionMenu.tsx`, `CommandIcon.tsx`, `launcher.ts` | Home/query state, actions, stable selection, rendering |
| Customization | New `react-command-palette/settings/panes/Commands.tsx`, `settings/ShortcutRecorder.tsx`; existing `settings/SettingsApp.tsx`, `settings/ipc.ts`, `settings/panes/General.tsx` | Shared shortcut capture, command customization, history controls |
| Styling | Existing `react-command-palette/styles.css`, `theme.ts`, `tailwind.config.js`, `variants.ts` | Neutral system typography, accessible focus, reduced motion |

Tasks 1 → 2 → 3 → 4 → 5 → 6 → 7 form the inline sequence. Task 6's icon extraction can be implemented independently once Task 2's result contract exists, but one integration owner retains the shared frontend files.

Before changing any exported symbol, use available LSP references to enumerate callers and test fixtures. Read the relevant skills for implementation, debugging, UI, and verification at execution time. Re-read files before editing; source may have changed since planning. Remove obsolete caller paths in the same cutover.

## Shared contracts

Define the following in Rust and mirror serialized fields in `react-command-palette/launcher.ts`; use snake_case serde fields consistently. All timestamps are UTC epoch milliseconds (`u64` in Rust, number in TypeScript).

- `LauncherDocument { version: u32, records: BTreeMap<String, CommandRecord>, favorites: Vec<String>, recents: Vec<String>, record_history: bool, show_details: bool }`, version 1. Default history enabled, details disabled.
- `CommandRecord { id: String, title: String, category: String, alias: Option<String>, shortcut: Option<String>, last_used_ms: Option<u64> }`. Title/category are display snapshots, never executable authority. Only retain records referenced by customization or the bounded recents list.
- `LauncherSnapshot { document: LauncherDocument, load_error: Option<String> }`. Error snapshots are read-only until explicit reset. Runtime availability and binding errors are not persisted as facts.
- `LauncherMutation`, tagged by `kind`: `Favorite { id, enabled }`, `Alias { id, alias: Option<String> }`, `HistoryEnabled { enabled }`, `ClearHistory`, `ShowDetails { enabled }`, `RemoveCommand { id }`. Resolve target metadata in the host when creating records. Removing a command also removes its shortcut transactionally via Task 4.
- `LauncherAction`: `Primary`, `Reveal`, `CopyPath`, serialized as snake_case. Eligibility is determined by the host from the command ID, not a frontend boolean.
- `LauncherActionResponse { success: bool, detail: String, dismiss: bool, warning: Option<String> }`. An OS success followed by bookkeeping failure returns success plus warning. The UI keeps the warning visible rather than silently dismissing it.
- `LauncherNotice { id: String, message: String }`: runtime-only pending shortcut failure/warning; IDs distinguish a newer notice from a late acknowledgement.
- `BindingTarget`, tagged by `kind`: `Summon` or `Command { id: String }`. Use the plugin's parsed `Shortcut` identity for collision detection, not raw string equality.
- `BindingStatus { target: BindingTarget, shortcut: String, registered: bool, error: Option<String> }`.
- `CommandCustomization { result: SearchResult, available: bool, alias: Option<String>, shortcut: Option<String>, favorite: bool, binding_error: Option<String> }`.
- Add optional `home_section: Option<HomeSection>` and `icon_path: Option<String>` to `SearchResult`, with `HomeSection` values `favorites`, `recent`, `suggestions`. Existing extension `icon`, `action`, and `is_js` fields retain their meanings. Query results have no home section.
- Stable settings command ID: `launcher:settings`.

Host IPC:

| Command | Arguments | Result |
| --- | --- | --- |
| `get_launcher_state` | none | `LauncherSnapshot` |
| `update_launcher` | `mutation: LauncherMutation` | `LauncherSnapshot` |
| `reset_launcher` | none; UI must confirm | `LauncherSnapshot` |
| `list_launcher_commands` | `query: String` | `Vec<CommandCustomization>` |
| `execute_launcher_action` | `id: String, action: LauncherAction` | `LauncherActionResponse` |
| `set_command_shortcut` | `id: String, shortcut: Option<String>` | `Vec<BindingStatus>` |
| `get_shortcut_status` | none | `Vec<BindingStatus>` |
| `begin_shortcut_capture` | none; host injects calling window | capture ID string |
| `end_shortcut_capture` | `capture_id: String`; host verifies owner | `Vec<BindingStatus>` |
| `get_launcher_notice` | none | `Option<LauncherNotice>` |
| `acknowledge_launcher_notice` | `notice_id: String` | unit; clears only the matching pending notice |

Keep `search_query { query }` and its result-array contract. Empty query now returns home rows. Emit `supersearch://launcher-changed` with a snapshot after durable mutation and `supersearch://shortcut-status` with runtime statuses. Consumers subscribe before fetching initial state to avoid a missed-update gap. `supersearch://launcher-notice` carries shortcut-triggered execution failures/warnings to the visible palette; retain a host pending notice until the frontend acknowledges it so showing/resetting the window cannot lose the notice.

### Task 1: Durable launcher preferences and semantic mutations

**Files:** create `launcher.rs` and `commands/launcher.rs`; modify `lib.rs`, `commands/mod.rs`. Tests live in `launcher.rs` following existing isolated `tempfile` patterns.

**Interfaces:**
- `LauncherStore::load(dir: PathBuf) -> Self`
- `LauncherStore::snapshot(&self) -> LauncherSnapshot`
- `LauncherStore::apply(&self, mutation: LauncherMutation, resolved: Option<CommandRecord>) -> Result<LauncherSnapshot, String>`
- `LauncherStore::record_success(&self, record: CommandRecord, now_ms: u64) -> Result<(), String>`
- `LauncherStore::reset(&self) -> Result<LauncherSnapshot, String>`
- `LauncherStore::set_shortcut(&self, record: CommandRecord, shortcut: Option<String>) -> Result<LauncherSnapshot, String>`: crate-private durable mutation called only while the shortcut registry owns its transaction.
- `normalize_alias(value: &str) -> Result<String, String>`: trim, Unicode lowercase, then validate scalar-character length and reserved prefixes. Do not add a Unicode-normalization dependency.

- [ ] Add regression cases with these exact observable assertions: `failed_replace_preserves_memory_and_disk` compares snapshots and original file bytes after an injected replacement failure; `concurrent_mutations_survive_reload` checks two distinct favorites plus an alias after reopening; `corrupt_document_is_not_overwritten` checks byte-for-byte preservation after a rejected mutation; `unsupported_version_requires_reset` checks preservation then valid version-1 reset.
- [ ] Add `aliases_are_unique_after_normalization`: assign `"  Work  "` to one ID, reject `"work"` for another, reject `/work`, `$work`, whitespace, and 33 characters, accept 32 characters, clear via `None`. Add `history_is_bounded_and_opt_out_preserves_favorites`: 21 successes leave exactly the newest 20 IDs; repeated use moves an ID rather than duplicates it; disabling recording prevents additions; clearing recents leaves favorites/aliases intact.
- [ ] Implement semantic edits under one write lock. Serialize a proposed document, write/sync a temporary sibling, atomically replace, then commit memory. Use a vetted cross-platform atomic replacement helper rather than remove-then-rename; promote existing `tempfile` to a runtime dependency if using its persisted temporary-file support. Never publish a success before replacement succeeds.
- [ ] Manage `Arc<LauncherStore>` from Tauri's existing app data directory. Wire snapshot and mutation commands. Reuse validation limits for IDs from the action boundary. `reset_launcher` preserves unreadable original bytes in a uniquely named sibling backup before replacing them; do not delete that backup.
- [ ] Prepare the isolated store regressions for the combined verification pass. No real user data directories in tests.

### Task 2: Host-backed home, catalog resolution, aliases, and ranking

**Files:** modify `commands/search.rs`, `commands/system_search.rs`, `commands/launcher.rs`; adapt `bridge.ts` result fields. Tests remain in the Rust modules owning ordering and resolution.

**Interfaces:**
- `system_search::installed_applications() -> Vec<SearchResult>` supplies the full cached catalog, not the existing eight-result query truncation.
- `system_search::resolve_command(id: &str) -> Result<SearchResult, String>` supports application/file IDs, current system IDs, and `launcher:settings`; verifies path existence and never guesses a replacement target.
- `home_results(snapshot: &LauncherSnapshot, catalog: &[SearchResult]) -> Vec<SearchResult>` uses resolved available records and available applications.
- `rank_results(results: &mut Vec<SearchResult>, alias_id: Option<&str>, snapshot: &LauncherSnapshot)` performs alias-first, descending finite score, recent tie-break, then ID ordering; deduplicates before truncation.

- [ ] Add `home_sections_preserve_pin_order_and_deduplicate`: pin B then A, record A then C, supply ten alphabetically distinct apps; assert favorite order B/A, C only in recents, no duplicate IDs, at most eight suggested apps, settings suggestion last unless already present.
- [ ] Add `alias_resolves_outside_fuzzy_candidates`: an alias unrelated to the target title still returns that target first. Add `query_order_respects_score_before_recency`, asserting a lower-scored recent favorite cannot outrank a higher-scored match. Add `missing_target_stays_customizable_not_executable`, deleting a temporary file between recording and resolution.
- [ ] Implement catalog resolution, home results, query ranking, and Commands-pane listing. Include stored missing records in customization only. Resolve aliases before the final 12-result truncation; retain prefix-routing behavior for transient queries. Use lowercase input consistently for system-command comparisons.
- [ ] Return host-owned metadata for favorite/alias edits and reject ineligible transient/extension targets. Allow removal of a missing record without requiring its target to exist. Do not eagerly scan Spotlight for an empty query.
- [ ] Maintain the application index cache without indefinitely stale entries: refresh on explicit command-catalog load/summon with single-flight refresh, keep keystroke searches on the snapshot, and verify target existence at execution. Avoid duplicate scans from multiple windows.

### Task 3: Unified primary and secondary native actions

**Files:** create `launcher_actions.rs`; modify `commands/actions.rs`, `commands/launcher.rs`, `lib.rs`, `react-command-palette/bridge.ts`. Reuse `PlatformBackend::clipboard_write` and `open_path`.

**Interfaces:**
- `async launcher_actions::execute(app: &tauri::AppHandle, id: &str, action: LauncherAction) -> Result<LauncherActionResponse, String>` is the common native path for palette and global bindings; it offloads blocking work.
- `actions.rs` retains the existing transient action pipeline as an internal reusable function; expose only the minimum crate-local entry point needed by the dispatcher.
- Success is the underlying OS/agent result, not merely IPC acknowledgement.

- [ ] Reproduce the existing agent-result mismatch with a deterministic failing action result at the response-construction boundary; assert `success == false` propagates. Keep the regression about outcome semantics, not response wording.
- [ ] Implement primary actions for eligible IDs and preserve existing transient/extension routing. `launcher:settings` opens the existing settings window. Record recency only after a successful eligible primary action; report bookkeeping failure in `warning` without executing again.
- [ ] Implement Copy Path through the platform clipboard API. Implement macOS Reveal through bounded argument-vector `open -R <path>` execution using the existing timeout policy; do not interpolate shell text. Hide Reveal on non-macOS and reject unsupported host requests explicitly.
- [ ] Add `secondary_actions_require_path_target`, rejecting `sys:`/transient IDs for Copy Path/Reveal. Add `history_failure_does_not_repeat_successful_action`, counting one execution while asserting successful response plus warning. Missing-path failure must not record recency.
- [ ] Remove the unused `with_meta` request field and migrate all references if all callers are internal, as expected; do not retain an unused compatibility field. Preserve extension capability checks rather than rerouting extension payloads through path actions.

### Task 4: Transactional shortcut registry and shared capture

**Files:** create `shortcuts.rs`; modify `settings.rs`, `commands/settings.rs`, `commands/launcher.rs`, `lib.rs`, `settings/ipc.ts`, `settings/panes/General.tsx`; create `settings/ShortcutRecorder.tsx`.

**Interfaces:**
- `ShortcutRegistry::assign(&self, app: &AppHandle, target: BindingTarget, shortcut: Option<String>) -> Result<Vec<BindingStatus>, String>`
- `ShortcutRegistry::begin_capture(&self, app: &AppHandle, owner: &str) -> Result<String, String>`
- `ShortcutRegistry::end_capture(&self, app: &AppHandle, owner: &str, capture_id: &str) -> Result<Vec<BindingStatus>, String>`
- `ShortcutRegistry::status(&self) -> Vec<BindingStatus>`
- Shared TS `ShortcutRecorder` receives `value: string | null`, `onSave: (value: string | null) => Promise<void>`, and `onCancel: () => void`.

- [ ] Implement parsed-accelerator validation and collision detection across summon and commands. Preserve current macOS reserved-key rejection. Reassigning the same canonical accelerator to the same target is a no-op; clearing requires no replacement registration.
- [ ] Make one registry own registration and dispatch. Register a candidate before persistent commit; only committed mappings execute. Roll back candidate registration on write failure; preserve the old binding. Surface registration/rollback failures through runtime status. Remove the old unregister-first `rebind_toggle` path.
- [ ] Make existing settings persistence commit-after-atomic-write while retaining its public preference shape. Route summon updates through the same registry transaction as command shortcuts. Serialize settings and launcher binding writes with a documented registry-before-store lock order; never call back into the registry while holding a store lock. On startup, register persisted bindings independently and expose each failure without blocking the rest.
- [ ] Implement window-owned capture IDs. Suspend all app bindings when capture starts; restore committed bindings after the last capture owner ends or its window is destroyed. During capture, validate a changed binding by registering then suspending it without allowing callback dispatch. Recovery errors remain visible. Migrate old suspend/resume-toggle IPC and all callers; no obsolete aliases.
- [ ] Bind shortcut-triggered commands to Task 3's native execution path. Debounce held-key repetition by per-command in-flight state. On failure/warning, summon the palette and retain the notice until consumed; successful headless execution must not unnecessarily open the palette.
- [ ] Add deterministic transition regressions: `registration_failure_keeps_old_binding`, `persistence_failure_rolls_back_candidate`, `rollback_failure_reports_actual_status`, `canonical_collision_rejected`, `capture_owner_destruction_restores_bindings`, `unchanged_binding_is_noop`, `clearing_binding_survives_restart`. Use a minimal recording native-binding adapter for transition faults, not tests of mock echoes. Each test asserts committed mappings and usable-binding state.

### Task 5: Palette, action menu, and customization workflow

**Files:** modify `App.tsx`, `bridge.ts`, `types.ts`, `settings/SettingsApp.tsx`, `settings/ipc.ts`, `settings/panes/General.tsx`; create `launcher.ts`, `ActionMenu.tsx`, `settings/panes/Commands.tsx`. Reuse `ShortcutRecorder` from Task 4.

**Interfaces:**
- `ActionMenu({ result, onClose, onExecute, onCustomize })`; `result` is the selected `BackendResult`; `onExecute` receives `LauncherAction`; `onCustomize` receives `"favorite" | "alias" | "shortcut" | "details"`.
- `launcher.ts` exports typed IPC wrappers and the shared serialized contracts above; keep browser-only fixtures explicit and isolated from native dispatch.
- Selection is by result ID; derive the active index for rendering and keyboard traversal. Separate current query from the query associated with visible results.

- [ ] Replace empty-query clearing with home loading; subscribe-before-fetch for launcher updates. Remove frontend category reordering for searches. Home grouping follows `home_section`, not category. Category filtering preserves the underlying order.
- [ ] Implement explicit idle/loading/ready/error states and cancel stale requests. Disable execution when displayed-result query differs from current input. A synchronous in-flight ref prevents duplicate Return dispatch before React commits. Maintain valid selection on filtering and removals; zero-result End never selects -1.
- [ ] Implement footer Actions and searchable menu with keyboard ownership, accessible labels, focus restoration, and the exact Escape precedence in the spec. Ignore execution hotkeys during composition. Home/End must not hijack caret movement in alias/shortcut editors. Restore previous query and selection when returning from an extension.
- [ ] Wire primary, Copy Path, Reveal, favorite, alias, shortcut, and details operations to real host APIs. Target/action capability determines availability. Errors stay visible; successful primary actions dismiss only through the existing guarded animation path. Preserve notices across native summon/reset.
- [ ] Add Commands settings with all eligible catalog targets plus unavailable saved records, filter input, favorite controls, alias/shortcut editors, binding errors, and Remove customization. Add history opt-out, clear-history confirmation, and corrupt-store reset confirmation. Never report Saved after rejected persistence; catch failures and refresh committed state.
- [ ] Update development fixtures to exercise home sections and mutation-driven UI without claiming OS success. Browser smoke will deliberately inject delayed responses, errors, IME composition, and repeated Return to exercise review-focus item 4. No permanent tests asserting copied source strings, CSS tokens, or fixture echoes.

### Task 6: Native icons and neutral visual integration

**Files:** create `app_icons.rs`, `CommandIcon.tsx`; modify `Cargo.toml`, `tauri.conf.json`, `system_search.rs`, `CommandItem.tsx`, `DetailPane.tsx`, `styles.css`, `theme.ts`, `tailwind.config.js`, `variants.ts`, and the palette/settings markup from Task 5.

**Interfaces:**
- `AppIconCache::get(&self, app: &AppHandle, application_path: &Path) -> Result<Option<PathBuf>, String>` returns a generated local icon cache path; it never returns an arbitrary caller-provided asset path.
- `CommandIcon({ iconPath, fallback, title })` uses Tauri `convertFileSrc` only for host-returned cache paths, with a local fallback on load failure.

- [ ] Read native application icons through AppKit `NSWorkspace` and encode a 64×64 PNG with AppKit bitmap APIs on the required thread. Use typed bindings compatible with existing `objc2 = 0.6`; add only required macOS-targeted bindings/features. Non-macOS returns no native icon rather than introducing broken imports.
- [ ] Cache by application path and modification timestamp under `$APPCACHE/app-icons/`. Coalesce concurrent cache misses; never execute icon extraction on every keystroke. Populate `icon_path` only after a file exists; use a generic icon during extraction or failure. Exclude arbitrary user-controlled file reads from the asset scope.
- [ ] Enable Tauri's asset protocol for only `$APPCACHE/app-icons/**`, with corresponding `img-src` CSP entries for local assets/data used by the application. Do not loosen scripts or allow remote image origins. Check the bundled native WebView, not just browser image URLs.
- [ ] Apply the approved typography/dimensions and neutral colors across palette/settings. Remove grid/grain decoration from the live launcher. Use local generic icons for built-ins/files; preserve existing extension text icons. Retain custom accents, light mode, reduced-motion behavior, and visible focus.
- [ ] Default to list-only. Toggle persisted details; below 640 px switch to details-only with Back. Keep header/footer fixed and results scrollable at 720×480. Avoid a new animation dependency or large layout rewrite unrelated to these states.

### Task 7: Integrated verification and native acceptance

**Files:** affected Rust module tests and existing contract-test callers; existing `README.md`, `docs/usage.md`, `ROADMAP.md`, `HANDOVER.md`, `CHANGELOG.md` after behavior is proven.

- [ ] Before implementation mutations, capture red evidence for the outcome bug and the missing home/alias behavior with focused disposable probes. For new interfaces, add the deterministic regressions described above during implementation. Do not repeatedly run build/lint/test suites between tasks; run the integrated pass once when shared contracts are connected.
- [ ] Run `npm run build --workspace=supersearch-command-palette`. Required result: TypeScript and Vite complete successfully for palette and settings entries. Run `cargo test -p supersearch-app` and `cargo test -p supersearch-runtime`. Required result: all executed tests pass; report pre-existing ignored tests without representing them as coverage. If a failure reveals a defect, fix that defect and rerun the affected check, not the whole suite routinely.
- [ ] Run `npm run dev --workspace=supersearch-command-palette -- --host 127.0.0.1` and browser smoke at 720×480 and 600×480. Exercise home/search, filter order, action search, empty results, Escape precedence, Tab focus, details, light/dark themes, reduced motion, error states, and settings mutation. Inject delayed query completion and verify stale results cannot execute. Verify composing Return does not execute and two immediate Returns produce one dispatch. Capture screenshots and close the test browser.
- [ ] Launch `cargo tauri dev` from `src-tauri` with the preview server stopped so Tauri owns its configured frontend server. Observe native launch rather than treating CLI version or compilation as launch proof. Use disposable files, a benign installed application, and a non-destructive shortcut. Exercise launch, clipboard Copy Path, Finder Reveal, global summon/command shortcuts, settings capture cancel/window-close, native icons, and permission failures where safely reproducible.
- [ ] Fully stop and restart the app; verify pin order, alias, details, shortcut assignment and clearing, history opt-out, and clear-history behavior survive. Exercise summon during dismissal and over a full-screen application without replacing the existing close-handoff mechanism. Restore any temporary shortcut/settings changes made for testing.
- [ ] Verify actual clipboard contents and Finder selection for a disposable path containing spaces and quotes. Do not execute Sleep, Lock Screen, Empty Trash, or arbitrary terminal commands as smoke probes. Missing-target and filesystem-failure cases run against isolated store directories. Record native limits if system permissions prevent a scenario; do not call an unobserved criterion passing.
- [ ] Review all changed exported-symbol references and callsites, remove obsolete IPC fields/handlers and temporary smoke scripts, and update the existing docs/changelog with shipped behavior and remaining product scope. Obtain one final independent review if a reviewer can run; otherwise explicitly disclose inline review rather than claiming independent review.

## Coverage self-review

| Spec requirement | Owning tasks |
| --- | --- |
| Home sections, eligibility, relevance, aliases, stable identities | 1, 2 |
| Atomic semantic persistence, corrupt-store handling, history privacy | 1, 3, 5 |
| Native primary/secondary actions, truthful failures, no duplicate dispatch | 3, 4, 5 |
| Global shortcuts, conflict rollback, capture lifecycle, restart status | 4, 5, 7 |
| Keyboard semantics, async query safety, focus, extension navigation | 5, 7 |
| Native icons, neutral tokens, optional responsive details, reduced motion | 6, 7 |
| Settings integration and unavailable-record management | 1, 4, 5 |
| Native launch/restart proof and documentation accuracy | 7 |

Plan review checks: new shared names and serialization fields are defined above; each failure class has an owning task; separate utility scopes remain explicit; no task relies on marketplace, AI-provider setup, or working subagents. Native behavior is still unverified until execution.
