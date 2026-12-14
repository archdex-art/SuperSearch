use crate::launcher_actions::LauncherActionResponse;
#[cfg(target_os = "macos")]
use crate::launcher::LauncherStore;
#[cfg(target_os = "macos")]
use std::{
    io::{Read, Seek, SeekFrom},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::AppHandle;
#[cfg(target_os = "macos")]
use tauri::Manager;

#[cfg(target_os = "macos")]
const SCRIPT: &str = include_str!("calculator.applescript");
#[cfg(target_os = "macos")]
static TRANSFER: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

#[cfg(any(target_os = "macos", test))]
fn validate(expression: &str) -> Result<(), String> {
    if expression.is_empty()
        || expression.len() > 8192
        || !expression
            .bytes()
            .all(|c| c.is_ascii_digit() || b".()+-*/^".contains(&c))
        || !expression.bytes().any(|c| c.is_ascii_digit())
    {
        return Err("Calculator requires a valid arithmetic expression".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
/// Input is a process argument, never interpolated into AppleScript source.
/// Clipboard contents are untouched. The lock also prevents overlapping handoffs.
fn transfer(expression: &str) -> Result<(), String> {
    validate(expression)?;
    let _guard = TRANSFER
        .try_lock()
        .ok_or("Calculator is already receiving an expression")?;
    let mut errors = tempfile::tempfile().map_err(|e| e.to_string())?;
    let mut child = Command::new("osascript")
        .args(["-e", SCRIPT, "--", expression])
        .stdout(Stdio::null())
        .stderr(Stdio::from(errors.try_clone().map_err(|e| e.to_string())?))
        .spawn()
        .map_err(|e| e.to_string())?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if status.success() {
                return Ok(());
            }
            errors.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
            let mut detail = String::new();
            errors
                .take(4096)
                .read_to_string(&mut detail)
                .map_err(|e| e.to_string())?;
            return Err(format!("Could not send the expression to Calculator. Allow SuperSearch in System Settings → Privacy & Security → Accessibility and Automation. {}", detail.trim()));
        }
        if started.elapsed() >= Duration::from_secs(15) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Calculator input timed out; the expression was not confirmed sent".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[tauri::command]
pub async fn open_calculator(
    app: AppHandle,
    expression: String,
) -> Result<LauncherActionResponse, String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, expression);
        Err("Calculator handoff is only available on macOS".into())
    }
    #[cfg(target_os = "macos")]
    {
        let result = tauri::async_runtime::spawn_blocking(move || transfer(&expression))
            .await
            .map_err(|e| e.to_string())?;
        if let Err(error) = result {
            if let Some(window) = app.get_webview_window("main") {
                crate::show_palette(&window);
            }
            return Err(error);
        }
        let row = super::system_search::resolve_command("app:/System/Applications/Calculator.app")?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let warning = app
            .state::<Arc<LauncherStore>>()
            .record_success(super::launcher::record(&row), now)
            .err();
        super::launcher::changed(&app);
        Ok(LauncherActionResponse {
            success: true,
            detail: "Expression sent to Calculator".into(),
            dismiss: warning.is_none(),
            warning,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handoff_rejects_commands_and_control_characters() {
        for input in [
            "",
            "1+1\n",
            "1;quit",
            "\" & do shell script",
            "1=2",
            "1e3",
            "()",
        ] {
            assert!(validate(input).is_err(), "{input:?}");
        }
        assert!(validate(&"1".repeat(8193)).is_err());
        assert!(validate("((1+1)+76)").is_ok());
        assert!(validate("(1*(10^(0-7)))").is_ok());
    }
}
