//! Search command — real search coordinator across all indexes.
//!
//! Queries applications, files (Spotlight), and system commands,
//! then merges and ranks results by fuzzy score.

use std::sync::Arc;

use serde::Serialize;
use tauri::command;

use super::system_search;
use crate::state::AppState;
use supersearch_runtime::agent::AgentController;
use supersearch_runtime::extension::{ExtensionAction, ExtensionRegistry};

/// A single search result item.
///
/// All sources (apps, files, system commands, the agent, and extensions) are
/// produced as `SearchResult`s and merged into one ranked list. `category` is
/// the provenance tag; `action`, when present, carries an extension result's
/// declared action so the front-end can route activation to
/// `execute_extension_action` (the extension id is encoded in `id` as
/// `ext:<id>::<title>`).
#[derive(Debug, Clone, Default, Serialize)]
pub struct SearchResult {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub category: String,
    pub icon: String,
    pub score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<ExtensionAction>,
    /// True when the result is a JS extension that must be launched via the V8
    /// isolate (`launch_extension`) rather than `execute_extension_action`.
    #[serde(default)]
    pub is_js: bool,
    pub home_section: Option<String>,
    pub icon_path: Option<String>,
    /// Selecting this row fills the query instead of executing an action.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion: Option<String>,
}

/// Execute a unified search query across all indexes.
///
/// Search sources (merged and ranked):
/// 1. Application bundles (/Applications, ~/Applications, /System/Applications)
/// 2. Files via Spotlight (mdfind)
/// 3. Built-in system commands
///
/// The pipeline below spawns blocking OS work (`mdfind`, extension
/// subprocesses). It runs on a dedicated blocking thread via `spawn_blocking`
/// rather than inline on the IPC caller's thread — a plain (non-`async`) Tauri
/// command executes its body synchronously on whatever thread delivers the
/// IPC message, which on macOS is the WKWebView's main thread. Since this
/// command fires on (debounced) every keystroke, running `mdfind` inline
/// froze the entire window — no typing, no animation, unresponsive hotkeys —
/// for as long as each search took.
#[command]
pub async fn search_query(
    query: String,
    state: tauri::State<'_, AppState>,
    registry: tauri::State<'_, Arc<ExtensionRegistry>>,
    launcher: tauri::State<'_, Arc<crate::launcher::LauncherStore>>,
) -> Result<Vec<SearchResult>, String> {
    let agent = state.agent.clone();
    let registry = registry.inner().clone();
    let snapshot = launcher.snapshot();
    tokio::task::spawn_blocking(move || {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            system_search::refresh_applications();
            return super::launcher::home_results(&snapshot);
        }
        if let Some((name, task)) = slash_target(query.trim()) {
            if task.is_empty() {
                let apps = if name.is_empty() {
                    system_search::installed_applications()
                } else {
                    system_search::search_applications(name)
                };
                let mut suggestions: Vec<_> = apps.into_iter().filter_map(slash_suggestion).collect();
                suggestions.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
                suggestions.truncate(12);
                return suggestions;
            }
        }
        let alias_id = snapshot.document.records.values().find(|r| r.alias.as_deref() == Some(q.as_str())).map(|r| r.id.clone());
        let mut results = run_search(query, &agent, &registry);
        if let Some(id) = &alias_id {
            if let Ok(row) = system_search::resolve_command(id) { results.push(row); }
        }
        super::launcher::rank_results(&mut results, alias_id.as_deref(), &snapshot);
        results.truncate(12);
        results
    })
        .await
        .map_err(|e| format!("search task panicked: {e}"))
}

/// The actual (blocking, OS-touching) search pipeline. See `search_query`'s
/// doc comment for why this is offloaded to a blocking thread.
fn run_search(query: String, agent: &AgentController, registry: &ExtensionRegistry) -> Vec<SearchResult> {
    let q = query.trim();

    if q.is_empty() {
        return Vec::new();
    }

    let mut results = Vec::new();

    // Prefix routing ($ / terminal / /app) short-circuits the rest.
    if let Some(cmd) = command_prefix_result(q) {
        return vec![cmd];
    }

    let q_lower = q.to_lowercase();

    // 1. Application search.
    let mut system_apps = system_search::search_applications(&q_lower);
    results.append(&mut system_apps);

    // 2. Files via Spotlight (skip 1-char queries to avoid noise / a costly
    //    mdfind that matches nearly everything).
    if q.len() >= 2 {
        let mut files = system_search::search_files(&q_lower);
        results.append(&mut files);
    }

    // 3. System commands (fuzzy filtered).
    let sys_commands = system_search::system_commands();
    for mut cmd in sys_commands {
        let title_lower = cmd.title.to_lowercase();
        let subtitle_lower = cmd.subtitle.to_lowercase();

        if title_lower.contains(&q_lower) {
            cmd.score = 0.85;
            results.push(cmd);
        } else if subtitle_lower.contains(&q_lower) {
            cmd.score = 0.5;
            results.push(cmd);
        } else if q_lower.chars().all(|c| title_lower.contains(c)) {
            cmd.score = 0.25;
            results.push(cmd);
        }
    }

    // 4. If it looks like a natural-language command, add an "Ask Agent" result.
    if agent.is_agent_query(&query) {
        results.insert(0, SearchResult {
            id: format!("agent:{}", query),
            title: format!("⚡ {}", query),
            subtitle: "Execute with AI Agent".into(),
            category: "Agent".into(),
            icon: "🤖".into(),
            score: 1.5, // Always rank first.
            ..Default::default()
        });
    }

    // 5. Enabled (and, for scripts, trusted) extensions — fanned out
    //    concurrently with a tight budget, then merged into the same ranking.
    for hit in registry.query(q) {
        results.push(extension_hit_to_result(&query, hit));
    }

    // Sort by score descending.
    results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    results
}

/// Convert an extension query hit into a ranked [`SearchResult`]. Extensions
/// opt in by keyword, so a hit is already relevant; a title that contains the
/// query ranks a little higher. The id encodes the source extension so the
/// front-end can route activation back through `execute_extension_action`.
fn extension_hit_to_result(
    query: &str,
    hit: supersearch_runtime::extension::ExtensionQueryHit,
) -> SearchResult {
    let score = if hit.title.to_lowercase().contains(&query.trim().to_lowercase()) {
        0.95
    } else {
        0.8
    };
    let is_js = hit.kind == supersearch_runtime::extension::ExtensionKind::Js;
    SearchResult {
        id: format!("ext:{}::{}", hit.extension_id, hit.title),
        title: hit.title,
        subtitle: hit.subtitle,
        category: "Extension".into(),
        icon: "🧩".into(),
        score,
        action: hit.action,
        is_js,
        ..Default::default()
    }
}

/// Quoted app names let a completed multi-word target remain distinct from its task.
fn slash_target(query: &str) -> Option<(&str, &str)> {
    let rest = query.strip_prefix('/')?;
    if let Some(quoted) = rest.strip_prefix('"') {
        return Some(match quoted.find('"') {
            Some(end) => (&quoted[..end], quoted[end + 1..].trim()),
            None => (quoted, ""),
        });
    }
    Some(match rest.find(char::is_whitespace) {
        Some(end) => (&rest[..end], rest[end..].trim()),
        None => (rest, ""),
    })
}

fn slash_suggestion(mut row: SearchResult) -> Option<SearchResult> {
    // These delimiters cannot be represented by the app-command wire format.
    if row.title.contains(['"', '|', '\n', '\r']) { return None; }
    let target = if row.title.chars().any(char::is_whitespace) {
        format!("\"{}\"", row.title)
    } else { row.title.clone() };
    row.completion = Some(format!("/{target} "));
    row.subtitle = "Tab to select this app, then type what to do".into();
    Some(row)
}

/// Map a `$`/`/terminal`/`/app` prefixed query to its synthetic command result.
/// Pure (no IPC/OS), so it is unit-testable. Returns `None` if not a command.
fn command_prefix_result(q: &str) -> Option<SearchResult> {
    // Terminal: "$ cmd", "$cmd", or "/terminal cmd".
    if q.starts_with('$') || q.starts_with("/terminal ") {
        let cmd = q
            .strip_prefix("$ ")
            .or_else(|| q.strip_prefix('$'))
            .or_else(|| q.strip_prefix("/terminal "))
            .unwrap_or("")
            .trim();
        if cmd.is_empty() {
            return None;
        }
        return Some(SearchResult {
            id: format!("terminal:{}", cmd),
            title: "Execute in Terminal".into(),
            subtitle: cmd.to_string(),
            category: "Command".into(),
            icon: "💻".into(),
            score: 2.0,
            ..Default::default()
        });
    }

    // App command: "/app some task".
    if let Some((raw, task)) = slash_target(q) {
            if !raw.is_empty() && !task.is_empty() && !raw.contains('|') {
                let app_name = match raw.to_lowercase().as_str() {
                    "chrome" => "Google Chrome",
                    "brave" => "Brave Browser",
                    "edge" => "Microsoft Edge",
                    "safari" => "Safari",
                    "firefox" => "Firefox",
                    _ => raw,
                };
                return Some(SearchResult {
                    id: format!("appcmd:{}|{}", app_name, task),
                    title: format!("Execute in {}", app_name),
                    subtitle: task.to_string(),
                    category: "Command".into(),
                    icon: "🤖".into(),
                    score: 2.0,
                    ..Default::default()
                });
            }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use supersearch_runtime::extension::{ExtensionQueryHit, manifest::ExtensionKind};

    #[test]
    fn extension_hit_merges_as_ranked_routable_result() {
        let hit = ExtensionQueryHit {
            extension_id: "spotify".into(),
            title: "Play Daft Punk".into(),
            subtitle: "Artist".into(),
            kind: ExtensionKind::Script,
            action: Some(ExtensionAction::OpenUrl { url: "https://open.spotify.com/x".into() }),
        };
        let r = extension_hit_to_result("daft", hit);
        // Provenance + routing: category tags it; id encodes the source extension
        // so the front-end can dispatch to `execute_extension_action`.
        assert_eq!(r.category, "Extension");
        assert!(r.id.starts_with("ext:spotify::"), "id must encode the extension id");
        assert!(r.action.is_some(), "the extension action must be carried for routing");
        // Title contains the query → ranked above a non-matching hit.
        assert!(r.score > 0.9);

        let other = ExtensionQueryHit {
            extension_id: "x".into(),
            title: "Unrelated".into(),
            subtitle: String::new(),
            kind: ExtensionKind::Script,
            action: None,
        };
        assert!(extension_hit_to_result("zzz", other).score < r.score);
    }

    #[test]
    fn terminal_dollar_and_slash_forms() {
        assert_eq!(command_prefix_result("$ ls -la").unwrap().id, "terminal:ls -la");
        assert_eq!(command_prefix_result("$htop").unwrap().id, "terminal:htop");
        assert_eq!(command_prefix_result("/terminal echo hi").unwrap().id, "terminal:echo hi");
    }

    #[test]
    fn appcmd_aliases_and_passthrough() {
        assert_eq!(command_prefix_result("/chrome open github").unwrap().id, "appcmd:Google Chrome|open github");
        assert_eq!(command_prefix_result("/notes write a memo").unwrap().id, "appcmd:notes|write a memo");
    }

    #[test]
    fn non_commands_return_none() {
        assert!(command_prefix_result("hello world").is_none());
        assert!(command_prefix_result("$").is_none());
        assert!(command_prefix_result("$   ").is_none());
        assert!(command_prefix_result("/app").is_none());
    }

    #[test]
    fn slash_completion_preserves_multiword_target_and_task() {
        let row = slash_suggestion(SearchResult {
            title: "Brave Browser".into(), id: "app:/Applications/Brave Browser.app".into(),
            ..Default::default()
        }).unwrap();
        assert_eq!(row.completion.as_deref(), Some("/\"Brave Browser\" "));
        assert!(command_prefix_result(row.completion.as_deref().unwrap()).is_none());
        let query = format!("{}search for rust", row.completion.unwrap());
        assert_eq!(command_prefix_result(&query).unwrap().id, "appcmd:Brave Browser|search for rust");
        assert_eq!(slash_target("/bra"), Some(("bra", "")));
        assert_eq!(slash_target("/"), Some(("", "")));
        assert_eq!(slash_target("/\"Visual Studio"), Some(("Visual Studio", "")));
        assert_eq!(slash_target("/brave search web"), Some(("brave", "search web")));
        assert!(slash_suggestion(SearchResult { title: "bad|name".into(), ..Default::default() }).is_none());
    }
}
