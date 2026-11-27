use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;

use tauri_winrt_notification::{Duration as ToastDuration, Toast};
use winreg::enums::{HKEY_CURRENT_USER, KEY_WRITE};
use winreg::RegKey;

use crate::backend::{system, CREATE_NO_WINDOW};
use crate::config::CheckInterval;
use crate::i18n::StatusMessage;
use crate::logger;

pub const TASK_NAME: &str = "FastWU_BackgroundCheck";
const APP_USER_MODEL_ID: &str = "FastWU.App";

pub fn interval_duration(interval: CheckInterval) -> Duration {
    match interval {
        CheckInterval::Hours12 => Duration::from_secs(12 * 3600),
        CheckInterval::Hours24 => Duration::from_secs(24 * 3600),
        CheckInterval::Weekly => Duration::from_secs(7 * 24 * 3600),
    }
}

/// Registers or removes the Windows Task Scheduler logon task (`FastWU_BackgroundCheck`)
/// invoking `FastWU.exe --background` with Highest Privileges (`RL HIGHEST`).
pub fn sync_background_task(enabled: bool) -> Result<StatusMessage, String> {
    if enabled {
        let exe_path = std::env::current_exe()
            .map_err(|err| format!("Failed resolving FastWU.exe path: {err}"))?;
        let task_run = format!("\"{}\" --background", exe_path.display());

        let output = Command::new("schtasks.exe")
            .args([
                "/Create",
                "/TN",
                TASK_NAME,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/TR",
                &task_run,
                "/F",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|err| format!("Failed to spawn schtasks.exe: {err}"))?;

        if output.status.success() {
            logger::info("Registered Task Scheduler task FastWU_BackgroundCheck (--background).");
            Ok(StatusMessage::BgScheduleEnabled)
        } else {
            let stderr = system::decode_oem_bytes(&output.stderr).trim().to_string();
            let stdout = system::decode_oem_bytes(&output.stdout).trim().to_string();
            Err(format!(
                "Failed to register scheduled task: {} {}",
                stdout, stderr
            ))
        }
    } else {
        let output = Command::new("schtasks.exe")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|err| format!("Failed to spawn schtasks.exe: {err}"))?;

        if output.status.success() {
            logger::info("Removed Task Scheduler task FastWU_BackgroundCheck.");
        } else {
            logger::info("Background check disabled (no active scheduled task or already removed).");
        }
        Ok(StatusMessage::BgScheduleDisabled)
    }
}

fn ensure_aumid_registered() {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let path = format!(r"Software\Classes\AppUserModelId\{APP_USER_MODEL_ID}");
    if let Ok((key, _)) = hkcu.create_subkey_with_flags(&path, KEY_WRITE) {
        let _ = key.set_value("DisplayName", &"FastWU");
    }
}

/// Sends a native Windows Toast notification without blocking or panicking on failure.
pub fn send_toast_notification(title: &str, body: &str) {
    ensure_aumid_registered();

    let primary = Toast::new(APP_USER_MODEL_ID)
        .title(title)
        .text1(body)
        .duration(ToastDuration::Short)
        .show();

    if primary.is_err() {
        if let Err(err) = Toast::new(Toast::POWERSHELL_APP_ID)
            .title(title)
            .text1(body)
            .duration(ToastDuration::Short)
            .show()
        {
            logger::warn(&format!("Failed to display Windows Toast notification: {err}"));
        }
    }
}
