# SuperSearch: Daily-Driver and Interaction Parity

Status: approved by the user; implementation plan in preparation. Product implementation has not begun.

## 1. Intent and scope

The user selected both daily-driver parity and visual/interaction parity with Raycast, then approved starting with the launcher and keyboard workflow. Keep Tauri, Rust, React, and SuperSearch branding. Build native working behavior, not a marketing-site clone or a browser-only demonstration.

The full product scope remains:

1. Launcher and keyboard workflow: this specification.
2. Calculator and conversions.
3. Clipboard history with exclusion and retention controls.
4. Quicklinks and snippets.
5. Window management.
6. Repairs to the existing React extension integration.

Items 2–6 are separate implementation designs, not silently removed requirements. Completing this launcher specification does not constitute full Raycast parity. Marketplace compatibility, cross-device sync, and general-purpose LLM chat are not part of the selected first delivery.

macOS is the native acceptance target. Preserve existing non-macOS compilation paths and do not claim untested cross-platform behavior. Reuse platform backends where they already implement an operation.

## 2. Observed baseline

- `react-command-palette/App.tsx` renders search, filters, keyboard selection, a persistent detail pane, and extension navigation. Empty queries clear all results.
- `src-tauri/src/commands/search.rs` merges applications, Spotlight files, system commands, agent intents, and extension results; it sorts by score and truncates to 12. The frontend then sorts by category and groups results, potentially overriding relevance.
- `src-tauri/src/commands/actions.rs` dispatches native actions. `with_meta` is unused. Its agent branch currently returns `success: true` independently of the agent result.
- `src-tauri/src/settings.rs` owns file-backed appearance and summon preferences. `commands/settings.rs` persists a changed shortcut before attempting its native registration; `rebind_toggle` unregisters the old shortcut first. Extending shortcuts must not inherit this failure mode.
- `settings/panes/Extensions.tsx` already supplies local install, enable/disable, trust, and uninstall controls.
- React extension callbacks and timer behavior are incomplete. This specification must preserve existing extension search routing, but does not pretend to repair the entire runtime.
- Prior browser smoke exercised search, keyboard selection, and settings using the repository's development mocks. Native actions and restart persistence remain unverified.

## 3. User experience

### Home and search

Summoning opens a focused search field. An empty query shows Favorites, then Recently Used, then Suggestions. A result appears in only one section. Favorites retain pin order. Recents contain at most 20 successfully executed eligible commands, newest first. Suggestions contain up to eight installed applications ordered by display name, followed by the built-in Open Settings command; deduplicate against preceding sections.

Only stable application, file, and built-in command targets are eligible for favorites, usage history, aliases, and global command shortcuts in this delivery. Free-text terminal commands, injected app instructions, natural-language queries, and query-generated extension results remain searchable/executable but are not persisted as reusable command definitions. This avoids saving private query text and executing stale extension payloads. Future utility commands can become eligible using the same stable command identity contract.

For nonempty queries, preserve the backend's relevance ordering. Do not regroup by category in a way that changes the order. Show category as secondary row metadata; retain the existing category filter. Exact aliases rank first, then the existing relevance score, then most recent successful use as a tie-breaker, then command ID for deterministic ordering. Favorite status does not allow an irrelevant item to displace a relevant match. Resolve alias targets independently of fuzzy-search candidate generation so an alias need not resemble its target's title.

The 60 ms debounce and stale-response guard remain. Empty state, searching, search failure, and no matches are distinct. A response for an older query may never replace newer results. An in-flight search must not execute an old result after the input has changed; Enter is disabled until the visible result set corresponds to the current query.

### Visual system

Keep the existing 720×480 initial native window, transparent window boundary, and rounded shell. Use neutral dark/light surfaces, restrained accent selection, system UI typography, 44 px result rows, a 56 px search header, and a 36 px footer. Remove decorative grid/grain and dominant amber tint from the launcher. Accent settings remain supported.

Use native application icons, loaded by the host from installed application metadata and cached by application path and modification time. Do not shell out or re-encode icons per keystroke. Render local image assets through a narrowly scoped Tauri asset mechanism, not arbitrary remote URLs. Generic local icons cover unavailable icons, files, and system commands. Retain existing text/emoji extension icons until the extension component contract is separately migrated.

The default view is a full-width results list. Show Details is an explicit action that opens a right-hand pane; Hide Details returns to full-width results. Remember this preference across restart. At widths below 640 px, details replace the results area and expose a keyboard-accessible Back control rather than squeezing two unreadable columns.

The footer shows the selected command's primary action, its Return hint, and an Actions button with Command-K on macOS or Control-K elsewhere. Settings uses the same neutral tokens without replacing its working preference and extension-management flows.

### Action menu

Command-K opens a searchable action menu anchored above the footer. It captures its own navigation and Return; these keys must not also reach the results list. Closing restores search focus and selected result identity.

Actions are derived from target capabilities:

| Target | Actions |
| --- | --- |
| Application | Open; Reveal in Finder on macOS; Copy Path; Add/Remove Favorite; Set/Clear Alias; Set/Clear Shortcut; Show/Hide Details |
| File | Open; Reveal in Finder on macOS; Copy Path; Add/Remove Favorite; Set/Clear Alias; Set/Clear Shortcut; Show/Hide Details |
| Built-in command | Run; Add/Remove Favorite; Set/Clear Alias; Set/Clear Shortcut; Show/Hide Details |
| Transient or extension result | Existing primary action; Show/Hide Details |

Copy Path writes through the existing host clipboard operation; it does not close the palette. Reveal uses an argument-vector OS invocation, never interpolated shell text. Successful Open/Run closes the palette using the existing animated close handoff. Failures retain the palette and present an actionable error. Repeated Return while an execution is pending cannot dispatch it twice. A bookkeeping failure after a successful OS action must not cause the OS action to be retried.

### Keyboard contract

- Up/Down navigate the active list; Home/End select its boundaries only while list navigation owns focus. With zero rows, selection stays empty.
- Return executes the selected result or active action, never both. Text composition must finish before Return is interpreted as execution.
- Escape closes the topmost menu/editor first; then exits details-only or extension view; then clears a nonempty query; then dismisses the root palette.
- Command-K/Control-K toggles Actions; Command-comma/Control-comma opens Settings.
- Tab and Shift-Tab traverse actionable controls with visible focus; no keyboard trap.
- Native shortcut capture suspends all SuperSearch global bindings, not just summon. It resumes them after save, cancel, lost capture, or settings-window destruction.
- Summon/dismiss, blur, full-screen Spaces, and re-summoning during an exit animation retain the current close-handoff safeguards.

## 4. Persistent command identity and host behavior

Add a focused launcher store under the existing Tauri application data directory, separate from appearance settings. Its versioned `launcher.json` contains stable command records keyed by command ID, favorite order, successful-use timestamps, aliases, shortcut assignments, and the details preference. Persist only metadata needed to rediscover eligible targets; never persist executable frontend callbacks or arbitrary serialized extension actions.

Use the existing `app:` and `file:` identities and the existing built-in system IDs. The Open Settings command gets a stable launcher-owned ID. Resolve stored IDs to current host metadata before execution. Deleted applications/files stay visible in customization settings as unavailable, can be removed there, and are excluded from executable home results. Never silently retarget a missing path to an unrelated application.

Store writes are host-owned semantic operations rather than client-side whole-document replacement. Serialize writes; write a temporary sibling file and atomically replace the destination before committing in-memory state or broadcasting change. A failed write leaves the prior durable and in-memory state intact. Missing store means an empty initial state. Malformed or unsupported-version data is preserved, reported, and not overwritten until explicit user reset.

Do not copy the current settings store's release-lock-before-write pattern into launcher persistence. Alias, shortcut, favorite, and usage changes from multiple windows must not overwrite one another. History can be cleared independently without removing favorites or customization. Users may disable recent-history recording; the default is enabled, recording only eligible command IDs after successful primary execution, not queries or document contents.

Resolve primary and secondary actions through one host execution path shared by palette selection and native command shortcuts. Preserve capability-gated execution for existing extension actions. The frontend cannot choose arbitrary executable binaries for secondary actions. Propagate the actual agent outcome instead of reporting unconditional success.

## 5. Aliases and shortcuts

Aliases are trimmed, case-insensitive, single tokens of 1–32 Unicode characters, with no whitespace and no leading `/` or `$`. Reject duplicate aliases after normalization. Empty input in the editor clears an alias. Exact matching does not execute automatically: the user presses Return.

Global command shortcuts use the existing Tauri global-shortcut plugin and native accelerator parser. Require a modifier plus a non-modifier key. Reject duplicate canonical accelerators, the summon binding, and existing macOS-reserved combinations. Registration failure reports the conflict and leaves the old binding active.

Changing any summon/command binding is serialized across the shared binding registry. Validate and register the replacement before removing the old binding; persist the proposed state before publishing it. On persistence failure, unregister the replacement and retain the old binding. If rollback itself fails, expose the actual registration state and error rather than displaying a fictitious saved success. Native callback dispatch reads the committed binding state.

Startup registers persisted valid bindings. One unavailable shortcut must not prevent other commands or summon from working. Failed bindings remain visible with their error in Settings; they are not silently replaced or dropped. Shortcuts to missing targets report the unavailable target without recording success.

Add a Commands settings pane to search and manage eligible commands, aliases, favorites, and shortcuts. Extend General with recent-history recording and Clear Recent History. Capture and validation behavior is shared with the existing summon-shortcut UI, not duplicated in a second control with different rules.

## 6. Implementation boundaries

Existing files to integrate:

- `src-tauri/src/commands/search.rs`: home results, alias resolution, stable ordering, and command metadata.
- `src-tauri/src/commands/actions.rs`: primary outcome truthfulness and unified secondary-action dispatch.
- `src-tauri/src/lib.rs` and `commands/settings.rs`: managed launcher state, shared shortcut lifecycle, and startup status.
- `react-command-palette/App.tsx`, `bridge.ts`, `types.ts`: host-backed home/query flow, stable selection, explicit loading/error state, and action-menu integration.
- `CommandItem.tsx`, `DetailPane.tsx`, `styles.css`, `theme.ts`, and settings UI: visual changes, local icons, optional details, and customization controls.

New focused units:

- `src-tauri/src/launcher.rs`: persistent metadata, target eligibility, alias uniqueness, and recent-history policy.
- `src-tauri/src/shortcuts.rs`: shared binding ownership, capture suspension, transactional reassignment, and startup status.
- `src-tauri/src/commands/launcher.rs`: semantic launcher mutation and customization IPC.
- `react-command-palette/ActionMenu.tsx`: action filtering, keyboard ownership, focus restoration, and alias/shortcut editor entry points.
- `react-command-palette/settings/panes/Commands.tsx`: command customization and unavailable-target/binding status.

Keep rendering, persistence, and OS execution separate. Do not build a new plugin architecture or a general UI framework. Before implementation, enumerate references for changed exported contracts and migrate every caller, including development mocks and existing tests; do not retain dead compatibility aliases.

## 7. Acceptance and verification

The launcher delivery is complete only when these behaviors are exercised:

1. Native summon focuses search; app/file results launch actual installed targets; dismiss/re-summon and full-screen overlay behavior continue to work.
2. A favorite, alias, details preference, and command shortcut survive a full process restart; unfavorite and clear operations also survive restart.
3. Empty-query sections deduplicate commands and update after successful execution. Failed execution never adds recent history. Disabled history never records new usage.
4. A non-title alias resolves the intended target; mixed-case aliases collide; reserved/duplicate/unregisterable shortcuts leave the prior binding usable.
5. Actions run with keyboard alone. Copy Path produces the exact path on the native clipboard. Reveal selects the target in Finder. Repeated Return dispatches once.
6. Arrow navigation, selection, and actions refer to the same result after filtering and async responses. Slow stale responses cannot overwrite a newer query or execute its stale selection.
7. Native app icons render; missing icons have a local fallback. Dark/light themes remain legible; reduced motion is respected; visible focus and accessible names exist on every interactive control.
8. At 720×480, no footer clipping or permanently dominant details pane; verify the details-only narrow mode and resized window visually.
9. A missing target, denied permission, failed launch, corrupt launcher store, persistence failure, and shortcut registration failure produce truthful recoverable states.
10. Existing extension search routing and Settings flows remain intact. Do not claim V8 extension lifecycle parity based on this work.

Use deterministic isolated Rust regressions for ordering, store atomicity/error handling, alias uniqueness, history eligibility, and shortcut state transitions. Use actual browser interaction for layout/navigation and the native Tauri application for OS behavior. Browser mocks are useful for development but cannot satisfy native acceptance. Smoke probes may use disposable files and temporary data directories; never execute destructive system commands to prove dispatch.

Run the affected test/build checks once after integration, then native smoke verification. Record commands and observations, including any environmental limits. Update README/usage, roadmap, handover, and changelog to describe shipped behavior and remaining scope accurately; remove temporary smoke scaffolding. Do not label the full project Raycast-equivalent until the remaining utility and runtime scopes have their own native proof.

## 8. Review decision

This document defines the first independently deliverable subsystem, not a reduction of the approved product target. Review the launcher interactions, persistence/privacy rules, and shortcut behavior before producing its file-by-file implementation plan. Remaining utility specifications follow this command model rather than introducing separate launchers or action conventions.
