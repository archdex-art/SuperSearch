//! Settings IPC — read and update persisted user settings.

use std::sync::Arc;

use serde::Serialize;
use tauri::{command, AppHandle};

use crate::settings::{Settings, SettingsStore};

/// Return the current persisted settings.
#[command]
pub fn get_settings(store: tauri::State<'_, Arc<SettingsStore>>) -> Settings {
    store.get()
}

/// Persist new settings. If the toggle shortcut changed, re-register the global
/// hotkey atomically so the change takes effect immediately.
///
/// `rev` is a per-window, strictly-increasing counter the frontend bumps on
/// every issued patch (see `SettingsApp.tsx`'s `patchSettings`). The settings
/// UI fires this command on every step of a color-picker drag, so several
/// calls can be in flight at once with no guarantee they *complete* in the
/// order they were *issued* — `SettingsStore::set` uses `rev` to discard a
/// stale, out-of-order write instead of letting it clobber a newer one back
/// onto disk. See its doc comment for the full race.
#[command]
pub fn update_settings(
    settings: Settings,
    rev: u64,
    app: AppHandle,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<(), String> {
    let _ = store;
    use tauri::Manager;
    app.state::<crate::shortcuts::ShortcutRegistry>().save_settings(&app, settings, rev)
}

/// Result of validating a candidate global-shortcut accelerator.
#[derive(Serialize)]
pub struct ShortcutCheck {
    pub ok: bool,
    pub reason: Option<String>,
}

/// Validate reserved combinations before shortcut capture is committed.
/// Full accelerator parsing and collision detection happen in the registry.
#[command]
pub fn validate_shortcut(shortcut: String) -> ShortcutCheck {
    if crate::is_reserved_macos_shortcut(&shortcut) {
        ShortcutCheck {
            ok: false,
            reason: Some(format!(
                "\"{shortcut}\" is reserved by macOS for switching input sources \
                 (System Settings → Keyboard → Keyboard Shortcuts → Input Sources)."
            )),
        }
    } else {
        ShortcutCheck { ok: true, reason: None }
    }
}

