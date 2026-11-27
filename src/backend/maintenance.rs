use std::process::Stdio;
use std::sync::Arc;

use chrono::{Duration as ChronoDuration, SecondsFormat, Utc};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE};
use winreg::RegKey;

use crate::backend::installer::DismError;
use crate::backend::{installer, system, TaskCancelToken, CREATE_NO_WINDOW};
use crate::i18n::{Language, StatusMessage};
use crate::logger;

const WU_UX_SETTINGS_KEY: &str = r"SOFTWARE\Microsoft\WindowsUpdate\UX\Settings";
const PAUSE_VALUE_NAMES: &[&str] = &[
    "PauseUpdatesStartTime",
    "PauseUpdatesExpiryTime",
    "PauseFeatureUpdatesStartTime",
    "PauseFeatureUpdatesEndTime",
    "PauseQualityUpdatesStartTime",
    "PauseQualityUpdatesEndTime",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaintenanceTask {
    ResetWuCache,
    DismRestoreHealth,
    SfcScan,
    WinSxSCleanup,
}

#[derive(Debug, Clone)]
pub enum MaintenanceError {
    Cancelled,
    Failed(StatusMessage),
}

impl MaintenanceError {
    pub fn into_status_message(self) -> StatusMessage {
        match self {
            Self::Cancelled => StatusMessage::OperationCancelled,
            Self::Failed(msg) => msg,
        }
    }

    pub fn into_english_string(self) -> String {
        self.into_status_message().format(Language::En)
    }
}

/// Stateful decoder for Windows `sfc.exe` stdout, which emits UTF-16LE text (often without BOM,
/// sometimes split across odd-byte read boundaries) and overwrites progress lines using `\r`.
pub struct SfcStreamDecoder {
    is_utf16_le: Option<bool>,
    bom_checked: bool,
    pending_byte: Option<u8>,
    line_buf: String,
    lines: Vec<String>,
}

impl SfcStreamDecoder {
    pub fn new() -> Self {
        Self {
            is_utf16_le: None,
            bom_checked: false,
            pending_byte: None,
            line_buf: String::new(),
            lines: Vec::new(),
        }
    }

    /// Feeds a raw byte slice from `sfc.exe` stdout and returns the latest parsed progress fraction
    /// (from completed `\r`/`\n` segments or the live unflushed buffer), if any.
    pub fn push_bytes(&mut self, bytes: &[u8]) -> Option<f32> {
        if bytes.is_empty() {
            return None;
        }

        let mut slice = bytes;
        if !self.bom_checked {
            self.bom_checked = true;
            if slice.len() >= 2 && slice[0] == 0xFF && slice[1] == 0xFE {
                self.is_utf16_le = Some(true);
                slice = &slice[2..];
            }
        }

        if self.is_utf16_le.is_none() {
            if slice.len() >= 2 {
                // Detect UTF-16LE when odd-indexed bytes are NUL (ASCII) or 0x04 (Cyrillic).
                let looks_utf16 = slice
                    .iter()
                    .skip(1)
                    .step_by(2)
                    .any(|&b| b == 0 || b == 0x04)
                    || slice.contains(&0);
                self.is_utf16_le = Some(looks_utf16);
            } else if slice[0] == 0 {
                self.is_utf16_le = Some(true);
            } else {
                // Wait for at least 2 bytes if ambiguous? No, buffer single first byte via pending_byte?
                // Wait: if first chunk is 1 byte and second chunk is NUL, buffering lets us detect cleanly!
                self.pending_byte = Some(slice[0]);
                return None;
            }
        }

        let decoded = if self.is_utf16_le == Some(true) {
            let mut combined = Vec::with_capacity(slice.len() + 1);
            if let Some(prev) = self.pending_byte.take() {
                combined.push(prev);
            }
            combined.extend_from_slice(slice);

            let rem = combined.len() % 2;
            let pairs_end = combined.len() - rem;
            if rem == 1 {
                self.pending_byte = Some(combined[pairs_end]);
            }

            let mut units = Vec::with_capacity(pairs_end / 2);
            for pair in combined[..pairs_end].as_chunks::<2>().0 {
                let u = u16::from_le_bytes(*pair);
                if u != 0 && u != 0xFEFF {
                    units.push(u);
                }
            }
            String::from_utf16_lossy(&units)
        } else {
            let mut combined = Vec::with_capacity(slice.len() + 1);
            if let Some(prev) = self.pending_byte.take() {
                combined.push(prev);
            }
            combined.extend_from_slice(slice);
            String::from_utf8_lossy(&combined).into_owned()
        };

        let mut latest_frac: Option<f32> = None;
        for ch in decoded.chars() {
            if ch == '\r' || ch == '\n' {
                let trimmed = self.line_buf.trim().to_string();
                self.line_buf.clear();
                if !trimmed.is_empty() {
                    if let Some(frac) = parse_sfc_percentage(&trimmed) {
                        latest_frac = Some(frac);
                    }
                    self.lines.push(trimmed);
                }
            } else if self.line_buf.len() < 2048 {
                self.line_buf.push(ch);
            }
        }

        // Also check the live unflushed line buffer so percentages emitted without a trailing `\r`
        // update immediately in real time.
        if !self.line_buf.is_empty() {
            if let Some(frac) = parse_sfc_percentage(&self.line_buf) {
                latest_frac = Some(frac);
            }
        }

        latest_frac
    }

    pub fn finish(&mut self) -> Vec<String> {
        if let Some(leftover) = self.pending_byte.take() {
            if leftover != 0 && self.is_utf16_le != Some(true) {
                self.line_buf.push(leftover as char);
            }
        }
        let trimmed = self.line_buf.trim().to_string();
        self.line_buf.clear();
        if !trimmed.is_empty() {
            self.lines.push(trimmed);
        }
        std::mem::take(&mut self.lines)
    }
}

pub fn decode_sfc_bytes(bytes: &[u8]) -> String {
    let mut dec = SfcStreamDecoder::new();
    let _ = dec.push_bytes(bytes);
    dec.finish().join("\n")
}

pub fn parse_sfc_percentage(text: &str) -> Option<f32> {
    installer::parse_dism_percentage(text)
}

pub async fn reset_windows_update_cache<F>(
    cancel: &Arc<TaskCancelToken>,
    mut on_progress: F,
) -> Result<StatusMessage, MaintenanceError>
where
    F: FnMut(Option<f32>, StatusMessage) + Send,
{
    let _sleep_guard = system::SleepGuard::acquire();
    on_progress(Some(0.1), StatusMessage::MaintStoppingServices);

    let stop_script = r#"
$ErrorActionPreference = 'Continue'
foreach ($svc in @('wuauserv', 'bits', 'cryptsvc', 'msiserver')) {
    Stop-Service -Name $svc -Force -ErrorAction SilentlyContinue
}
"#;
    let cancel_c = Arc::clone(cancel);
    let _ = tokio::task::spawn_blocking(move || {
        system::run_powershell_script_file_cancellable(stop_script, Some(&cancel_c))
    })
    .await;

    if cancel.is_cancelled() {
        restart_wu_services_quiet().await;
        return Err(MaintenanceError::Cancelled);
    }

    on_progress(Some(0.45), StatusMessage::MaintClearingCache);

    let clear_script = r#"
$ErrorActionPreference = 'Continue'
$stamp = Get-Date -Format 'yyyyMMdd_HHmmss'
$sd = Join-Path $env:SystemRoot 'SoftwareDistribution'
$cat = Join-Path $env:SystemRoot 'System32\catroot2'
if (Test-Path $sd) {
    try {
        Rename-Item -Path $sd -NewName "SoftwareDistribution.bak.$stamp" -Force -ErrorAction Stop
    } catch {
        Remove-Item -Path "$sd\*" -Recurse -Force -ErrorAction SilentlyContinue
    }
}
if (Test-Path $cat) {
    try {
        Rename-Item -Path $cat -NewName "catroot2.bak.$stamp" -Force -ErrorAction Stop
    } catch {
        Remove-Item -Path "$cat\*" -Recurse -Force -ErrorAction SilentlyContinue
    }
}
"#;
    let cancel_c = Arc::clone(cancel);
    let clear_res = tokio::task::spawn_blocking(move || {
        system::run_powershell_script_file_cancellable(clear_script, Some(&cancel_c))
    })
    .await
    .map_err(|err| {
        MaintenanceError::Failed(StatusMessage::Raw(format!("Cache reset task panicked: {err}")))
    })?;

    if cancel.is_cancelled() {
        restart_wu_services_quiet().await;
        return Err(MaintenanceError::Cancelled);
    }

    let clear_out = clear_res.map_err(|e| MaintenanceError::Failed(StatusMessage::Raw(e)))?;

    on_progress(Some(0.8), StatusMessage::MaintRestartingServices);
    restart_wu_services_quiet().await;

    if cancel.is_cancelled() {
        return Err(MaintenanceError::Cancelled);
    }

    on_progress(Some(1.0), StatusMessage::MaintResetWuComplete);
    if clear_out.exit_code != 0 && !clear_out.stderr.is_empty() {
        logger::warn(&format!("Reset WU cache warning: {}", clear_out.stderr));
    } else {
        logger::info("Windows Update cache reset completed.");
    }

    Ok(StatusMessage::MaintResetWuComplete)
}

async fn restart_wu_services_quiet() {
    let start_script = r#"
$ErrorActionPreference = 'Continue'
foreach ($svc in @('cryptsvc', 'bits', 'wuauserv', 'msiserver')) {
    Start-Service -Name $svc -ErrorAction SilentlyContinue
}
"#;
    let _ = tokio::task::spawn_blocking(move || system::run_powershell_script_file(start_script))
        .await;
}

pub async fn run_dism_restore_health<F>(
    cancel: &Arc<TaskCancelToken>,
    on_progress: F,
) -> Result<StatusMessage, MaintenanceError>
where
    F: FnMut(Option<f32>, StatusMessage) + Send,
{
    let _sleep_guard = system::SleepGuard::acquire();
    let args = vec![
        "/Online".to_string(),
        "/Cleanup-Image".to_string(),
        "/RestoreHealth".to_string(),
    ];
    let res = installer::run_dism_with_progress(
        &args,
        StatusMessage::MaintRunningDismRestoreHealth,
        Some(cancel),
        on_progress,
    )
    .await
    .map_err(|e| match e {
        DismError::Cancelled => MaintenanceError::Cancelled,
        DismError::Failed(msg) => MaintenanceError::Failed(msg),
    })?;

    if res.exit_code == 0 {
        Ok(StatusMessage::MaintDismRestoreHealthComplete)
    } else {
        let hex = format!("0x{:08X}", res.exit_code as u32);
        logger::error(&format!(
            "DISM /RestoreHealth failed (code={} / {hex}):\n{}",
            res.exit_code, res.full_output
        ));
        Err(MaintenanceError::Failed(
            StatusMessage::MaintDismRestoreHealthFailed {
                code: res.exit_code,
                hex,
                detail: res.output_tail,
            },
        ))
    }
}

pub async fn run_winsxs_cleanup<F>(
    cancel: &Arc<TaskCancelToken>,
    on_progress: F,
) -> Result<StatusMessage, MaintenanceError>
where
    F: FnMut(Option<f32>, StatusMessage) + Send,
{
    let _sleep_guard = system::SleepGuard::acquire();
    let args = vec![
        "/Online".to_string(),
        "/Cleanup-Image".to_string(),
        "/StartComponentCleanup".to_string(),
    ];
    let res = installer::run_dism_with_progress(
        &args,
        StatusMessage::MaintRunningWinSxSCleanup,
        Some(cancel),
        on_progress,
    )
    .await
    .map_err(|e| match e {
        DismError::Cancelled => MaintenanceError::Cancelled,
        DismError::Failed(msg) => MaintenanceError::Failed(msg),
    })?;

    if res.exit_code == 0 {
        Ok(StatusMessage::MaintWinSxSCleanupComplete)
    } else {
        let hex = format!("0x{:08X}", res.exit_code as u32);
        logger::error(&format!(
            "WinSxS cleanup failed (code={} / {hex}):\n{}",
            res.exit_code, res.full_output
        ));
        Err(MaintenanceError::Failed(
            StatusMessage::MaintWinSxSCleanupFailed {
                code: res.exit_code,
                hex,
                detail: res.output_tail,
            },
        ))
    }
}

pub async fn run_sfc_scan<F>(
    cancel: &Arc<TaskCancelToken>,
    mut on_progress: F,
) -> Result<StatusMessage, MaintenanceError>
where
    F: FnMut(Option<f32>, StatusMessage) + Send,
{
    if cancel.is_cancelled() {
        return Err(MaintenanceError::Cancelled);
    }

    let _sleep_guard = system::SleepGuard::acquire();
    on_progress(Some(0.0), StatusMessage::MaintRunningSfc);

    let mut cmd = Command::new("sfc.exe");
    cmd.arg("/scannow");
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|err| {
        MaintenanceError::Failed(StatusMessage::Raw(format!("Failed to spawn sfc.exe: {err}")))
    })?;

    cancel.register_pid(child.id());

    let err_fut = child.stderr.take().map(|mut err_stream| {
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = err_stream.read_to_end(&mut buf).await;
            decode_sfc_bytes(&buf)
        })
    });

    let mut decoder = SfcStreamDecoder::new();
    let mut last_reported: Option<f32> = Some(0.0);

    if let Some(mut out_stream) = child.stdout.take() {
        let mut chunk = [0u8; 512];
        loop {
            let read_res = tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    let pid = child.id();
                    let _ = child.kill().await;
                    if let Some(p) = pid {
                        system::kill_process_tree(p);
                    }
                    let _ = child.wait().await;
                    cancel.clear_pid();
                    return Err(MaintenanceError::Cancelled);
                }
                res = out_stream.read(&mut chunk) => res,
            };

            match read_res {
                Ok(0) => break,
                Ok(n) => {
                    if let Some(frac) = decoder.push_bytes(&chunk[..n]) {
                        let capped = frac.clamp(0.0, 0.99);
                        let changed = last_reported
                            .map(|prev| (capped - prev).abs() >= 0.002)
                            .unwrap_or(true);
                        if changed {
                            last_reported = Some(capped);
                            on_progress(Some(capped), StatusMessage::MaintRunningSfc);
                        }
                    }
                }
                Err(_) => break,
            }
        }
    }

    let status = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            let pid = child.id();
            let _ = child.kill().await;
            if let Some(p) = pid {
                system::kill_process_tree(p);
            }
            let _ = child.wait().await;
            cancel.clear_pid();
            return Err(MaintenanceError::Cancelled);
        }
        res = child.wait() => {
            cancel.clear_pid();
            res.map_err(|err| MaintenanceError::Failed(StatusMessage::Raw(format!("Failed waiting for sfc.exe: {err}"))))?
        }
    };

    let stderr_text = if let Some(fut) = err_fut {
        fut.await.unwrap_or_default()
    } else {
        String::new()
    };

    let lines = decoder.finish();
    let last_line = lines
        .iter()
        .rfind(|l| !l.is_empty())
        .cloned()
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| stderr_text.trim().to_string());

    if status.success() {
        on_progress(Some(1.0), StatusMessage::MaintRunningSfc);
        logger::info(&format!("sfc /scannow finished: {last_line}"));
        Ok(StatusMessage::MaintSfcComplete { detail: last_line })
    } else {
        Err(MaintenanceError::Failed(StatusMessage::MaintSfcFailed {
            code: status.code().unwrap_or(-1),
            detail: last_line,
        }))
    }
}

pub fn read_wu_pause_expiry() -> Option<String> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let key = hklm
        .open_subkey_with_flags(WU_UX_SETTINGS_KEY, KEY_READ)
        .ok()?;
    let expiry_str: String = key.get_value("PauseUpdatesExpiryTime").ok()?;
    let parsed = chrono::DateTime::parse_from_rfc3339(expiry_str.trim()).ok()?;
    if parsed.with_timezone(&Utc) > Utc::now() {
        Some(parsed.format("%Y-%m-%d %H:%M UTC").to_string())
    } else {
        None
    }
}

pub fn pause_windows_update(weeks: u8) -> Result<String, String> {
    let clamped_weeks = weeks.clamp(1, 5) as i64;
    let now = Utc::now();
    let expiry = now + ChronoDuration::weeks(clamped_weeks);
    let start_iso = now.to_rfc3339_opts(SecondsFormat::Secs, true);
    let end_iso = expiry.to_rfc3339_opts(SecondsFormat::Secs, true);

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let (key, _) = hklm
        .create_subkey_with_flags(WU_UX_SETTINGS_KEY, KEY_WRITE)
        .map_err(|err| format!("Failed to open Windows Update UX registry key: {err}"))?;

    key.set_value("PauseUpdatesStartTime", &start_iso)
        .and_then(|_| key.set_value("PauseUpdatesExpiryTime", &end_iso))
        .and_then(|_| key.set_value("PauseFeatureUpdatesStartTime", &start_iso))
        .and_then(|_| key.set_value("PauseFeatureUpdatesEndTime", &end_iso))
        .and_then(|_| key.set_value("PauseQualityUpdatesStartTime", &start_iso))
        .and_then(|_| key.set_value("PauseQualityUpdatesEndTime", &end_iso))
        .map_err(|err| format!("Failed writing Windows Update pause timestamps: {err}"))?;

    let display = expiry.format("%Y-%m-%d %H:%M UTC").to_string();
    logger::info(&format!(
        "Paused standard Windows automatic updates for {clamped_weeks} week(s) until {display}."
    ));
    Ok(display)
}

pub fn resume_windows_update() -> Result<(), String> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(key) = hklm.open_subkey_with_flags(WU_UX_SETTINGS_KEY, KEY_WRITE) else {
        return Ok(());
    };

    for name in PAUSE_VALUE_NAMES {
        let _ = key.delete_value(name);
    }
    logger::info("Resumed standard Windows automatic updates (cleared pause timestamps).");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_sfc_bytes_handles_utf16le_and_utf8() {
        let utf16: Vec<u8> = "Verification 45% complete."
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let decoded = decode_sfc_bytes(&utf16);
        assert!(decoded.contains("45%"));
        assert!((parse_sfc_percentage(&decoded).unwrap() - 0.45).abs() < 0.001);
        assert_eq!(decode_sfc_bytes(b"Verification 100% complete."), "Verification 100% complete.");
    }

    #[test]
    fn sfc_stream_decoder_handles_bom_odd_chunks_and_cr_updates() {
        let mut raw = vec![0xFF, 0xFE];
        let payload: Vec<u8> = "Проверка 37% завершена.\rПроверка 38% завершена.\rVerification 100% complete."
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        raw.extend_from_slice(&payload);

        let mut dec = SfcStreamDecoder::new();
        let mut updates = Vec::new();
        // Feed odd-sized chunks (e.g., 5 bytes at a time) to verify split UTF-16LE pairs never desync.
        for chunk in raw.chunks(5) {
            if let Some(f) = dec.push_bytes(chunk) {
                updates.push(f);
            }
        }
        let lines = dec.finish();
        assert!(!updates.is_empty());
        assert!((updates.last().copied().unwrap() - 1.0).abs() < 0.001);
        assert!(lines.iter().any(|l| l.contains("37%")));
        assert!(lines.iter().any(|l| l.contains("38%")));
        assert!(lines.iter().any(|l| l.contains("100%")));
    }

    #[test]
    fn sfc_stream_decoder_parses_percentage_even_when_split_across_chunks() {
        let payload: Vec<u8> = "Verification 63% complete.\r"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let mut dec = SfcStreamDecoder::new();
        let mut last = None;
        for chunk in payload.chunks(3) {
            if let Some(f) = dec.push_bytes(chunk) {
                last = Some(f);
            }
        }
        assert!((last.unwrap() - 0.63).abs() < 0.001);
    }
}
