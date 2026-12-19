# Usage Guide

## Summon the palette

Default hotkey is **⌥ Space** (`Alt+Space`, Tauri accelerator syntax). It's
user-configurable — settings persist to `settings.json` under the app data
directory and survive restarts:

| Setting | Default | Meaning |
|---|---|---|
| `toggle_shortcut` | `Alt+Space` | Global summon/dismiss hotkey (e.g. `CommandOrControl+Space`) |
| `hide_on_blur` | `true` | Dismiss automatically when the palette loses focus (Spotlight-style) |
| `theme` | `dark` | UI theme identifier |

Press the hotkey again, hit **Esc**, or click away to dismiss. SuperSearch
runs as a menu-bar/accessory app (no Dock icon) and floats over full-screen
apps.

## 1. Unified search

Just start typing. A single fuzzy-ranked list merges:
- Installed applications
- Files (Spotlight `mdfind` on macOS; the platform-appropriate indexer elsewhere)
- Built-in system toggle commands (sleep, lock, dark mode, …)
- Results from any enabled extensions (see [extensions.md](extensions.md)) —
  merged into the same ranked list, not a separate panel

The selected search result supplies a muted inline suggestion. Press **Tab**
with the caret at the end to fill in its full name without launching it;
**Enter** runs the selected result. **↑ / ↓** changes the suggested result.
Substring/fuzzy matches show the proposed full name after an arrow.
Tab retains normal focus navigation when no completion is available;
**Shift+Tab** always moves focus backward. Suggestions stay hidden during
composition, arithmetic, loading, and edits in the middle of the query.

### Inline arithmetic

Type an expression such as `1+1` to see `= 2` beside it in the search bar.
Arithmetic uses a compact bar without file results or command actions.
On macOS, **Open in Calculator** sends the current valid expression to Apple's
Calculator in Scientific mode and evaluates it, replacing its current calculation.
Parentheses, percentages, and scientific notation are translated to preserve
the inline arithmetic semantics. The clipboard is untouched.
Allow SuperSearch under **System Settings → Privacy & Security → Accessibility**
and approve Automation access to System Events when prompted. Permission or
activation failures are reported in the launcher. The button is disabled for
incomplete or invalid expressions.
Supported syntax: `+`, `-`, `*`/`×`, `/`/`÷`, powers (`^`), parentheses,
decimals, scientific notation, and postfix percentages (`20% * 150 = 30`).
A trailing `=` is optional. Results use up to 12 significant digits.
Incomplete expressions clear the previous answer; invalid or undefined
calculations show an inline message. This is arithmetic, not an equation
solver or a unit/currency converter. Ordinary text restores normal search;
**Esc** clears the expression.


### Home and customization

An empty query shows Favorites, Recently Used, and Suggestions. Entries are
deduplicated; unavailable saved targets remain manageable in Settings but are
not executable. Successful primary actions update history unless recording is
disabled. Reveal and Copy Path do not update recency.

- **↑ / ↓**, **Home / End** select results; **Return** runs the selected command.
- **⌘ K** opens searchable actions; **Esc** closes the menu before clearing the
  query or dismissing the palette. **⌘ ,** opens Settings.
- **Settings → Commands** manages favorites, aliases, and global shortcuts.
  Aliases are unique, case-insensitive, single tokens of up to 32 characters;
  `/` and `$` prefixes are reserved.
- **Show Details** toggles the optional inspector. Narrow windows show a
  back-to-results control rather than compressing the result list.
- **Settings → General** can disable recording or clear history. Disabling
  recording retains existing history until explicitly cleared.

Launcher preferences are stored separately in `launcher.json` under the app
data directory. Writes replace the file atomically before updating memory.
Unreadable/unsupported data is retained for recovery; the explicit reset flow
backs it up. Shortcut registration failures are displayed rather than silently
replacing the assigned shortcut. Capture suspends launcher bindings and restores
them when recording ends, loses focus, or its window closes.

The browser preview uses sample search/customization data and cannot launch
native applications. Use the Tauri app to exercise OS actions and global keys.

## 2. Natural-language agent

Full conversational commands route through the intent classifier
(`agent::patterns`, zero-latency, fully local — no LLM, no network call) and
are compiled into a `TaskGraph` before anything touches the OS:

- `"open chrome in incognito"`
- `"launch spotify and search imagine dragons"`
- `"search the web for how to center a div"`

Multi-step phrasing (`"open X and do Y"`) compiles to a `MultiStep` intent —
each step is authorized and journaled independently.

## 3. Direct app injection (`/appname`)

Prefix with `/` and an app name to send text to that app's focused editable
input, waking it if it's closed:

Typing `/` lists installed applications; continue with `/bra` to narrow the list.
Use **↑ / ↓** to choose an app and **Tab** to fill its name plus a trailing space.
Clicking a suggestion or pressing **Enter** while choosing an app also only
fills the target—it does not launch or execute anything.
Multi-word names are quoted automatically: `/"Brave Browser" `.
Then type the task, for example `/"Brave Browser" open github.com`, and press
**Enter** to execute. Existing aliases such as `/brave` and `/chrome` still work.

- `/chatgpt what is regression` opens a new chat, fills the composer, and
  submits the prompt. SuperSearch verifies that the composer accepted the text
  and cleared after submission.
- Other apps receive the literal task text followed by **Return** in their
  focused message/search field. Slash commands do not interpret arbitrary
  natural-language instructions or navigate an app's UI.

This requires **Accessibility** and **Automation** permission on macOS.
Enable SuperSearch in **System Settings → Privacy & Security**. If permission
is missing, no editable input is ready, focus changes, or text delivery fails,
SuperSearch returns to the foreground with an error rather than silently
reporting success. The clipboard is not changed.

## 4. Terminal execution (`$` / `/terminal`)

- `$ htop`
- `/terminal python3 server.py`

Pipes the command directly into a live terminal session via argv — never
through a shell string, so shell metacharacters in the rest of your query
can't leak into the command.

## Every query goes through `agent_check` first

The frontend calls `agent_check(query)` to decide whether a query is a plain
search or should route to `agent_query(query)` (the classification →
planning → execution pipeline). Queries are capped at 2048 bytes
(`MAX_QUERY_LEN`) and validated before entering the pipeline — empty or
oversized input is rejected at the IPC boundary, not deep in the runtime.

## Permissions you'll be asked for (macOS)

| Permission | Why | Required for |
|---|---|---|
| Accessibility | Synthesize keystrokes into other apps | `/app …` commands, multi-step agent intents |
| Input Monitoring | Register the global hotkey | Summoning the palette at all |

If Option+Space doesn't summon the window, or app commands silently do
nothing, check **System Settings → Privacy & Security** for both.
