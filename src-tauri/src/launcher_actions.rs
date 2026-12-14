use crate::{
    commands::{
        self,
        actions::{run_action, ExecuteActionRequest},
        system_search,
    },
    launcher::LauncherStore,
    state::AppState,
};
use serde::{Deserialize, Serialize};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum LauncherAction {
    Primary,
    Reveal,
    CopyPath,
}
#[derive(Serialize)]
pub struct LauncherActionResponse {
    pub success: bool,
    pub detail: String,
    pub dismiss: bool,
    pub warning: Option<String>,
}
pub async fn execute(
    app: &AppHandle,
    id: &str,
    action: LauncherAction,
) -> Result<LauncherActionResponse, String> {
    let row = system_search::resolve_command(id)?;
    if id == "launcher:settings" && action == LauncherAction::Primary {
        crate::open_settings_window(app).map_err(|e| e.to_string())?;
        let store = app.state::<Arc<LauncherStore>>();
        let warning = store
            .record_success(commands::launcher::record(&row), now())
            .err();
        commands::launcher::changed(app);
        return Ok(LauncherActionResponse {
            success: true,
            detail: "Settings opened".into(),
            dismiss: warning.is_none(),
            warning,
        });
    }
    let app = app.clone();
    let id = id.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let timeout = Duration::from_secs(15);
        let (success, detail) = match action {
            LauncherAction::Primary => {
                let state = app.state::<AppState>();
                let response = run_action(
                    ExecuteActionRequest {
                        action_id: id.clone(),
                    },
                    &state.agent,
                    state.boot_instant,
                    &state.journal_sender,
                )?;
                (response.success, response.detail)
            }
            LauncherAction::CopyPath => {
                let path = path_target(&id)?;
                let result = commands::os_backend().clipboard_write(path, "Copy Path", timeout);
                (
                    result.success,
                    result.error.unwrap_or_else(|| "Path copied".into()),
                )
            }
            LauncherAction::Reveal => {
                let path = path_target(&id)?;
                #[cfg(target_os = "macos")]
                {
                    use std::process::{Command, Stdio};
                    let mut child = Command::new("open")
                        .args(["-R", path])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                        .map_err(|e| e.to_string())?;
                    let start = std::time::Instant::now();
                    loop {
                        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                            break (
                                status.success(),
                                if status.success() {
                                    "Revealed in Finder"
                                } else {
                                    "Finder could not reveal this path"
                                }
                                .into(),
                            );
                        }
                        if start.elapsed() >= timeout {
                            let _ = child.kill();
                            let _ = child.wait();
                            break (false, "Finder reveal timed out".into());
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
                #[cfg(not(target_os = "macos"))]
                {
                    let _ = path;
                    return Err("Reveal in Finder is only available on macOS".into());
                }
            }
        };
        let warning = if success && action == LauncherAction::Primary {
            let warning = app
                .state::<Arc<LauncherStore>>()
                .record_success(commands::launcher::record(&row), now())
                .err();
            commands::launcher::changed(&app);
            warning
        } else {
            None
        };
        Ok(LauncherActionResponse {
            success,
            detail,
            dismiss: success && action == LauncherAction::Primary && warning.is_none(),
            warning,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn path_target(id: &str) -> Result<&str, String> {
    id.strip_prefix("app:")
        .or_else(|| id.strip_prefix("file:"))
        .ok_or_else(|| "This action requires an application or file".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn secondary_actions_require_path_target() {
        for id in ["sys:lock", "terminal:ls", "launcher:settings", "ext:test"] {
            assert!(path_target(id).is_err());
        }
        assert_eq!(path_target("file:/tmp/a b'c").unwrap(), "/tmp/a b'c");
    }
}
