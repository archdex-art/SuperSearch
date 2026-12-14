//! One owner for native bindings and window-scoped capture sessions.
use crate::{
    launcher::{CommandRecord, LauncherStore},
    settings::{Settings, SettingsStore},
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    str::FromStr,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BindingTarget {
    Summon,
    Command { id: String },
}
impl BindingTarget {
    fn key(&self) -> String {
        match self {
            Self::Summon => "summon".into(),
            Self::Command { id } => id.clone(),
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct BindingStatus {
    pub target: BindingTarget,
    pub shortcut: String,
    pub registered: bool,
    pub error: Option<String>,
}
#[derive(Clone, Serialize)]
pub struct LauncherNotice {
    pub id: String,
    pub message: String,
}
#[derive(Default)]
struct State {
    bindings: BTreeMap<String, BindingStatus>,
    captures: BTreeMap<String, String>,
}
#[derive(Default)]
pub struct ShortcutRegistry {
    state: Mutex<State>,
    pending: Mutex<Option<LauncherNotice>>,
    running: Mutex<HashSet<String>>,
    pressed: Mutex<HashSet<u32>>,
    sequence: AtomicU64,
}
fn parse(value: &str) -> Result<Shortcut, String> {
    if crate::is_reserved_macos_shortcut(value) {
        return Err("This shortcut is reserved for macOS input sources".into());
    }
    let key = Shortcut::from_str(value).map_err(|e| e.to_string())?;
    if key.mods.is_empty() {
        return Err("Include a modifier such as Command, Control, or Option".into());
    }
    Ok(key)
}
impl ShortcutRegistry {
    pub fn status(&self) -> Vec<BindingStatus> {
        self.state.lock().bindings.values().cloned().collect()
    }
    fn publish(&self, app: &AppHandle) {
        let _ = app.emit("supersearch://shortcut-status", self.status());
    }
    fn register(app: &AppHandle, value: &str) -> Result<(), String> {
        let shortcut = parse(value)?;
        app.global_shortcut()
            .on_shortcut(shortcut, |app, shortcut, event| {
                let registry = app.state::<ShortcutRegistry>();
                if event.state != ShortcutState::Pressed {
                    registry.pressed.lock().remove(&shortcut.id());
                    return;
                }
                if !registry.pressed.lock().insert(shortcut.id()) {
                    return;
                }
                let target = {
                    let state = registry.state.lock();
                    if !state.captures.is_empty() {
                        return;
                    }
                    state
                        .bindings
                        .iter()
                        .find(|(key, s)| {
                            **key == s.target.key()
                                && s.registered
                                && parse(&s.shortcut).is_ok_and(|key| key.id() == shortcut.id())
                        })
                        .map(|(_, s)| s.target.clone())
                };
                match target {
                    Some(BindingTarget::Summon) => crate::toggle_palette(app),
                    Some(BindingTarget::Command { id }) => {
                        if !registry.running.lock().insert(id.clone()) {
                            return;
                        }
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let result = crate::launcher_actions::execute(
                                &app,
                                &id,
                                crate::launcher_actions::LauncherAction::Primary,
                            )
                            .await;
                            let registry = app.state::<ShortcutRegistry>();
                            registry.running.lock().remove(&id);
                            let error = match result {
                                Ok(r) if r.success => r.warning,
                                Ok(r) => Some(r.detail),
                                Err(e) => Some(e),
                            };
                            if let Some(message) = error {
                                let notice = LauncherNotice {
                                    id: registry
                                        .sequence
                                        .fetch_add(1, Ordering::Relaxed)
                                        .to_string(),
                                    message,
                                };
                                *registry.pending.lock() = Some(notice.clone());
                                if let Some(window) = app.get_webview_window("main") {
                                    crate::show_palette(&window);
                                }
                                let _ = app.emit("supersearch://launcher-notice", notice);
                            }
                        });
                    }
                    None => {}
                }
            })
            .map_err(|e| e.to_string())
    }
    pub fn initialize(&self, app: &AppHandle) {
        let mut desired = vec![(
            BindingTarget::Summon,
            app.state::<Arc<SettingsStore>>().get().toggle_shortcut,
        )];
        for r in app
            .state::<Arc<LauncherStore>>()
            .snapshot()
            .document
            .records
            .values()
        {
            if let Some(s) = &r.shortcut {
                desired.push((BindingTarget::Command { id: r.id.clone() }, s.clone()));
            }
        }
        let mut state = self.state.lock();
        let mut seen = HashSet::new();
        for (target, shortcut) in desired {
            let error = match parse(&shortcut) {
                Ok(key) if seen.insert(key.id()) => Self::register(app, &shortcut).err(),
                Ok(_) => Some("Shortcut is assigned more than once".into()),
                Err(e) => Some(e),
            };
            state.bindings.insert(
                target.key(),
                BindingStatus {
                    target,
                    shortcut,
                    registered: error.is_none(),
                    error,
                },
            );
        }
    }
    fn replace(
        &self,
        app: &AppHandle,
        target: BindingTarget,
        value: Option<String>,
        persist: impl FnOnce() -> Result<(), String>,
    ) -> Result<Vec<BindingStatus>, String> {
        let mut state = self.state.lock();
        let outcome = replace_binding(
            &mut state,
            target,
            value,
            |s| Self::register(app, s),
            |s| {
                app.global_shortcut()
                    .unregister(parse(s)?)
                    .map_err(|e| e.to_string())
            },
            persist,
        );
        drop(state);
        self.publish(app);
        crate::commands::launcher::changed(app);
        outcome
    }
    pub fn assign(
        &self,
        app: &AppHandle,
        target: BindingTarget,
        shortcut: Option<String>,
    ) -> Result<Vec<BindingStatus>, String> {
        let BindingTarget::Command { id } = &target else {
            return Err("Change the summon shortcut in General settings".into());
        };
        let store = app.state::<Arc<LauncherStore>>();
        let record = match crate::commands::system_search::resolve_command(id) {
            Ok(r) => crate::commands::launcher::record(&r),
            Err(_) if shortcut.is_none() => store
                .snapshot()
                .document
                .records
                .get(id)
                .cloned()
                .unwrap_or(CommandRecord {
                    id: id.clone(),
                    ..Default::default()
                }),
            Err(e) => return Err(e),
        };
        self.replace(app, target, shortcut.clone(), || {
            store.set_shortcut(record, shortcut).map(|_| ())
        })
    }
    pub fn remove_command(&self, app: &AppHandle, id: String) -> Result<(), String> {
        let store = app.state::<Arc<LauncherStore>>();
        self.replace(app, BindingTarget::Command { id: id.clone() }, None, || {
            store
                .apply(
                    crate::launcher::LauncherMutation::RemoveCommand { id },
                    None,
                )
                .map(|_| ())
        })?;
        Ok(())
    }
    pub fn reset_launcher(
        &self,
        app: &AppHandle,
    ) -> Result<crate::launcher::LauncherSnapshot, String> {
        let mut state = self.state.lock();
        let snapshot = app.state::<Arc<LauncherStore>>().reset()?;
        let keys: Vec<_> = state
            .bindings
            .iter()
            .filter(|(_, status)| matches!(status.target, BindingTarget::Command { .. }))
            .map(|(key, _)| key.clone())
            .collect();
        for key in keys {
            if let Some(mut status) = state.bindings.remove(&key) {
                if status.registered {
                    if let Err(error) = parse(&status.shortcut).and_then(|s| {
                        app.global_shortcut()
                            .unregister(s)
                            .map_err(|e| e.to_string())
                    }) {
                        status.error = Some(format!(
                            "Reset saved, but shortcut could not be released: {error}"
                        ));
                        state.bindings.insert(format!("obsolete-{key}"), status);
                    }
                }
            }
        }
        drop(state);
        self.publish(app);
        crate::commands::launcher::changed(app);
        Ok(snapshot)
    }
    pub fn save_settings(
        &self,
        app: &AppHandle,
        settings: Settings,
        rev: u64,
    ) -> Result<(), String> {
        let store = app.state::<Arc<SettingsStore>>();
        // All settings changes share the registry lock, including unchanged bindings.
        self.replace(
            app,
            BindingTarget::Summon,
            Some(settings.toggle_shortcut.clone()),
            || {
                if !store.set(settings, rev)? {
                    return Err(
                        "A newer settings change was already saved; reload and try again".into(),
                    );
                }
                Ok(())
            },
        )?;
        let _ = app.emit("supersearch://settings-changed", store.get());
        Ok(())
    }
    pub fn begin_capture(&self, app: &AppHandle, owner: &str) -> Result<String, String> {
        let mut state = self.state.lock();
        self.pressed.lock().clear();
        let id = self.sequence.fetch_add(1, Ordering::Relaxed).to_string();
        state.captures.insert(id.clone(), owner.into());
        let mut failure = None;
        for status in state.bindings.values_mut() {
            if status.registered {
                match parse(&status.shortcut).and_then(|key| {
                    app.global_shortcut()
                        .unregister(key)
                        .map_err(|e| e.to_string())
                }) {
                    Ok(()) => status.registered = false,
                    Err(e) => {
                        let message = format!("Could not suspend shortcut: {e}");
                        status.error = Some(message.clone());
                        failure = Some(message);
                    }
                }
            }
        }
        drop(state);
        if let Some(error) = failure {
            self.end_capture(app, owner, Some(&id))?;
            return Err(error);
        }
        self.publish(app);
        Ok(id)
    }
    pub fn end_capture(
        &self,
        app: &AppHandle,
        owner: &str,
        id: Option<&str>,
    ) -> Result<Vec<BindingStatus>, String> {
        let mut state = self.state.lock();
        let was_capturing = !state.captures.is_empty();
        state
            .captures
            .retain(|capture, window| !(window == owner && id.is_none_or(|id| id == capture)));
        if was_capturing && state.captures.is_empty() {
            self.pressed.lock().clear();
            for (key, status) in &mut state.bindings {
                if *key == status.target.key() && !status.registered {
                    status.error = Self::register(app, &status.shortcut).err();
                    status.registered = status.error.is_none();
                }
            }
        }
        let result = state.bindings.values().cloned().collect();
        drop(state);
        self.publish(app);
        Ok(result)
    }
}

/// Transaction seam: the OS may fail independently of the durable store.
/// Only canonical target keys participate in dispatch; failed cleanup entries
/// expose actual OS registrations without granting them executable authority.
fn replace_binding(
    state: &mut State,
    target: BindingTarget,
    value: Option<String>,
    mut register: impl FnMut(&str) -> Result<(), String>,
    mut unregister: impl FnMut(&str) -> Result<(), String>,
    persist: impl FnOnce() -> Result<(), String>,
) -> Result<Vec<BindingStatus>, String> {
    let key = target.key();
    let parsed = value.as_deref().map(parse).transpose()?;
    if let Some(candidate) = parsed {
        for (other, status) in &state.bindings {
            if other != &key && parse(&status.shortcut).is_ok_and(|s| s.id() == candidate.id()) {
                return Err("This shortcut is already assigned in SuperSearch".into());
            }
        }
    }
    let old = state.bindings.get(&key).cloned();
    let same = old
        .as_ref()
        .zip(parsed)
        .is_some_and(|(old, new)| parse(&old.shortcut).is_ok_and(|key| key.id() == new.id()));
    let candidate_registered =
        value.is_some() && !(same && old.as_ref().is_some_and(|s| s.registered));
    if candidate_registered {
        register(value.as_deref().unwrap())?;
    }
    if let Err(error) = persist() {
        if candidate_registered {
            let candidate = value.as_deref().unwrap();
            if let Err(rollback) = unregister(candidate) {
                state.bindings.insert(
                    format!("failed-{key}"),
                    BindingStatus {
                        target,
                        shortcut: candidate.into(),
                        registered: true,
                        error: Some(format!("Save failed: {error}; rollback failed: {rollback}")),
                    },
                );
                return Err(format!(
                    "Save failed: {error}; shortcut cleanup failed: {rollback}"
                ));
            }
        }
        return Err(error);
    }
    if let Some(old) = &old {
        if old.registered && !same {
            if let Err(error) = unregister(&old.shortcut) {
                state.bindings.insert(
                    format!("obsolete-{key}"),
                    BindingStatus {
                        target: old.target.clone(),
                        shortcut: old.shortcut.clone(),
                        registered: true,
                        error: Some(format!("Old shortcut could not be released: {error}")),
                    },
                );
            }
        }
    }
    if let Some(shortcut) = value {
        let mut status = BindingStatus {
            target,
            shortcut,
            registered: true,
            error: None,
        };
        if !state.captures.is_empty() {
            match unregister(&status.shortcut) {
                Ok(()) => status.registered = false,
                Err(error) => status.error = Some(format!("Capture suspension failed: {error}")),
            }
        }
        state.bindings.insert(key, status);
    } else {
        state.bindings.remove(&key);
    }
    Ok(state.bindings.values().cloned().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    fn initial() -> State {
        let mut state = State::default();
        state.bindings.insert(
            "summon".into(),
            BindingStatus {
                target: BindingTarget::Summon,
                shortcut: "Alt+Space".into(),
                registered: true,
                error: None,
            },
        );
        state
    }
    #[test]
    fn registration_failure_keeps_old_binding() {
        let mut state = initial();
        assert!(replace_binding(
            &mut state,
            BindingTarget::Summon,
            Some("Super+Shift+K".into()),
            |_| Err("in use".into()),
            |_| panic!("old binding must stay"),
            || panic!("must not persist")
        )
        .is_err());
        assert_eq!(state.bindings["summon"].shortcut, "Alt+Space");
        assert!(state.bindings["summon"].registered);
    }
    #[test]
    fn persistence_failure_rolls_back_candidate() {
        let mut state = initial();
        let os = RefCell::new(HashSet::from(["Alt+Space".to_string()]));
        assert!(replace_binding(
            &mut state,
            BindingTarget::Summon,
            Some("Super+Shift+K".into()),
            |s| {
                os.borrow_mut().insert(s.into());
                Ok(())
            },
            |s| {
                os.borrow_mut().remove(s);
                Ok(())
            },
            || Err("disk full".into())
        )
        .is_err());
        assert_eq!(*os.borrow(), HashSet::from(["Alt+Space".to_string()]));
        assert_eq!(state.bindings["summon"].shortcut, "Alt+Space");
    }
    #[test]
    fn rollback_failure_reports_actual_status_without_dispatch_authority() {
        let mut state = initial();
        assert!(replace_binding(
            &mut state,
            BindingTarget::Summon,
            Some("Super+Shift+K".into()),
            |_| Ok(()),
            |_| Err("OS failure".into()),
            || Err("disk full".into())
        )
        .is_err());
        assert!(state.bindings["failed-summon"].registered);
        assert!(state.bindings["failed-summon"].error.is_some());
        assert_eq!(
            state
                .bindings
                .iter()
                .filter(|(key, value)| **key == value.target.key() && value.registered)
                .count(),
            1
        );
        assert_eq!(state.bindings["summon"].shortcut, "Alt+Space");
    }
    #[test]
    fn canonical_collision_rejected() {
        let mut state = initial();
        assert!(replace_binding(
            &mut state,
            BindingTarget::Command {
                id: "sys:lock".into()
            },
            Some("Option+Space".into()),
            |_| panic!("collision must not register"),
            |_| Ok(()),
            || Ok(())
        )
        .is_err());
    }
    #[test]
    fn unchanged_binding_does_not_reregister() {
        let mut state = initial();
        replace_binding(
            &mut state,
            BindingTarget::Summon,
            Some("Alt+Space".into()),
            |_| panic!("already registered"),
            |_| panic!("must remain registered"),
            || Ok(()),
        )
        .unwrap();
        assert!(state.bindings["summon"].registered);
    }
    #[test]
    fn capture_suspends_replacement_until_resume() {
        let mut state = initial();
        state.bindings.get_mut("summon").unwrap().registered = false;
        state.captures.insert("capture".into(), "settings".into());
        let os = RefCell::new(HashSet::<String>::new());
        replace_binding(
            &mut state,
            BindingTarget::Summon,
            Some("Super+Shift+K".into()),
            |s| {
                os.borrow_mut().insert(s.into());
                Ok(())
            },
            |s| {
                os.borrow_mut().remove(s);
                Ok(())
            },
            || Ok(()),
        )
        .unwrap();
        assert!(os.borrow().is_empty());
        assert!(!state.bindings["summon"].registered);
        assert_eq!(state.bindings["summon"].shortcut, "Super+Shift+K");
    }
}
#[tauri::command]
pub fn get_shortcut_status(registry: tauri::State<'_, ShortcutRegistry>) -> Vec<BindingStatus> {
    registry.status()
}
#[tauri::command]
pub fn set_command_shortcut(
    app: AppHandle,
    id: String,
    shortcut: Option<String>,
    registry: tauri::State<'_, ShortcutRegistry>,
) -> Result<Vec<BindingStatus>, String> {
    registry.assign(&app, BindingTarget::Command { id }, shortcut)
}
#[tauri::command]
pub fn begin_shortcut_capture(
    window: tauri::Window,
    registry: tauri::State<'_, ShortcutRegistry>,
) -> Result<String, String> {
    registry.begin_capture(window.app_handle(), window.label())
}
#[tauri::command]
pub fn end_shortcut_capture(
    window: tauri::Window,
    capture_id: String,
    registry: tauri::State<'_, ShortcutRegistry>,
) -> Result<Vec<BindingStatus>, String> {
    registry.end_capture(window.app_handle(), window.label(), Some(&capture_id))
}
#[tauri::command]
pub fn get_launcher_notice(registry: tauri::State<'_, ShortcutRegistry>) -> Option<LauncherNotice> {
    registry.pending.lock().clone()
}
#[tauri::command]
pub fn acknowledge_launcher_notice(
    notice_id: String,
    registry: tauri::State<'_, ShortcutRegistry>,
) {
    let mut pending = registry.pending.lock();
    if pending.as_ref().is_some_and(|n| n.id == notice_id) {
        *pending = None;
    }
}
