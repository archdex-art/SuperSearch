//! Durable launcher customization. Queries and executable callbacks are never stored.
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct CommandRecord {
    pub id: String,
    pub title: String,
    pub category: String,
    pub alias: Option<String>,
    pub shortcut: Option<String>,
    pub last_used_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LauncherDocument {
    pub version: u32,
    pub records: BTreeMap<String, CommandRecord>,
    pub favorites: Vec<String>,
    pub recents: Vec<String>,
    pub record_history: bool,
    pub show_details: bool,
}
impl Default for LauncherDocument {
    fn default() -> Self {
        Self {
            version: 1,
            records: BTreeMap::new(),
            favorites: vec![],
            recents: vec![],
            record_history: true,
            show_details: false,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct LauncherSnapshot {
    pub document: LauncherDocument,
    pub load_error: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LauncherMutation {
    Favorite { id: String, enabled: bool },
    Alias { id: String, alias: Option<String> },
    HistoryEnabled { enabled: bool },
    ClearHistory,
    ShowDetails { enabled: bool },
    RemoveCommand { id: String },
}

pub fn eligible(id: &str) -> bool {
    id.starts_with("app:")
        || id.starts_with("file:")
        || id.starts_with("sys:")
        || id == "launcher:settings"
}
pub fn normalize_alias(value: &str) -> Result<String, String> {
    let alias = value.trim().to_lowercase();
    if alias.is_empty()
        || alias.chars().count() > 32
        || alias.chars().any(char::is_whitespace)
        || alias.starts_with(['/', '$'])
    {
        return Err("Use 1–32 characters without spaces or a leading / or $.".into());
    }
    Ok(alias)
}

pub struct LauncherStore {
    path: PathBuf,
    state: Mutex<LauncherSnapshot>,
}
impl LauncherStore {
    pub fn load(dir: PathBuf) -> Self {
        let path = dir.join("launcher.json");
        let loaded = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<LauncherDocument>(&bytes)
                .map_err(|e| e.to_string())
                .and_then(|d| {
                    if d.version != 1 {
                        Err(format!("Unsupported launcher data version {}", d.version))
                    } else if d.records.iter().any(|(id, r)| id != &r.id || !eligible(id)) {
                        Err("Invalid saved command identity".into())
                    } else {
                        Ok(d)
                    }
                }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(LauncherDocument::default()),
            Err(e) => Err(e.to_string()),
        };
        let state = match loaded {
            Ok(document) => LauncherSnapshot {
                document,
                load_error: None,
            },
            Err(error) => LauncherSnapshot {
                document: LauncherDocument::default(),
                load_error: Some(error),
            },
        };
        Self {
            path,
            state: Mutex::new(state),
        }
    }
    pub fn snapshot(&self) -> LauncherSnapshot {
        self.state.lock().clone()
    }

    fn persist(&self, document: &LauncherDocument) -> Result<(), String> {
        use std::io::Write;
        let parent = self
            .path
            .parent()
            .ok_or("Missing launcher data directory")?;
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(&mut temp, document).map_err(|e| e.to_string())?;
        temp.flush().map_err(|e| e.to_string())?;
        temp.as_file().sync_all().map_err(|e| e.to_string())?;
        temp.persist(&self.path).map_err(|e| e.to_string())?;
        Ok(())
    }
    fn update(
        &self,
        change: impl FnOnce(&mut LauncherDocument) -> Result<(), String>,
    ) -> Result<LauncherSnapshot, String> {
        let mut state = self.state.lock();
        if let Some(error) = &state.load_error {
            return Err(format!("Launcher data needs recovery: {error}"));
        }
        let mut next = state.document.clone();
        change(&mut next)?;
        next.records.retain(|id, r| {
            next.favorites.contains(id)
                || next.recents.contains(id)
                || r.alias.is_some()
                || r.shortcut.is_some()
        });
        self.persist(&next)?;
        state.document = next;
        Ok(state.clone())
    }
    pub fn apply(
        &self,
        mutation: LauncherMutation,
        resolved: Option<CommandRecord>,
    ) -> Result<LauncherSnapshot, String> {
        self.update(|doc| {
            if let Some(record) = resolved {
                if !eligible(&record.id) {
                    return Err("This command cannot be customized".into());
                }
                doc.records.entry(record.id.clone()).or_insert(record);
            }
            match mutation {
                LauncherMutation::Favorite { id, enabled } => {
                    if enabled && !doc.records.contains_key(&id) {
                        return Err("Command unavailable".into());
                    }
                    if enabled {
                        if !doc.favorites.contains(&id) {
                            doc.favorites.push(id);
                        }
                    } else {
                        doc.favorites.retain(|x| x != &id);
                    }
                }
                LauncherMutation::Alias { id, alias } => {
                    let alias = alias
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| normalize_alias(&s))
                        .transpose()?;
                    if alias.is_some()
                        && doc
                            .records
                            .iter()
                            .any(|(other, r)| other != &id && r.alias == alias)
                    {
                        return Err("That alias is already assigned to another command".into());
                    }
                    doc.records.get_mut(&id).ok_or("Command unavailable")?.alias = alias;
                }
                LauncherMutation::HistoryEnabled { enabled } => doc.record_history = enabled,
                LauncherMutation::ClearHistory => {
                    doc.recents.clear();
                    for r in doc.records.values_mut() {
                        r.last_used_ms = None;
                    }
                }
                LauncherMutation::ShowDetails { enabled } => doc.show_details = enabled,
                LauncherMutation::RemoveCommand { id } => {
                    if doc.records.get(&id).is_some_and(|r| r.shortcut.is_some()) {
                        return Err(
                            "Clear the command shortcut before removing customization".into()
                        );
                    }
                    doc.records.remove(&id);
                    doc.favorites.retain(|x| x != &id);
                    doc.recents.retain(|x| x != &id);
                }
            }
            Ok(())
        })
    }
    pub fn record_success(&self, record: CommandRecord, now_ms: u64) -> Result<(), String> {
        if !eligible(&record.id) || !self.snapshot().document.record_history {
            return Ok(());
        }
        self.update(|doc| {
            if !doc.record_history {
                return Ok(());
            }
            let id = record.id.clone();
            doc.records.entry(id.clone()).or_insert(record).last_used_ms = Some(now_ms);
            doc.recents.retain(|x| x != &id);
            doc.recents.insert(0, id);
            doc.recents.truncate(20);
            Ok(())
        })
        .map(|_| ())
    }
    pub(crate) fn set_shortcut(
        &self,
        record: CommandRecord,
        shortcut: Option<String>,
    ) -> Result<LauncherSnapshot, String> {
        self.update(|doc| {
            if !eligible(&record.id) {
                return Err("This command cannot have a shortcut".into());
            }
            doc.records
                .entry(record.id.clone())
                .or_insert(record)
                .shortcut = shortcut;
            Ok(())
        })
    }
    pub fn reset(&self) -> Result<LauncherSnapshot, String> {
        let mut state = self.state.lock();
        if self.path.exists() {
            let parent = self.path.parent().ok_or("Missing data directory")?;
            let backup = tempfile::Builder::new()
                .prefix("launcher-recovery-")
                .suffix(".json")
                .tempfile_in(parent)
                .map_err(|e| e.to_string())?;
            std::fs::copy(&self.path, backup.path()).map_err(|e| e.to_string())?;
            backup.keep().map_err(|e| e.to_string())?;
        }
        let document = LauncherDocument::default();
        self.persist(&document)?;
        *state = LauncherSnapshot {
            document,
            load_error: None,
        };
        Ok(state.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn record(id: &str) -> CommandRecord {
        CommandRecord {
            id: id.into(),
            title: id.into(),
            category: "Application".into(),
            ..Default::default()
        }
    }
    #[test]
    fn corrupt_document_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher.json");
        std::fs::write(&path, b"invalid data").unwrap();
        let store = LauncherStore::load(dir.path().into());
        assert!(store.apply(LauncherMutation::ClearHistory, None).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"invalid data");
        store.reset().unwrap();
        assert!(LauncherStore::load(dir.path().into())
            .snapshot()
            .load_error
            .is_none());
    }
    #[test]
    fn aliases_are_unique_after_normalization() {
        let dir = tempfile::tempdir().unwrap();
        let store = LauncherStore::load(dir.path().into());
        store
            .apply(
                LauncherMutation::Alias {
                    id: "app:a".into(),
                    alias: Some(" Work ".into()),
                },
                Some(record("app:a")),
            )
            .unwrap();
        assert!(store
            .apply(
                LauncherMutation::Alias {
                    id: "app:b".into(),
                    alias: Some("WORK".into())
                },
                Some(record("app:b"))
            )
            .is_err());
        for alias in ["/work", "$work", "two words", ""] {
            assert!(normalize_alias(alias).is_err());
        }
        assert!(normalize_alias(&"x".repeat(33)).is_err());
        assert!(normalize_alias(&"x".repeat(32)).is_ok());
        assert_eq!(
            LauncherStore::load(dir.path().into())
                .snapshot()
                .document
                .records["app:a"]
                .alias
                .as_deref(),
            Some("work")
        );
    }
    #[test]
    fn history_is_bounded_and_opt_out_preserves_favorites() {
        let dir = tempfile::tempdir().unwrap();
        let store = LauncherStore::load(dir.path().into());
        store
            .apply(
                LauncherMutation::Favorite {
                    id: "app:0".into(),
                    enabled: true,
                },
                Some(record("app:0")),
            )
            .unwrap();
        for n in 0..21 {
            store
                .record_success(record(&format!("app:{n}")), n)
                .unwrap();
        }
        let d = store.snapshot().document;
        assert_eq!(d.recents.len(), 20);
        assert_eq!(d.recents.first().unwrap(), "app:20");
        assert!(!d.recents.contains(&"app:0".into()));
        store
            .apply(LauncherMutation::HistoryEnabled { enabled: false }, None)
            .unwrap();
        store.record_success(record("app:no"), 100).unwrap();
        assert!(!store.snapshot().document.records.contains_key("app:no"));
        store.apply(LauncherMutation::ClearHistory, None).unwrap();
        let d = LauncherStore::load(dir.path().into()).snapshot().document;
        assert!(d.recents.is_empty());
        assert_eq!(d.favorites, ["app:0"]);
    }
    #[test]
    fn failed_replace_preserves_memory_and_disk() {
        let dir = tempfile::tempdir().unwrap();
        let store = LauncherStore::load(dir.path().into());
        store
            .apply(LauncherMutation::ShowDetails { enabled: true }, None)
            .unwrap();
        let before = store.snapshot().document;
        let original = std::fs::read(dir.path().join("launcher.json")).unwrap();
        std::fs::remove_file(dir.path().join("launcher.json")).unwrap();
        std::fs::create_dir(dir.path().join("launcher.json")).unwrap();
        std::fs::write(dir.path().join("launcher.json/original"), &original).unwrap();
        assert!(store
            .apply(LauncherMutation::ShowDetails { enabled: false }, None)
            .is_err());
        assert_eq!(store.snapshot().document, before);
        assert_eq!(
            std::fs::read(dir.path().join("launcher.json/original")).unwrap(),
            original
        );
    }
    #[test]
    fn concurrent_mutations_survive_reload() {
        let dir = tempfile::tempdir().unwrap();
        let store = std::sync::Arc::new(LauncherStore::load(dir.path().into()));
        std::thread::scope(|s| {
            for id in ["app:a", "app:b"] {
                let store = store.clone();
                s.spawn(move || {
                    store
                        .apply(
                            LauncherMutation::Favorite {
                                id: id.into(),
                                enabled: true,
                            },
                            Some(record(id)),
                        )
                        .unwrap()
                });
            }
        });
        let d = LauncherStore::load(dir.path().into()).snapshot().document;
        assert!(d.favorites.contains(&"app:a".into()) && d.favorites.contains(&"app:b".into()));
    }
    #[test]
    fn unsupported_version_requires_reset() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("launcher.json"), r#"{"version":99}"#).unwrap();
        let store = LauncherStore::load(dir.path().into());
        assert!(store.apply(LauncherMutation::ClearHistory, None).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("launcher.json")).unwrap(),
            r#"{"version":99}"#
        );
    }
}
