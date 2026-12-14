use super::{search::SearchResult, system_search};
use crate::launcher::{CommandRecord, LauncherMutation, LauncherSnapshot, LauncherStore};
use serde::Serialize;
use std::{collections::HashSet, sync::Arc};
use tauri::{AppHandle, Emitter, Manager};

pub fn record(row: &SearchResult) -> CommandRecord {
    CommandRecord {
        id: row.id.clone(),
        title: row.title.clone(),
        category: row.category.clone(),
        ..Default::default()
    }
}
pub fn home_results(snapshot: &LauncherSnapshot) -> Vec<SearchResult> {
    let mut results = Vec::new();
    let mut seen = HashSet::new();
    for (ids, section) in [
        (&snapshot.document.favorites, "favorites"),
        (&snapshot.document.recents, "recent"),
    ] {
        for id in ids {
            if let Ok(mut row) = system_search::resolve_command(id) {
                if seen.insert(id.clone()) {
                    row.home_section = Some(section.into());
                    results.push(row);
                }
            }
        }
    }
    let mut apps = system_search::installed_applications();
    apps.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    let mut count = 0;
    for mut row in apps {
        if seen.insert(row.id.clone()) && std::path::Path::new(&row.subtitle).exists() {
            row.home_section = Some("suggestions".into());
            results.push(row);
            count += 1;
            if count == 8 {
                break;
            }
        }
    }
    if seen.insert("launcher:settings".into()) {
        if let Ok(mut row) = system_search::resolve_command("launcher:settings") {
            row.home_section = Some("suggestions".into());
            results.push(row);
        }
    }
    results
}
pub fn rank_results(
    results: &mut Vec<SearchResult>,
    alias: Option<&str>,
    snapshot: &LauncherSnapshot,
) {
    results.sort_by(|a, b| {
        let recent = |id: &str| {
            snapshot
                .document
                .records
                .get(id)
                .and_then(|r| r.last_used_ms)
                .unwrap_or(0)
        };
        (Some(b.id.as_str()) == alias)
            .cmp(&(Some(a.id.as_str()) == alias))
            .then_with(|| b.score.total_cmp(&a.score))
            .then_with(|| recent(&b.id).cmp(&recent(&a.id)))
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut seen = HashSet::new();
    results.retain(|r| seen.insert(r.id.clone()));
}
pub fn changed(app: &AppHandle) {
    let snapshot = app.state::<Arc<LauncherStore>>().snapshot();
    let _ = app.emit("supersearch://launcher-changed", snapshot);
}
#[tauri::command]
pub fn get_launcher_state(store: tauri::State<'_, Arc<LauncherStore>>) -> LauncherSnapshot {
    store.snapshot()
}
#[tauri::command]
pub fn update_launcher(
    app: AppHandle,
    mutation: LauncherMutation,
    store: tauri::State<'_, Arc<LauncherStore>>,
) -> Result<LauncherSnapshot, String> {
    let id = match &mutation {
        LauncherMutation::Favorite { id, .. } | LauncherMutation::Alias { id, .. } => Some(id),
        _ => None,
    };
    let resolved = id
        .map(|id| system_search::resolve_command(id).map(|r| record(&r)))
        .transpose();
    let resolved = match resolved {
        Ok(r) => r,
        Err(e) => {
            if id.is_some_and(|id| store.snapshot().document.records.contains_key(id)) {
                None
            } else {
                return Err(e);
            }
        }
    };
    if let LauncherMutation::RemoveCommand { id } = &mutation {
        app.state::<crate::shortcuts::ShortcutRegistry>()
            .remove_command(&app, id.clone())?;
        return Ok(store.snapshot());
    }
    let snapshot = store.apply(mutation, resolved)?;
    changed(&app);
    Ok(snapshot)
}
#[tauri::command]
pub fn reset_launcher(
    app: AppHandle,
    store: tauri::State<'_, Arc<LauncherStore>>,
) -> Result<LauncherSnapshot, String> {
    let _ = store;
    app.state::<crate::shortcuts::ShortcutRegistry>()
        .reset_launcher(&app)
}
#[derive(Serialize)]
pub struct CommandCustomization {
    pub result: SearchResult,
    pub available: bool,
    pub alias: Option<String>,
    pub shortcut: Option<String>,
    pub favorite: bool,
    pub binding_error: Option<String>,
}
#[tauri::command]
pub async fn list_launcher_commands(
    app: AppHandle,
    query: String,
) -> Result<Vec<CommandCustomization>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        system_search::refresh_applications();
        let snapshot = app.state::<Arc<LauncherStore>>().snapshot();
        let statuses = app.state::<crate::shortcuts::ShortcutRegistry>().status();
        let mut rows = system_search::installed_applications();
        rows.extend(system_search::system_commands());
        rows.push(system_search::resolve_command("launcher:settings")?);
        let mut seen: HashSet<_> = rows.iter().map(|r| r.id.clone()).collect();
        for r in snapshot.document.records.values() {
            if seen.insert(r.id.clone()) {
                rows.push(
                    system_search::resolve_command(&r.id).unwrap_or_else(|_| SearchResult {
                        id: r.id.clone(),
                        title: r.title.clone(),
                        category: r.category.clone(),
                        ..Default::default()
                    }),
                );
            }
        }
        let query = query.trim().to_lowercase();
        rows.sort_by(|a, b| {
            a.title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then(a.id.cmp(&b.id))
        });
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                let r = snapshot.document.records.get(&row.id);
                let alias = r.and_then(|r| r.alias.clone());
                if !row.title.to_lowercase().contains(&query)
                    && !alias.as_deref().unwrap_or("").contains(&query)
                {
                    return None;
                }
                let binding_error = statuses
                    .iter()
                    .find(|s| {
                        s.target == crate::shortcuts::BindingTarget::Command { id: row.id.clone() }
                    })
                    .and_then(|s| s.error.clone());
                Some(CommandCustomization {
                    available: system_search::resolve_command(&row.id).is_ok(),
                    favorite: snapshot.document.favorites.contains(&row.id),
                    shortcut: r.and_then(|r| r.shortcut.clone()),
                    alias,
                    result: row,
                    binding_error,
                })
            })
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn execute_launcher_action(
    app: AppHandle,
    id: String,
    action: crate::launcher_actions::LauncherAction,
) -> Result<crate::launcher_actions::LauncherActionResponse, String> {
    crate::launcher_actions::execute(&app, &id, action).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_order_respects_score_before_recency_and_alias_overrides() {
        let mut snapshot = LauncherSnapshot {
            document: Default::default(),
            load_error: None,
        };
        snapshot.document.records.insert(
            "app:b".into(),
            CommandRecord {
                id: "app:b".into(),
                last_used_ms: Some(100),
                ..Default::default()
            },
        );
        let mut rows = vec![
            SearchResult {
                id: "app:b".into(),
                score: 0.5,
                ..Default::default()
            },
            SearchResult {
                id: "app:a".into(),
                score: 1.0,
                ..Default::default()
            },
        ];
        rank_results(&mut rows, None, &snapshot);
        assert_eq!(rows[0].id, "app:a");
        rank_results(&mut rows, Some("app:b"), &snapshot);
        assert_eq!(rows[0].id, "app:b");
    }
    #[test]
    fn missing_target_stays_customizable_not_executable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.txt");
        std::fs::write(&path, "note").unwrap();
        let id = format!("file:{}", path.display());
        assert!(system_search::resolve_command(&id).is_ok());
        std::fs::remove_file(path).unwrap();
        assert!(system_search::resolve_command(&id).is_err());
    }
}
