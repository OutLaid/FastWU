use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use chrono::{DateTime, Datelike};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
};
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

use crate::backend::{catalog, OsMetadata, TaskCancelToken, CREATE_NO_WINDOW};
use crate::config::{AppConfig, Language};
use crate::i18n::{self, StatusMessage};
use crate::logger;

pub const CP_OEMCP: u32 = 1;
#[cfg_attr(not(test), allow(dead_code))]
pub const CP_IBM866: u32 = 866;

#[cfg(test)]
#[link(name = "kernel32")]
extern "system" {
    fn GetOEMCP() -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn MultiByteToWideChar(
        code_page: u32,
        flags: u32,
        multi_byte_str: *const u8,
        multi_byte_len: i32,
        wide_char_str: *mut u16,
        wide_char_len: i32,
    ) -> i32;
}

#[cfg(test)]
pub fn get_oem_codepage() -> u32 {
    // SAFETY: `GetOEMCP` is a stateless Win32 query taking no pointers.
    unsafe { GetOEMCP() }
}

/// Decodes a byte slice encoded in the specified Windows code page (`CP_OEMCP`, `CP_IBM866`, etc.)
/// into UTF-8 `String` via Win32 `MultiByteToWideChar`.
pub fn decode_multibyte_codepage(code_page: u32, bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let Ok(input_len) = i32::try_from(bytes.len()) else {
        return String::from_utf8_lossy(bytes).into_owned();
    };

    // SAFETY: First call queries required UTF-16 code-unit length with `wide_char_len == 0`.
    let needed = unsafe {
        MultiByteToWideChar(
            code_page,
            0,
            bytes.as_ptr(),
            input_len,
            std::ptr::null_mut(),
            0,
        )
    };
    if needed <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }

    let mut wide = vec![0u16; needed as usize];
    // SAFETY: `wide` is allocated to exact length `needed` returned by the first call.
    let written = unsafe {
        MultiByteToWideChar(
            code_page,
            0,
            bytes.as_ptr(),
            input_len,
            wide.as_mut_ptr(),
            needed,
        )
    };
    if written <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    wide.truncate(written as usize);
    wide.retain(|&u| u != 0);
    String::from_utf16_lossy(&wide)
}

/// Decodes raw bytes emitted by Windows console tools (`dism.exe`, `shutdown.exe`, `schtasks.exe`),
/// supporting UTF-16LE, UTF-8 BOM, and the active Windows OEM codepage (`CP_OEMCP`, e.g. CP866 Russian).
/// Note: Must NOT attempt heuristic UTF-8 before `CP_OEMCP` because CP866 sequences like `"раз"`
/// (`[0xE0, 0xA0, 0xA7]`) are valid 3-byte UTF-8 sequences for unrelated scripts.
pub fn decode_oem_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }

    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16le_slice(&bytes[2..]);
    }

    if bytes.len() >= 2 {
        let odd_utf16 = bytes
            .iter()
            .skip(1)
            .step_by(2)
            .any(|&b| b == 0x00 || b == 0x04);
        if odd_utf16 && bytes.contains(&0) {
            return decode_utf16le_slice(bytes);
        }
    }

    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }

    decode_multibyte_codepage(CP_OEMCP, bytes)
}

fn decode_utf16le_slice(bytes: &[u8]) -> String {
    let pairs_end = bytes.len() - (bytes.len() % 2);
    let mut units = Vec::with_capacity(pairs_end / 2);
    for pair in bytes[..pairs_end].as_chunks::<2>().0 {
        let u = u16::from_le_bytes(*pair);
        if u != 0 && u != 0xFEFF {
            units.push(u);
        }
    }
    String::from_utf16_lossy(&units)
}

#[allow(dead_code)]
pub const MIN_SYSTEM_BYTES_PACKAGE: u64 = 5 * 1024 * 1024 * 1024;
#[allow(dead_code)]
pub const MIN_SYSTEM_BYTES_ISO: u64 = 25 * 1024 * 1024 * 1024;
#[allow(dead_code)]
pub const METERED_WARN_THRESHOLD_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct CommandOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[allow(dead_code)]
pub fn escape_ps_single_quoted(value: &str) -> String {
    value.replace('\'', "''")
}

/// Runs a plain-text UTF-8 PowerShell script cleanly with `CREATE_NO_WINDOW` (`0x08000000`).
/// Never passes `-EncodedCommand` / Base64 to avoid antivirus heuristic false positives.
pub fn run_powershell_utf8(script: &str) -> Result<CommandOutput, String> {
    let full_script = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
         $OutputEncoding = [System.Text.Encoding]::UTF8; \
         {script}"
    );

    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &full_script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|err| format!("Failed to spawn powershell.exe: {err}"))?;

    Ok(CommandOutput {
        exit_code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).trim().to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
    })
}

static PS_SCRIPT_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempFileGuard {
    path: PathBuf,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Terminates a child process and its entire descendant tree quietly using `taskkill.exe`.
pub fn kill_process_tree(pid: u32) {
    if pid == 0 {
        return;
    }
    let pid_str = pid.to_string();
    let _ = Command::new("taskkill.exe")
        .args(["/PID", &pid_str, "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Runs a multi-line plain-text PowerShell script via a temporary UTF-8 (with BOM) `.ps1` file
/// spawned with `CREATE_NO_WINDOW` (`0x08000000`). Never uses `-EncodedCommand`.
pub fn run_powershell_script_file(script: &str) -> Result<CommandOutput, String> {
    run_powershell_script_file_cancellable(script, None)
}

/// Runs a multi-line plain-text PowerShell script with optional cancellation support via `TaskCancelToken`.
pub fn run_powershell_script_file_cancellable(
    script: &str,
    cancel: Option<&TaskCancelToken>,
) -> Result<CommandOutput, String> {
    if cancel.is_some_and(TaskCancelToken::is_cancelled) {
        return Err("Operation cancelled.".to_string());
    }

    let seq = PS_SCRIPT_SEQ.fetch_add(1, Ordering::Relaxed);
    let script_path =
        std::env::temp_dir().join(format!("fastwu_ps_{}_{seq}.ps1", std::process::id()));

    let mut content = String::with_capacity(script.len() + 128);
    content.push('\u{FEFF}');
    content.push_str(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\r\n\
         $OutputEncoding = [System.Text.Encoding]::UTF8\r\n",
    );
    content.push_str(script);
    content.push_str("\r\n");

    std::fs::write(&script_path, content.as_bytes()).map_err(|err| {
        format!(
            "Failed to write temporary PowerShell script '{}': {err}",
            script_path.display()
        )
    })?;
    let _guard = TempFileGuard {
        path: script_path.clone(),
    };

    let path_str = script_path.to_string_lossy().into_owned();
    let mut child = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &path_str,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("Failed to spawn powershell.exe: {err}"))?;

    if let Some(tok) = cancel {
        tok.register_pid(Some(child.id()));
    }

    let stdout_handle = child.stdout.take().map(|mut s| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = child.stderr.take().map(|mut s| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf);
            buf
        })
    });

    let status = child.wait();
    if let Some(tok) = cancel {
        tok.clear_pid();
    }

    let stdout_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    let status = status.map_err(|err| format!("Failed waiting for powershell.exe: {err}"))?;
    if cancel.is_some_and(TaskCancelToken::is_cancelled) {
        return Err("Operation cancelled.".to_string());
    }

    Ok(CommandOutput {
        exit_code: status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&stdout_bytes).trim().to_string(),
        stderr: String::from_utf8_lossy(&stderr_bytes).trim().to_string(),
    })
}

pub fn normalize_product_name(product_name: &str, current_build: &str) -> String {
    let build_num = current_build.trim().parse::<u32>().unwrap_or(0);
    if build_num >= 22000 && product_name.starts_with("Windows 10") {
        product_name.replacen("Windows 10", "Windows 11", 1)
    } else {
        product_name.to_string()
    }
}

pub fn read_os_metadata() -> OsMetadata {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let key = hklm.open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");

    let (raw_product, edition_id, display_version, current_build, ubr) = match key {
        Ok(cv) => {
            let raw_product: String = cv
                .get_value("ProductName")
                .unwrap_or_else(|_| "Windows".to_string());
            let edition_id: String = cv.get_value("EditionID").unwrap_or_default();
            let display_version: String = cv
                .get_value("DisplayVersion")
                .or_else(|_| cv.get_value("ReleaseId"))
                .unwrap_or_default();
            let current_build: String = cv
                .get_value("CurrentBuild")
                .or_else(|_| cv.get_value("CurrentBuildNumber"))
                .unwrap_or_default();
            let ubr: u32 = cv.get_value("UBR").unwrap_or(0);
            (raw_product, edition_id, display_version, current_build, ubr)
        }
        Err(err) => {
            logger::warn(&format!("Failed to read Windows CurrentVersion registry key: {err}"));
            (
                "Windows".to_string(),
                String::new(),
                String::new(),
                String::new(),
                0,
            )
        }
    };

    let product_name = normalize_product_name(&raw_product, &current_build);

    let arch_raw = std::env::var("PROCESSOR_ARCHITEW6432")
        .or_else(|_| std::env::var("PROCESSOR_ARCHITECTURE"))
        .unwrap_or_else(|_| std::env::consts::ARCH.to_string());

    let arch = match arch_raw.trim().to_ascii_uppercase().as_str() {
        "AMD64" | "X86_64" | "X64" => "x64".to_string(),
        "ARM64" | "AARCH64" => "ARM64".to_string(),
        "X86" => "x86".to_string(),
        other => other.to_string(),
    };

    OsMetadata {
        product_name,
        edition_id,
        display_version,
        current_build,
        ubr,
        arch,
    }
}

#[derive(Debug, Clone, Default)]
pub struct PendingRebootStatus {
    pub cbs_reboot_pending: bool,
    pub wu_reboot_required: bool,
}

impl PendingRebootStatus {
    pub fn any(&self) -> bool {
        self.cbs_reboot_pending || self.wu_reboot_required
    }

    pub fn reasons(&self) -> Vec<&'static str> {
        let mut list = Vec::new();
        if self.cbs_reboot_pending {
            list.push("CBS RebootPending");
        }
        if self.wu_reboot_required {
            list.push("Windows Update RebootRequired");
        }
        list
    }

    pub fn reasons_localized(&self, lang: Language) -> Vec<&'static str> {
        let s = i18n::tr(lang);
        let mut list = Vec::new();
        if self.cbs_reboot_pending {
            list.push(s.reboot_reason_cbs);
        }
        if self.wu_reboot_required {
            list.push(s.reboot_reason_wu);
        }
        list
    }
}

pub fn check_pending_reboot() -> PendingRebootStatus {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);

    let cbs_reboot_pending = hklm
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending")
        .is_ok();

    let wu_reboot_required = hklm
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired")
        .is_ok();

    PendingRebootStatus {
        cbs_reboot_pending,
        wu_reboot_required,
    }
}

pub fn initiate_reboot_now() -> Result<(), String> {
    logger::info("User initiated immediate system reboot via shutdown.exe /r /t 0.");
    let output = Command::new("shutdown.exe")
        .args(["/r", "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|err| format!("Failed to invoke shutdown.exe: {err}"))?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = decode_oem_bytes(&output.stderr).trim().to_string();
        let code = output.status.code().unwrap_or(-1);
        Err(format!("shutdown.exe exited with code {code}: {stderr}"))
    }
}

/// Fast read-only snapshot of installed KBs and active servicing RollupFix build/UBR from CBS registry.
#[derive(Debug, Clone, Default)]
pub struct InstalledUpdateState {
    pub installed_kbs: HashSet<String>,
    pub servicing_build: Option<u32>,
    pub servicing_ubr: Option<u32>,
    pub latest_rollup_kb: Option<String>,
    pub latest_rollup_kb_num: Option<u64>,
    pub latest_rollup_ymd: Option<(i32, u32, u32)>,
}

pub fn parse_rollup_build_ubr(subkey_name: &str) -> Option<(u32, u32)> {
    if !subkey_name
        .to_ascii_lowercase()
        .starts_with("package_for_rollupfix")
    {
        return None;
    }
    let version_part = subkey_name.rsplit("~~").next()?;
    let mut nums = version_part.split('.');
    let build = nums.next()?.parse::<u32>().ok()?;
    let ubr = nums.next()?.parse::<u32>().ok()?;
    Some((build, ubr))
}

pub fn filetime_to_ymd(high: u32, low: u32) -> Option<(i32, u32, u32)> {
    let ticks = ((high as u64) << 32) | (low as u64);
    const EPOCH_DIFF_100NS: u64 = 116_444_736_000_000_000;
    if ticks <= EPOCH_DIFF_100NS {
        return None;
    }
    let unix_secs = ((ticks - EPOCH_DIFF_100NS) / 10_000_000) as i64;
    let dt = DateTime::from_timestamp(unix_secs, 0)?;
    Some((dt.year(), dt.month(), dt.day()))
}

struct RollupCandidate {
    build: u32,
    ubr: u32,
    kb: Option<String>,
    ymd: Option<(i32, u32, u32)>,
}

pub fn read_installed_cbs_state() -> InstalledUpdateState {
    let mut state = InstalledUpdateState::default();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(pkgs) = hklm.open_subkey_with_flags(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\Packages",
        KEY_READ,
    ) else {
        return state;
    };

    let mut best_rollup: Option<RollupCandidate> = None;

    for name in pkgs.enum_keys().flatten() {
        let Ok(sub) = pkgs.open_subkey_with_flags(&name, KEY_READ) else {
            continue;
        };
        let cur_state: u32 = sub.get_value("CurrentState").unwrap_or(0);
        // Active CBS states: 0x65 (InstallPending), 0x70 (Installed), 0x71 (RebootPending), 0x80 (Permanent).
        if cur_state < 0x65 {
            continue;
        }

        let install_loc: String = sub.get_value("InstallLocation").unwrap_or_default();
        let install_name: String = sub.get_value("InstallName").unwrap_or_default();

        let kb_from_loc = catalog::extract_kb_token(&install_loc);
        let kb_from_name = catalog::extract_kb_token(&name);
        let kb_from_iname = catalog::extract_kb_token(&install_name);
        for kb in [&kb_from_loc, &kb_from_name, &kb_from_iname]
            .into_iter()
            .flatten()
        {
            state.installed_kbs.insert(kb.clone());
        }

        if let Some((build, ubr)) = parse_rollup_build_ubr(&name) {
            let kb_opt = kb_from_loc.or(kb_from_name).or(kb_from_iname);
            let time_high: u32 = sub.get_value("InstallTimeHigh").unwrap_or(0);
            let time_low: u32 = sub.get_value("InstallTimeLow").unwrap_or(0);
            let ymd = filetime_to_ymd(time_high, time_low);

            let replace = match &best_rollup {
                Some(best) => (build, ubr) > (best.build, best.ubr),
                None => true,
            };
            if replace {
                best_rollup = Some(RollupCandidate {
                    build,
                    ubr,
                    kb: kb_opt,
                    ymd,
                });
            }
        }
    }

    if let Some(best) = best_rollup {
        state.servicing_build = Some(best.build);
        state.servicing_ubr = Some(best.ubr);
        state.latest_rollup_kb_num = best.kb.as_deref().and_then(catalog::extract_kb_number);
        state.latest_rollup_kb = best.kb;
        state.latest_rollup_ymd = best.ymd;
    }

    state
}

pub fn system_drive_root() -> PathBuf {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    let normalized = drive.trim().trim_end_matches('\\');
    PathBuf::from(format!("{normalized}\\"))
}

pub fn get_disk_free_bytes(path: &Path) -> Result<u64, String> {
    let probe_path = path
        .ancestors()
        .find(|p| !p.as_os_str().is_empty() && p.exists())
        .map(Path::to_path_buf)
        .unwrap_or_else(system_drive_root);

    let wide: Vec<u16> = OsStr::new(&probe_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut free_available: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut total_free: u64 = 0;

    // SAFETY: `wide` is a valid NUL-terminated UTF-16 path and output pointers point to initialized `u64`s.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_available,
            &mut total_bytes,
            &mut total_free,
        )
    };

    if ok != 0 {
        Ok(free_available)
    } else {
        Err(format!(
            "GetDiskFreeSpaceExW failed for '{}': {}",
            probe_path.display(),
            std::io::Error::last_os_error()
        ))
    }
}

#[derive(Debug, Clone)]
pub enum PreflightDiskError {
    SystemDriveLow {
        drive: String,
        available_bytes: u64,
        required_bytes: u64,
    },
    CacheDriveLow {
        path: String,
        available_bytes: u64,
        required_bytes: u64,
    },
    ProbeFailed(String),
}

impl PreflightDiskError {
    pub fn to_status_message(&self) -> StatusMessage {
        match self {
            Self::SystemDriveLow {
                drive,
                available_bytes,
                required_bytes,
            } => StatusMessage::InsufficientSystemDiskSpace {
                drive: drive.clone(),
                available_bytes: *available_bytes,
                required_bytes: *required_bytes,
            },
            Self::CacheDriveLow {
                path,
                available_bytes,
                required_bytes,
            } => StatusMessage::InsufficientCacheDiskSpace {
                path: path.clone(),
                available_bytes: *available_bytes,
                required_bytes: *required_bytes,
            },
            Self::ProbeFailed(err) => StatusMessage::Raw(err.clone()),
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct DiskSpaceReport {
    pub system_drive_free: u64,
    pub cache_drive_free: u64,
}

#[allow(dead_code)]
pub fn check_preflight_disk_space(
    cache_dir: &Path,
    expected_download_bytes: u64,
    is_iso: bool,
) -> Result<DiskSpaceReport, PreflightDiskError> {
    let sys_root = system_drive_root();
    let system_drive_free = get_disk_free_bytes(&sys_root).map_err(PreflightDiskError::ProbeFailed)?;
    let cache_drive_free = get_disk_free_bytes(cache_dir).map_err(PreflightDiskError::ProbeFailed)?;

    let required_system = if is_iso {
        MIN_SYSTEM_BYTES_ISO
    } else {
        MIN_SYSTEM_BYTES_PACKAGE
    };

    if system_drive_free < required_system {
        return Err(PreflightDiskError::SystemDriveLow {
            drive: sys_root.display().to_string(),
            available_bytes: system_drive_free,
            required_bytes: required_system,
        });
    }

    if expected_download_bytes > 0 {
        let required_cache = expected_download_bytes.saturating_add(expected_download_bytes / 5);
        if cache_drive_free < required_cache {
            return Err(PreflightDiskError::CacheDriveLow {
                path: cache_dir.display().to_string(),
                available_bytes: cache_drive_free,
                required_bytes: required_cache,
            });
        }
    }

    Ok(DiskSpaceReport {
        system_drive_free,
        cache_drive_free,
    })
}

pub fn format_gib(bytes: u64) -> String {
    let gib = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    format!("{gib:.1} GB")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MeteredStatus {
    #[default]
    Unknown,
    Unrestricted,
    Metered,
}

pub fn check_metered_connection() -> MeteredStatus {
    let script = r#"
$ErrorActionPreference = 'Stop'
try {
    $net = [Windows.Networking.Connectivity.NetworkInformation, Windows.Networking.Connectivity, ContentType = WindowsRuntime]
    $profile = $net::GetInternetConnectionProfile()
    if ($null -eq $profile) { Write-Output 'UNKNOWN'; exit 0 }
    $cost = $profile.GetConnectionCost()
    if ($null -eq $cost) { Write-Output 'UNKNOWN'; exit 0 }
    if ($cost.OverDataLimit -or $cost.NetworkCostType -eq 'Fixed' -or $cost.NetworkCostType -eq 'Variable') {
        Write-Output 'METERED'
    } elseif ($cost.NetworkCostType -eq 'Unrestricted') {
        Write-Output 'UNRESTRICTED'
    } else {
        Write-Output 'UNKNOWN'
    }
} catch {
    Write-Output 'UNKNOWN'
}
"#;

    match run_powershell_utf8(script) {
        Ok(out) => match out.stdout.lines().last().unwrap_or("").trim() {
            "METERED" => MeteredStatus::Metered,
            "UNRESTRICTED" => MeteredStatus::Unrestricted,
            _ => MeteredStatus::Unknown,
        },
        Err(err) => {
            logger::warn(&format!("Metered connection probe failed: {err}"));
            MeteredStatus::Unknown
        }
    }
}

#[allow(dead_code)]
pub fn should_warn_on_metered(warn_enabled: bool, download_bytes: u64, is_iso: bool) -> bool {
    if !warn_enabled {
        return false;
    }
    if !is_iso && download_bytes <= METERED_WARN_THRESHOLD_BYTES {
        return false;
    }
    check_metered_connection() == MeteredStatus::Metered
}

/// RAII sleep guard that keeps the system awake while active operations run.
/// Uses a dedicated OS thread so `SetThreadExecutionState` acquire & release always
/// occur on the same thread even inside multi-threaded async runtimes.
#[allow(dead_code)]
pub struct SleepGuard {
    stop_tx: Option<mpsc::Sender<()>>,
    handle: Option<JoinHandle<()>>,
}

impl SleepGuard {
    #[allow(dead_code)]
    pub fn acquire() -> Self {
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let handle = std::thread::Builder::new()
            .name("fastwu-sleep-guard".to_string())
            .spawn(move || {
                // SAFETY: Valid Win32 flags preventing idle sleep while this guard thread lives.
                unsafe {
                    SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
                }
                let _ = stop_rx.recv();
                // SAFETY: Restores default thread sleep behavior on the exact same OS thread.
                unsafe {
                    SetThreadExecutionState(ES_CONTINUOUS);
                }
            })
            .ok();

        Self {
            stop_tx: Some(stop_tx),
            handle,
        }
    }
}

impl Drop for SleepGuard {
    fn drop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Minimal streaming FIPS 180-4 SHA-1 implementation for Microsoft Update Catalog filename hash verification.
struct Sha1Hasher {
    state: [u32; 5],
    total_bytes: u64,
    block: [u8; 64],
    block_len: usize,
}

impl Sha1Hasher {
    fn new() -> Self {
        Self {
            state: [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0],
            total_bytes: 0,
            block: [0u8; 64],
            block_len: 0,
        }
    }

    fn update(&mut self, data: &[u8]) {
        self.total_bytes = self.total_bytes.saturating_add(data.len() as u64);
        let mut offset = 0usize;

        if self.block_len > 0 {
            let take = (64 - self.block_len).min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            offset += take;
            if self.block_len == 64 {
                let blk = self.block;
                self.compress(&blk);
                self.block_len = 0;
            }
        }

        while offset + 64 <= data.len() {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[offset..offset + 64]);
            self.compress(&blk);
            offset += 64;
        }

        if offset < data.len() {
            let rem = data.len() - offset;
            self.block[..rem].copy_from_slice(&data[offset..]);
            self.block_len = rem;
        }
    }

    fn finalize(mut self) -> [u8; 20] {
        let bit_len = self.total_bytes.saturating_mul(8);
        self.block[self.block_len] = 0x80;
        self.block_len += 1;

        if self.block_len > 56 {
            self.block[self.block_len..].fill(0);
            let blk = self.block;
            self.compress(&blk);
            self.block_len = 0;
        }

        self.block[self.block_len..56].fill(0);
        self.block[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let blk = self.block;
        self.compress(&blk);

        let mut digest = [0u8; 20];
        for (i, word) in self.state.iter().enumerate() {
            digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        digest
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 80];
        for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*chunk);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let [mut a, mut b, mut c, mut d, mut e] = self.state;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDCu32),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
    }
}

pub fn compute_file_sha1(path: &Path) -> Result<String, String> {
    let mut file = File::open(path)
        .map_err(|err| format!("Failed opening '{}' for SHA-1 check: {err}", path.display()))?;
    let mut hasher = Sha1Hasher::new();
    let mut buf = vec![0u8; 128 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|err| format!("Failed reading '{}' for SHA-1 check: {err}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(40);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

/// Extracts a 40-hex Microsoft Update Catalog SHA-1 suffix from filenames like
/// `windows11.0-kb5043080-x64_953449672073f8fb99badb4cc6d5d7849b9c83e8.msu`.
pub fn extract_catalog_sha1_suffix(filename_or_path: &str) -> Option<String> {
    let name = filename_or_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(filename_or_path)
        .trim();
    let (stem, ext) = name.rsplit_once('.')?;
    if !ext.eq_ignore_ascii_case("msu") && !ext.eq_ignore_ascii_case("cab") {
        return None;
    }
    if stem.len() <= 41 {
        return None;
    }
    let split = stem.len() - 41;
    if stem.as_bytes()[split] != b'_' {
        return None;
    }
    let hash = &stem[split + 1..];
    if hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hash.to_ascii_lowercase())
    } else {
        None
    }
}

/// Strips the `_<40-hex-sha1>` suffix before `.msu`/`.cab` for readable UI subtitles.
pub fn strip_catalog_hash_suffix(filename: &str) -> String {
    let name = filename
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(filename)
        .trim();
    if let Some((stem, ext)) = name.rsplit_once('.') {
        if extract_catalog_sha1_suffix(name).is_some() {
            let prefix = &stem[..stem.len() - 41];
            return format!("{prefix}.{ext}");
        }
    }
    name.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogHashCheck {
    Matched(String),
    NoSuffix,
    Mismatch { expected: String, actual: String },
}

pub fn verify_catalog_sha1(path: &Path) -> Result<CatalogHashCheck, String> {
    let Some(expected) = extract_catalog_sha1_suffix(&path.to_string_lossy()) else {
        return Ok(CatalogHashCheck::NoSuffix);
    };
    let actual = compute_file_sha1(path)?;
    if actual == expected {
        Ok(CatalogHashCheck::Matched(actual))
    } else {
        Ok(CatalogHashCheck::Mismatch { expected, actual })
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct SignatureInfo {
    pub status: String,
    pub status_message: String,
    pub subject: String,
    pub thumbprint: String,
    pub sha1: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawAuthenticodeResult {
    #[serde(default)]
    status: String,
    #[serde(default)]
    status_message: String,
    #[serde(default)]
    subject: String,
    #[serde(default)]
    thumbprint: String,
    #[serde(default)]
    has_timestamp: bool,
    #[serde(default)]
    chain_valid: bool,
    #[serde(default)]
    trusted_ms_root: bool,
    #[serde(default, deserialize_with = "deserialize_ps_string_or_vec")]
    chain_flags: Vec<String>,
    #[serde(default)]
    root_subject: String,
}

fn deserialize_ps_string_or_vec<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<Value>::deserialize(deserializer)?;
    let Some(val) = opt else {
        return Ok(Vec::new());
    };
    match val {
        Value::Array(arr) => Ok(arr
            .into_iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect()),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![t.to_string()])
            }
        }
        _ => Ok(Vec::new()),
    }
}

fn is_microsoft_signer_subject(subject: &str) -> bool {
    subject.contains("O=Microsoft Corporation")
        || subject.contains("CN=Microsoft Corporation")
        || subject.contains("O=Microsoft Windows")
}

fn evaluate_authenticode_decision(
    path_display: &str,
    raw: &RawAuthenticodeResult,
    hash_check: &CatalogHashCheck,
) -> Result<(SignatureInfo, Option<String>), String> {
    if let CatalogHashCheck::Mismatch { expected, actual } = hash_check {
        return Err(format!(
            "SHA-1 integrity check failed for '{path_display}': expected '{expected}', got '{actual}'."
        ));
    }

    let status = if raw.status.trim().is_empty() {
        "UnknownError"
    } else {
        raw.status.trim()
    };
    let status_message = raw.status_message.trim();
    let subject = raw.subject.trim();
    let is_microsoft = is_microsoft_signer_subject(subject);
    let sha1 = match hash_check {
        CatalogHashCheck::Matched(h) => Some(h.clone()),
        _ => None,
    };

    if matches!(status, "NotSigned" | "HashMismatch") || subject.is_empty() || !is_microsoft {
        return Err(format!(
            "Security verification failed for '{path_display}': status='{status}' (status_message='{status_message}'), signer='{subject}'. Only valid Microsoft-signed files are permitted."
        ));
    }

    if status == "Valid" {
        return Ok((
            SignatureInfo {
                status: status.to_string(),
                status_message: status_message.to_string(),
                subject: subject.to_string(),
                thumbprint: raw.thumbprint.trim().to_string(),
                sha1,
            },
            None,
        ));
    }

    if status == "UnknownError"
        && matches!(hash_check, CatalogHashCheck::Matched(_))
        && raw.chain_valid
        && raw.trusted_ms_root
    {
        let flags_text = if raw.chain_flags.is_empty() {
            "none".to_string()
        } else {
            raw.chain_flags.join(", ")
        };
        let warn_msg = format!(
            "Get-AuthenticodeSignature returned UnknownError for '{path_display}' (status_message='{status_message}', timestamped={}, root='{}', chain_flags=[{}]), accepted via verified Catalog SHA-1 and trusted offline Microsoft Root chain.",
            raw.has_timestamp,
            raw.root_subject.trim(),
            flags_text
        );
        return Ok((
            SignatureInfo {
                status: "ValidViaTrustedMsChain".to_string(),
                status_message: status_message.to_string(),
                subject: subject.to_string(),
                thumbprint: raw.thumbprint.trim().to_string(),
                sha1,
            },
            Some(warn_msg),
        ));
    }

    Err(format!(
        "Security verification failed for '{path_display}': status='{status}' (status_message='{status_message}'), signer='{subject}', sha1_matched={}, chain_valid={}, trusted_ms_root={}, chain_flags=[{}]. Only valid Microsoft-signed files are permitted.",
        matches!(hash_check, CatalogHashCheck::Matched(_)),
        raw.chain_valid,
        raw.trusted_ms_root,
        raw.chain_flags.join(", "),
    ))
}

#[allow(dead_code)]
pub fn verify_microsoft_signature(path: &Path) -> Result<SignatureInfo, String> {
    if !path.exists() {
        return Err(format!(
            "Cannot verify signature: file does not exist ({}).",
            path.display()
        ));
    }

    let hash_check = verify_catalog_sha1(path)?;
    if let CatalogHashCheck::Mismatch { expected, actual } = &hash_check {
        let msg = format!(
            "Catalog SHA-1 check failed for '{}': expected {expected}, actual {actual}.",
            path.display()
        );
        logger::error(&msg);
        return Err(msg);
    }

    let escaped = escape_ps_single_quoted(&path.to_string_lossy());
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$sig = Get-AuthenticodeSignature -LiteralPath '{escaped}'
$status = if ($sig -and $sig.Status) {{ $sig.Status.ToString() }} else {{ 'UnknownError' }}
$statusMsg = if ($sig -and $sig.StatusMessage) {{ [string]$sig.StatusMessage }} else {{ '' }}
$cert = if ($sig) {{ $sig.SignerCertificate }} else {{ $null }}
$subj = if ($cert) {{ [string]$cert.Subject }} else {{ '' }}
$thumb = if ($cert) {{ [string]$cert.Thumbprint }} else {{ '' }}
$hasTs = ($sig -and $null -ne $sig.TimeStamperCertificate)
$chainValid = $false
$trustedMsRoot = $false
$chainFlags = @()
$rootSubj = ''
if ($status -eq 'UnknownError' -and $null -ne $cert) {{
    $chain = New-Object System.Security.Cryptography.X509Certificates.X509Chain
    $chain.ChainPolicy.RevocationMode = [System.Security.Cryptography.X509Certificates.X509RevocationMode]::Offline
    $chain.ChainPolicy.RevocationFlag = [System.Security.Cryptography.X509Certificates.X509RevocationFlag]::ExcludeRoot
    $chain.ChainPolicy.VerificationFlags = (
        [System.Security.Cryptography.X509Certificates.X509VerificationFlags]::IgnoreNotTimeValid -bor
        [System.Security.Cryptography.X509Certificates.X509VerificationFlags]::IgnoreCtlNotTimeValid
    )
    [void]$chain.Build($cert)
    $tolerable = @('RevocationStatusUnknown', 'OfflineRevocation', 'NotTimeValid', 'NotTimeNested')
    $allTolerable = $true
    $flagList = [System.Collections.Generic.List[string]]::new()
    foreach ($cs in $chain.ChainStatus) {{
        $sName = $cs.Status.ToString()
        if ($sName -ne 'NoError') {{
            $flagList.Add($sName)
            if ($tolerable -notcontains $sName) {{
                $allTolerable = $false
            }}
        }}
    }}
    $chainFlags = $flagList.ToArray()
    $msCaPattern = 'Microsoft Root Certificate Authority 2010|Microsoft Root Certificate Authority 2011|Microsoft Windows Production PCA|Microsoft Code Signing PCA'
    $hasMsCa = $false
    $elemCount = $chain.ChainElements.Count
    if ($elemCount -gt 0) {{
        foreach ($el in $chain.ChainElements) {{
            if ([string]$el.Certificate.Subject -match $msCaPattern) {{
                $hasMsCa = $true
            }}
        }}
        $rootCert = $chain.ChainElements.Item($elemCount - 1).Certificate
        $rootSubj = [string]$rootCert.Subject
        $rootThumb = [string]$rootCert.Thumbprint
        $inRootStore = $false
        foreach ($loc in @('LocalMachine', 'CurrentUser')) {{
            $store = [System.Security.Cryptography.X509Certificates.X509Store]::new('Root', $loc)
            try {{
                $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadOnly)
                if ($store.Certificates.Find([System.Security.Cryptography.X509Certificates.X509FindType]::FindByThumbprint, $rootThumb, $false).Count -gt 0) {{
                    $inRootStore = $true
                    break
                }}
            }} finally {{
                $store.Close()
            }}
        }}
        if ($hasMsCa -and $inRootStore) {{
            $trustedMsRoot = $true
        }}
    }}
    $chainValid = $allTolerable -and ($elemCount -gt 0)
}}
[PSCustomObject]@{{
    status = $status
    status_message = $statusMsg
    subject = $subj
    thumbprint = $thumb
    has_timestamp = [bool]$hasTs
    chain_valid = [bool]$chainValid
    trusted_ms_root = [bool]$trustedMsRoot
    chain_flags = $chainFlags
    root_subject = $rootSubj
}} | ConvertTo-Json -Depth 4 -Compress
"#
    );

    let output = run_powershell_utf8(&script)?;
    if output.exit_code != 0 {
        return Err(format!(
            "Authenticode verification failed for '{}' (exit {}): {}",
            path.display(),
            output.exit_code,
            output.stderr
        ));
    }

    let trimmed = output.stdout.trim().trim_start_matches('\u{FEFF}');
    let json_start = trimmed.find('{').ok_or_else(|| {
        format!(
            "Unexpected Authenticode verification output for '{}': {trimmed}",
            path.display()
        )
    })?;
    let raw: RawAuthenticodeResult =
        serde_json::from_str(&trimmed[json_start..]).map_err(|err| {
            format!(
                "Failed parsing Authenticode verification output for '{}': {err}",
                path.display()
            )
        })?;

    let path_disp = path.display().to_string();
    match evaluate_authenticode_decision(&path_disp, &raw, &hash_check) {
        Ok((info, Some(warn_msg))) => {
            logger::warn(&warn_msg);
            logger::info(&format!(
                "Authenticode + SHA-1 verified for '{}' (thumbprint={}, sha1={:?}).",
                path.display(),
                info.thumbprint,
                info.sha1
            ));
            Ok(info)
        }
        Ok((info, None)) => {
            logger::info(&format!(
                "Authenticode signature verified for '{}' (thumbprint={}, status_message='{}', sha1={:?}).",
                path.display(),
                info.thumbprint,
                info.status_message,
                info.sha1
            ));
            Ok(info)
        }
        Err(err) => {
            logger::error(&err);
            Err(err)
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum RestorePointOutcome {
    Created,
    DisabledOrSkipped(String),
    Failed(String),
}

#[allow(dead_code)]
pub fn create_restore_point(description: &str) -> RestorePointOutcome {
    let escaped = escape_ps_single_quoted(description);
    let script = format!(
        "Checkpoint-Computer -Description '{escaped}' -RestorePointType 'MODIFY_SETTINGS' -ErrorAction Stop"
    );

    match run_powershell_utf8(&script) {
        Ok(out) if out.exit_code == 0 => {
            logger::info(&format!("Created System Restore Point: '{description}'."));
            RestorePointOutcome::Created
        }
        Ok(out) => {
            let msg = if out.stderr.is_empty() {
                out.stdout
            } else {
                out.stderr
            };
            let lower = msg.to_ascii_lowercase();
            if lower.contains("disabled")
                || lower.contains("0x80042306")
                || lower.contains("frequency")
                || lower.contains("1440")
                || lower.contains("already been created")
                || lower.contains("отключен")
            {
                logger::warn(&format!("System Restore Point skipped: {msg}"));
                RestorePointOutcome::DisabledOrSkipped(msg)
            } else {
                logger::warn(&format!("System Restore Point creation failed: {msg}"));
                RestorePointOutcome::Failed(msg)
            }
        }
        Err(err) => {
            logger::warn(&format!("System Restore Point command error: {err}"));
            RestorePointOutcome::Failed(err)
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SystemDiagnostics {
    pub pending_reboot: PendingRebootStatus,
    pub system_drive_free_bytes: Option<u64>,
    pub cache_drive_free_bytes: Option<u64>,
    pub metered: MeteredStatus,
}

pub fn collect_system_diagnostics(cache_dir: &Path) -> (OsMetadata, SystemDiagnostics) {
    let os_info = read_os_metadata();
    let pending_reboot = check_pending_reboot();
    let sys_root = system_drive_root();
    let system_drive_free_bytes = get_disk_free_bytes(&sys_root).ok();
    let cache_drive_free_bytes = get_disk_free_bytes(cache_dir).ok();
    let metered = check_metered_connection();

    let diagnostics = SystemDiagnostics {
        pending_reboot,
        system_drive_free_bytes,
        cache_drive_free_bytes,
        metered,
    };

    (os_info, diagnostics)
}

pub fn build_github_debug_report(
    os_info: &OsMetadata,
    diagnostics: &SystemDiagnostics,
    data_dir: &Path,
    config: &AppConfig,
) -> String {
    let cache_dir = config.effective_cache_dir(data_dir);
    let log_tail = logger::read_tail_lines(80);
    let sys_free = diagnostics
        .system_drive_free_bytes
        .map(format_gib)
        .unwrap_or_else(|| "Unknown".to_string());
    let cache_free = diagnostics
        .cache_drive_free_bytes
        .map(format_gib)
        .unwrap_or_else(|| "Unknown".to_string());
    let reboot_text = if diagnostics.pending_reboot.any() {
        format!(
            "Yes ({})",
            diagnostics.pending_reboot.reasons().join(", ")
        )
    } else {
        "No".to_string()
    };
    let metered_text = match diagnostics.metered {
        MeteredStatus::Metered => "Metered",
        MeteredStatus::Unrestricted => "Unrestricted",
        MeteredStatus::Unknown => "Unknown",
    };

    format!(
        "### FastWU Debug Report\n\
         - **Version:** `{}`\n\
         - **OS:** `{}`\n\
         - **Pending Reboot:** `{}`\n\
         - **System Drive Free:** `{}`\n\
         - **Cache Drive Free:** `{}`\n\
         - **Metered Connection:** `{}`\n\
         - **Data Dir:** `{}`\n\
         - **Cache Dir:** `{}`\n\n\
         #### Sanitized Config (`config.toml`)\n\
         ```toml\n{}\n```\n\n\
         #### Recent Log (`fastwu.log`, last 80 lines)\n\
         ```text\n{}\n```\n",
        env!("CARGO_PKG_VERSION"),
        os_info.summary_line("Detecting..."),
        reboot_text,
        sys_free,
        cache_free,
        metered_text,
        data_dir.display(),
        cache_dir.display(),
        config.sanitized_toml().trim_end(),
        log_tail.trim_end(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_ps_single_quoted_doubles_apostrophes() {
        assert_eq!(escape_ps_single_quoted(r"C:\O'Brien\upd.msu"), r"C:\O''Brien\upd.msu");
    }

    #[test]
    fn normalize_product_name_updates_win11_build() {
        assert_eq!(
            normalize_product_name("Windows 10 Pro", "22631"),
            "Windows 11 Pro"
        );
        assert_eq!(
            normalize_product_name("Windows 10 Pro", "19045"),
            "Windows 10 Pro"
        );
    }

    #[test]
    fn format_gib_formats_human_readable_size() {
        assert_eq!(format_gib(5 * 1024 * 1024 * 1024), "5.0 GB");
        assert_eq!(format_gib(25 * 1024 * 1024 * 1024), "25.0 GB");
    }

    #[test]
    fn pending_reboot_only_triggers_on_cbs_or_wu_keys() {
        let clear = PendingRebootStatus::default();
        assert!(!clear.any());
        assert!(clear.reasons().is_empty());

        let cbs = PendingRebootStatus {
            cbs_reboot_pending: true,
            wu_reboot_required: false,
        };
        assert!(cbs.any());
        assert_eq!(cbs.reasons(), vec!["CBS RebootPending"]);

        let wu = PendingRebootStatus {
            cbs_reboot_pending: false,
            wu_reboot_required: true,
        };
        assert!(wu.any());
        assert_eq!(wu.reasons(), vec!["Windows Update RebootRequired"]);
        assert_eq!(
            wu.reasons_localized(Language::Ru),
            vec!["Требуется перезагрузка Windows Update"]
        );
    }

    #[test]
    fn sha1_matches_fips_180_4_vectors() {
        let hash_bytes = |input: &[u8]| -> String {
            let mut h = Sha1Hasher::new();
            h.update(input);
            let mut out = String::with_capacity(40);
            for b in h.finalize() {
                use std::fmt::Write;
                let _ = write!(&mut out, "{b:02x}");
            }
            out
        };

        assert_eq!(hash_bytes(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(
            hash_bytes(b"abc"),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hash_bytes(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }

    #[test]
    fn extract_and_strip_catalog_sha1_suffix_handles_msu_and_cab() {
        let msu = "windows11.0-kb5043080-x64_953449672073F8FB99BADB4CC6D5D7849B9C83E8.msu";
        assert_eq!(
            extract_catalog_sha1_suffix(&format!(r"C:\Cache\{msu}")),
            Some("953449672073f8fb99badb4cc6d5d7849b9c83e8".to_string())
        );
        assert_eq!(
            strip_catalog_hash_suffix(msu),
            "windows11.0-kb5043080-x64.msu"
        );

        let cab = "ssu-26100.1-x64_0123456789abcdef0123456789abcdef01234567.cab";
        assert_eq!(
            extract_catalog_sha1_suffix(cab),
            Some("0123456789abcdef0123456789abcdef01234567".to_string())
        );
        assert_eq!(strip_catalog_hash_suffix(cab), "ssu-26100.1-x64.cab");

        assert_eq!(extract_catalog_sha1_suffix("setup.exe"), None);
        assert_eq!(extract_catalog_sha1_suffix("kb5043080_short.msu"), None);
        assert_eq!(strip_catalog_hash_suffix("kb5043080.msu"), "kb5043080.msu");
    }

    #[test]
    fn verify_catalog_sha1_detects_match_and_corruption() {
        let abc_sha1 = "a9993e364706816aba3e25717850c26c9cd0d89d";
        let dir = std::env::temp_dir();
        let path = dir.join(format!("fastwu_sha1_test_{}_{abc_sha1}.msu", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();

        let ok_res = verify_catalog_sha1(&path).unwrap();
        assert_eq!(ok_res, CatalogHashCheck::Matched(abc_sha1.to_string()));

        std::fs::write(&path, b"corrupted").unwrap();
        let bad_res = verify_catalog_sha1(&path).unwrap();
        assert!(matches!(bad_res, CatalogHashCheck::Mismatch { .. }));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn evaluate_authenticode_decision_handles_checkpoint_unknown_error_safely() {
        let matched = CatalogHashCheck::Matched(
            "953449672073f8fb99badb4cc6d5d7849b9c83e8".to_string(),
        );

        // Legitimate Microsoft Checkpoint .msu returning UnknownError due to offline CRL / timestamp chain
        let checkpoint_raw = RawAuthenticodeResult {
            status: "UnknownError".to_string(),
            status_message: "The timestamp signature and/or certificate could not be verified".to_string(),
            subject: "CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US".to_string(),
            thumbprint: "ABCDEF".to_string(),
            has_timestamp: true,
            chain_valid: true,
            trusted_ms_root: true,
            chain_flags: vec!["OfflineRevocation".to_string(), "RevocationStatusUnknown".to_string()],
            root_subject: "CN=Microsoft Root Certificate Authority 2011, O=Microsoft Corporation, L=Redmond, S=Washington, C=US".to_string(),
        };
        let (info, warn) =
            evaluate_authenticode_decision("kb5043080.msu", &checkpoint_raw, &matched).unwrap();
        assert_eq!(info.status, "ValidViaTrustedMsChain");
        assert!(warn.unwrap().contains("could not be verified"));

        // Must reject UnknownError if Catalog SHA-1 suffix is absent or chain is untrusted
        assert!(evaluate_authenticode_decision(
            "local.msu",
            &checkpoint_raw,
            &CatalogHashCheck::NoSuffix
        )
        .is_err());

        let mut bad_chain = checkpoint_raw.clone();
        bad_chain.trusted_ms_root = false;
        assert!(evaluate_authenticode_decision("kb5043080.msu", &bad_chain, &matched).is_err());

        // Must always reject NotSigned, HashMismatch, or non-Microsoft signer
        let mut not_signed = checkpoint_raw.clone();
        not_signed.status = "NotSigned".to_string();
        assert!(evaluate_authenticode_decision("kb5043080.msu", &not_signed, &matched).is_err());

        let mut hash_mismatch = checkpoint_raw.clone();
        hash_mismatch.status = "HashMismatch".to_string();
        assert!(evaluate_authenticode_decision("kb5043080.msu", &hash_mismatch, &matched).is_err());

        let mut non_ms = checkpoint_raw;
        non_ms.status = "Valid".to_string();
        non_ms.subject = "CN=Example Third Party".to_string();
        assert!(evaluate_authenticode_decision("kb5043080.msu", &non_ms, &matched).is_err());
    }

    #[test]
    fn decode_cp866_oem_bytes_handles_russian_without_mojibake() {
        // CP866 bytes for "Произошла ошибка - Ошибка: 0x800f081f"
        let err_cp866: Vec<u8> = vec![
            0x8F, 0xE0, 0xAE, 0xA8, 0xA7, 0xAE, 0xE8, 0xAB, 0xA0, b' ',
            0xAE, 0xE8, 0xA8, 0xA1, 0xAA, 0xA0, b' ', b'-', b' ',
            0x8E, 0xE8, 0xA8, 0xA1, 0xAA, 0xA0, b':', b' ',
        ];
        let mut full_err = err_cp866;
        full_err.extend_from_slice(b"0x800f081f");
        let decoded_err = decode_multibyte_codepage(CP_IBM866, &full_err);
        assert_eq!(decoded_err, "Произошла ошибка - Ошибка: 0x800f081f");
        assert!(!decoded_err.contains('\u{FFFD}'));

        // CP866 bytes for "Версия образа: 10.0.26300.9974"
        let ver_cp866: Vec<u8> = vec![
            0x82, 0xA5, 0xE0, 0xE1, 0xA8, 0xEF, b' ',
            0xAE, 0xA1, 0xE0, 0xA0, 0xA7, 0xA0, b':', b' ',
        ];
        let mut full_ver = ver_cp866;
        full_ver.extend_from_slice(b"10.0.26300.9974");
        let decoded_ver = decode_multibyte_codepage(CP_IBM866, &full_ver);
        assert_eq!(decoded_ver, "Версия образа: 10.0.26300.9974");

        // Ensure valid-looking 3-byte UTF-8 sequence inside CP866 ("раз") is decoded as CP866, not Gurmukhi U+0A27.
        assert_eq!(decode_multibyte_codepage(CP_IBM866, &[0xE0, 0xA0, 0xA7]), "раз");
        if get_oem_codepage() == CP_IBM866 {
            assert_eq!(decode_oem_bytes(&[0xE0, 0xA0, 0xA7]), "раз");
        }
    }

    #[test]
    fn parse_rollup_build_ubr_and_filetime_work() {
        assert_eq!(
            parse_rollup_build_ubr("Package_for_RollupFix~31bf3856ad364e35~amd64~~26100.10075.1.25"),
            Some((26100, 10075))
        );
        assert_eq!(parse_rollup_build_ubr("Package_for_KB5044284"), None);
        // 2026-01-01 00:00:00 UTC in Windows FILETIME ticks = 134117184000000000
        let ft: u64 = 134_117_184_000_000_000;
        let hi = (ft >> 32) as u32;
        let lo = ft as u32;
        assert_eq!(filetime_to_ymd(hi, lo), Some((2026, 1, 1)));
    }
}
