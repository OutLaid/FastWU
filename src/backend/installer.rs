use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::backend::{catalog, downloader, system, InstalledPackage, TaskCancelToken, CREATE_NO_WINDOW};
use crate::i18n::{Language, PackageFileRole, StatusMessage};
use crate::logger;

#[derive(Debug, Clone)]
pub struct DismInstallOptions {
    pub create_restore_point: bool,
    pub auto_delete_cache: bool,
    pub download_only: bool,
    pub is_local_files: bool,
}

#[derive(Debug, Clone)]
pub struct DismInstallOutcome {
    #[allow(dead_code)]
    pub installed_count: usize,
    pub reboot_required: bool,
    #[allow(dead_code)]
    pub restore_point_warning: Option<String>,
    pub summary: StatusMessage,
}

#[derive(Debug, Clone)]
pub struct DismRunResult {
    pub exit_code: i32,
    pub output_tail: String,
    pub full_output: String,
}

#[derive(Debug, Clone)]
pub struct InstallProgressSample {
    pub fraction: Option<f32>,
    pub message: StatusMessage,
    pub detail: Option<StatusMessage>,
    pub technical_filename: Option<String>,
    pub compact_label: Option<StatusMessage>,
}

#[derive(Debug, Clone)]
pub enum DismError {
    Cancelled,
    Failed(StatusMessage),
}

impl DismError {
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

#[derive(Debug, Deserialize)]
struct RawInstalledPkg {
    #[serde(default)]
    package_identity: String,
    #[serde(default)]
    kb_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    installed_on: String,
    #[serde(default)]
    state: String,
}

/// Parses the latest DISM percentage progress value across English/Russian/European locales
/// (e.g. `[=== 20.5% ===]` or `20,5%`) into `0.0..=1.0`.
pub fn parse_dism_percentage(line: &str) -> Option<f32> {
    let bytes = line.as_bytes();
    let mut latest: Option<f32> = None;
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'%' && idx > 0 {
            let mut start = idx;
            let mut saw_sep = false;
            while start > 0 {
                let prev = bytes[start - 1];
                if prev.is_ascii_digit() {
                    start -= 1;
                } else if (prev == b'.' || prev == b',') && !saw_sep {
                    saw_sep = true;
                    start -= 1;
                } else {
                    break;
                }
            }
            if start < idx {
                let raw = line[start..idx].replace(',', ".");
                if let Ok(pct) = raw.parse::<f32>() {
                    if (0.0..=100.0).contains(&pct) {
                        latest = Some((pct / 100.0).clamp(0.0, 1.0));
                    }
                }
            }
        }
    }
    latest
}

fn decode_dism_chunk_text(bytes: &[u8]) -> String {
    system::decode_oem_bytes(bytes)
}

pub fn is_dism_progress_bar_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('[')
        && t.ends_with(']')
        && t.contains('%')
        && t.chars().all(|c| {
            matches!(c, '[' | ']' | '=' | '%' | '.' | ',')
                || c.is_ascii_digit()
                || c.is_whitespace()
        })
}

pub fn is_dism_chatter_line(line: &str) -> bool {
    let t = line.trim();
    t.is_empty()
        || is_dism_progress_bar_line(t)
        || t.to_ascii_uppercase().starts_with("HOTPATCHUTIL ")
}

fn is_dism_boilerplate_header(line: &str) -> bool {
    let lower = line.trim().to_ascii_lowercase();
    lower == "dism"
        || lower == "система dism"
        || lower.starts_with("deployment image servicing and management")
        || lower.starts_with("версия:")
        || lower.starts_with("version:")
        || lower.starts_with("версия образа:")
        || lower.starts_with("image version:")
        || lower.starts_with("обработка ")
        || lower.starts_with("processing ")
        || lower == "error:"
        || lower == "ошибка:"
}

/// Filters `[===...%===]` progress bars and `HOTPATCHUTIL` debug chatter from DISM output,
/// producing a concise human-readable error summary (preserving error codes and log paths).
pub fn summarize_dism_error_output(stdout_lines: &[String], stderr_text: &str) -> String {
    let mut clean_lines: Vec<String> = Vec::new();
    for raw in stdout_lines.iter().map(String::as_str).chain(stderr_text.lines()) {
        let trimmed = raw.trim();
        if is_dism_chatter_line(trimmed) {
            continue;
        }
        if clean_lines.last().is_some_and(|prev| prev == trimmed) {
            continue;
        }
        clean_lines.push(trimmed.to_string());
    }

    if clean_lines.is_empty() {
        return String::new();
    }

    let informative: Vec<String> = clean_lines
        .iter()
        .filter(|line| !is_dism_boilerplate_header(line))
        .cloned()
        .collect();

    let chosen = if informative.is_empty() {
        clean_lines
    } else {
        informative
    };

    let start = chosen.len().saturating_sub(6);
    chosen[start..].join("\n")
}

/// Executes `dism.exe` with `CREATE_NO_WINDOW`, streaming raw stdout chunks split on both `\r` and `\n`
/// for smooth live `%` progress and supporting immediate cancellation via `TaskCancelToken`.
pub async fn run_dism_with_progress<F>(
    args: &[String],
    label: StatusMessage,
    cancel: Option<&Arc<TaskCancelToken>>,
    mut on_progress: F,
) -> Result<DismRunResult, DismError>
where
    F: FnMut(Option<f32>, StatusMessage) + Send,
{
    if cancel.is_some_and(|c| c.is_cancelled()) {
        return Err(DismError::Cancelled);
    }

    logger::info(&format!("Running dism.exe {}", args.join(" ")));
    on_progress(Some(0.0), label.clone());

    let mut cmd = Command::new("dism.exe");
    cmd.args(args);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|err| DismError::Failed(StatusMessage::Raw(format!("Failed to spawn dism.exe: {err}"))))?;

    if let Some(tok) = cancel {
        tok.register_pid(child.id());
    }

    let mut raw_lines: Vec<String> = Vec::new();
    let mut push_raw_line = |line: String| {
        if is_dism_progress_bar_line(&line)
            && raw_lines.last().is_some_and(|prev| prev == &line)
        {
            return;
        }
        if raw_lines.len() >= 250 {
            raw_lines.remove(0);
        }
        raw_lines.push(line);
    };

    let err_fut = child.stderr.take().map(|mut err_stream| {
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = err_stream.read_to_end(&mut buf).await;
            system::decode_oem_bytes(&buf).trim().to_string()
        })
    });

    let mut last_reported: Option<f32> = Some(0.0);
    let mut emit_frac = |frac: f32| {
        // Keep progress below 100% until dism.exe exits cleanly so the bar never jumps to 100% early.
        let capped = frac.clamp(0.0, 0.99);
        let changed = last_reported
            .map(|prev| (capped - prev).abs() >= 0.002)
            .unwrap_or(true);
        if changed {
            last_reported = Some(capped);
            on_progress(Some(capped), label.clone());
        }
    };

    if let Some(mut out_stream) = child.stdout.take() {
        let mut line_buf = Vec::with_capacity(512);
        let mut chunk = [0u8; 512];
        loop {
            let read_res = if let Some(tok) = cancel {
                tokio::select! {
                    biased;
                    _ = tok.cancelled() => {
                        let pid = child.id();
                        let _ = child.kill().await;
                        if let Some(p) = pid {
                            system::kill_process_tree(p);
                        }
                        let _ = child.wait().await;
                        tok.clear_pid();
                        return Err(DismError::Cancelled);
                    }
                    res = out_stream.read(&mut chunk) => res,
                }
            } else {
                out_stream.read(&mut chunk).await
            };

            match read_res {
                Ok(0) => break,
                Ok(n) => {
                    for &b in &chunk[..n] {
                        if b == b'\r' || b == b'\n' {
                            if !line_buf.is_empty() {
                                let line = decode_dism_chunk_text(&line_buf).trim().to_string();
                                line_buf.clear();
                                if !line.is_empty() {
                                    if let Some(frac) = parse_dism_percentage(&line) {
                                        emit_frac(frac);
                                    }
                                    push_raw_line(line);
                                }
                            }
                        } else if line_buf.len() < 1024 {
                            line_buf.push(b);
                        }
                    }

                    // Also inspect unflushed partial line buffer when DISM updates mid-chunk before `\r`.
                    if !line_buf.is_empty() {
                        let partial = decode_dism_chunk_text(&line_buf);
                        if let Some(frac) = parse_dism_percentage(&partial) {
                            emit_frac(frac);
                        }
                    }
                }
                Err(_) => break,
            }
        }
        if !line_buf.is_empty() {
            let line = decode_dism_chunk_text(&line_buf).trim().to_string();
            if let Some(frac) = parse_dism_percentage(&line) {
                emit_frac(frac);
            }
            if !line.is_empty() {
                push_raw_line(line);
            }
        }
    }

    let status = if let Some(tok) = cancel {
        tokio::select! {
            biased;
            _ = tok.cancelled() => {
                let pid = child.id();
                let _ = child.kill().await;
                if let Some(p) = pid {
                    system::kill_process_tree(p);
                }
                let _ = child.wait().await;
                tok.clear_pid();
                return Err(DismError::Cancelled);
            }
            res = child.wait() => {
                tok.clear_pid();
                res.map_err(|err| DismError::Failed(StatusMessage::Raw(format!("Failed waiting for dism.exe: {err}"))))?
            }
        }
    } else {
        child
            .wait()
            .await
            .map_err(|err| DismError::Failed(StatusMessage::Raw(format!("Failed waiting for dism.exe: {err}"))))?
    };

    let stderr_text = if let Some(fut) = err_fut {
        fut.await.unwrap_or_default()
    } else {
        String::new()
    };

    let exit_code = status.code().unwrap_or(-1);
    if exit_code == 0 || exit_code == 3010 {
        on_progress(Some(1.0), label);
    }

    let output_tail = summarize_dism_error_output(&raw_lines, &stderr_text);
    let mut full_output = raw_lines.join("\n");
    if !stderr_text.is_empty() {
        if !full_output.is_empty() {
            full_output.push('\n');
        }
        full_output.push_str(&stderr_text);
    }

    Ok(DismRunResult {
        exit_code,
        output_tail,
        full_output,
    })
}

#[derive(Debug, Clone)]
pub struct DismInstallStep {
    pub package_path: PathBuf,
    pub update_headline: String,
    pub detail: StatusMessage,
    pub technical_filename: String,
    pub compact_label: StatusMessage,
    pub is_checkpoint_bundle: bool,
    pub bundle_file_count: usize,
}

/// Selects the main target `.msu` inside a multi-file Checkpoint bundle so DISM is invoked ONCE
/// on the newest/main KB `.msu` (DISM's `MsuManager` reads sibling prerequisites from `LocalSources`).
/// Never selects an older prerequisite `.msu` or a directory path.
pub fn select_checkpoint_main_msu<'a>(
    bundle: &'a [downloader::DownloadedPackage],
    requested_kb: &str,
) -> Option<&'a downloader::DownloadedPackage> {
    let msu_files: Vec<&downloader::DownloadedPackage> = bundle
        .iter()
        .filter(|pkg| {
            pkg.path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("msu"))
                || pkg.raw_filename.to_ascii_lowercase().ends_with(".msu")
        })
        .collect();

    if msu_files.is_empty() {
        return None;
    }

    let norm_req = catalog::normalize_kb_query(requested_kb);
    if !norm_req.is_empty() {
        if let Some(exact) = msu_files.iter().copied().find(|pkg| {
            let file_only = pkg
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&pkg.raw_filename);
            catalog::extract_kb_token(&pkg.raw_filename).as_deref() == Some(norm_req.as_str())
                || catalog::extract_kb_token(file_only).as_deref() == Some(norm_req.as_str())
        }) {
            return Some(exact);
        }
    }

    msu_files
        .into_iter()
        .max_by_key(|pkg| {
            let file_only = pkg
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&pkg.raw_filename);
            catalog::extract_kb_number(file_only)
                .or_else(|| catalog::extract_kb_number(&pkg.raw_filename))
                .unwrap_or(0)
        })
}

/// Groups multi-file Catalog Checkpoint `.msu` bundles into a single `dism.exe /Add-Package` step
/// targeting only the main target KB `.msu`, while preserving 1-to-1 execution for single-file
/// packages and explicit local `.msu`/`.cab` selections.
pub fn build_dism_install_plan(
    packages: &[downloader::DownloadedPackage],
    is_local_files: bool,
) -> Result<Vec<DismInstallStep>, String> {
    if packages.is_empty() {
        return Err("No package files provided for DISM installation.".to_string());
    }

    let mut steps = Vec::new();
    let mut idx = 0;

    while idx < packages.len() {
        let group_start = idx;
        let bundle_id = if !is_local_files {
            packages[idx].bundle_id.clone()
        } else {
            None
        };
        if let Some(ref bid) = bundle_id {
            while idx < packages.len() && packages[idx].bundle_id.as_ref() == Some(bid) {
                idx += 1;
            }
        } else {
            idx += 1;
        }
        let group = &packages[group_start..idx];

        if group.len() > 1 && bundle_id.is_some() {
            if let Some(main_pkg) = select_checkpoint_main_msu(group, &group[0].kb_tag) {
                steps.push(DismInstallStep {
                    package_path: main_pkg.path.clone(),
                    update_headline: main_pkg.update_headline.clone(),
                    detail: StatusMessage::PackageInstallDetail {
                        index: 1,
                        total: group.len(),
                        role: PackageFileRole::CheckpointBundle,
                    },
                    technical_filename: main_pkg.raw_filename.clone(),
                    compact_label: StatusMessage::CompactPackageStep {
                        label: main_pkg.kb_tag.clone(),
                        index: 1,
                        total: group.len(),
                    },
                    is_checkpoint_bundle: true,
                    bundle_file_count: group.len(),
                });
                continue;
            }
        }

        for pkg in group {
            steps.push(DismInstallStep {
                package_path: pkg.path.clone(),
                update_headline: pkg.update_headline.clone(),
                detail: StatusMessage::PackageInstallDetail {
                    index: pkg.file_index,
                    total: pkg.file_total,
                    role: pkg.file_role,
                },
                technical_filename: pkg.raw_filename.clone(),
                compact_label: StatusMessage::CompactPackageStep {
                    label: pkg.kb_tag.clone(),
                    index: pkg.file_index,
                    total: pkg.file_total,
                },
                is_checkpoint_bundle: false,
                bundle_file_count: 1,
            });
        }
    }

    Ok(steps)
}

/// Installs one or more `.msu`/`.cab` packages sequentially via DISM after pre-flight disk check,
/// Microsoft Authenticode verification, and optional System Restore Point creation.
pub async fn install_packages_via_dism<F>(
    packages: &[downloader::DownloadedPackage],
    options: DismInstallOptions,
    cancel: Option<&Arc<TaskCancelToken>>,
    mut on_progress: F,
) -> Result<DismInstallOutcome, DismError>
where
    F: FnMut(InstallProgressSample) + Send,
{
    if packages.is_empty() {
        return Err(DismError::Failed(StatusMessage::Raw(
            "No package files provided for DISM installation.".to_string(),
        )));
    }
    if options.download_only {
        return Ok(DismInstallOutcome {
            installed_count: 0,
            reboot_required: false,
            restore_point_warning: None,
            summary: StatusMessage::DownloadOnlyComplete {
                count: packages.len(),
            },
        });
    }

    let _sleep_guard = system::SleepGuard::acquire();

    let first_dir = packages[0]
        .path
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(system::system_drive_root);
    system::check_preflight_disk_space(&first_dir, 0, false)
        .map_err(|e| DismError::Failed(e.to_status_message()))?;

    for pkg in packages {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(DismError::Cancelled);
        }
        on_progress(InstallProgressSample {
            fraction: None,
            message: StatusMessage::PackageHeadline {
                headline: pkg.update_headline.clone(),
            },
            detail: Some(StatusMessage::PackageVerifyDetail {
                index: pkg.file_index,
                total: pkg.file_total,
                role: pkg.file_role,
            }),
            technical_filename: Some(pkg.raw_filename.clone()),
            compact_label: Some(StatusMessage::CompactPackageStep {
                label: pkg.kb_tag.clone(),
                index: pkg.file_index,
                total: pkg.file_total,
            }),
        });
        let path_c = pkg.path.clone();
        tokio::task::spawn_blocking(move || system::verify_microsoft_signature(&path_c))
            .await
            .map_err(|err| {
                DismError::Failed(StatusMessage::Raw(format!(
                    "Authenticode task failed: {err}"
                )))
            })?
            .map_err(|e| DismError::Failed(StatusMessage::Raw(e)))?;
    }

    let steps = build_dism_install_plan(packages, options.is_local_files)
        .map_err(|e| DismError::Failed(StatusMessage::Raw(e)))?;

    let mut restore_point_warning = None;
    if options.create_restore_point {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(DismError::Cancelled);
        }
        on_progress(InstallProgressSample {
            fraction: None,
            message: StatusMessage::CreatingRestorePoint,
            detail: None,
            technical_filename: None,
            compact_label: None,
        });
        match tokio::task::spawn_blocking(|| system::create_restore_point("FastWU Pre-Update"))
            .await
        {
            Ok(system::RestorePointOutcome::Created) => {}
            Ok(system::RestorePointOutcome::DisabledOrSkipped(msg))
            | Ok(system::RestorePointOutcome::Failed(msg)) => {
                restore_point_warning = Some(msg);
            }
            Err(err) => {
                restore_point_warning = Some(format!("Restore point task error: {err}"));
            }
        }
    }

    let total_steps = steps.len();
    let mut reboot_required = false;

    for (idx, step) in steps.iter().enumerate() {
        if step.is_checkpoint_bundle {
            logger::info(&format!(
                "Installing Checkpoint bundle via single DISM invocation on main package '{}' ({} files kept in bundle folder for DISM LocalSources).",
                step.package_path.display(),
                step.bundle_file_count
            ));
        }

        let step_label = StatusMessage::PackageHeadline {
            headline: step.update_headline.clone(),
        };
        let detail_label = step.detail.clone();
        let compact_label = step.compact_label.clone();

        let args = vec![
            "/Online".to_string(),
            "/Add-Package".to_string(),
            format!("/PackagePath:{}", step.package_path.display()),
            "/NoRestart".to_string(),
        ];

        let res = run_dism_with_progress(&args, step_label, cancel, |frac, lbl| {
            let overall = frac.map(|f| ((idx as f32) + f) / (total_steps as f32));
            on_progress(InstallProgressSample {
                fraction: overall,
                message: lbl,
                detail: Some(detail_label.clone()),
                technical_filename: Some(step.technical_filename.clone()),
                compact_label: Some(compact_label.clone()),
            });
        })
        .await?;

        match res.exit_code {
            0 => {
                logger::info(&format!(
                    "DISM installed '{}' cleanly (exit 0).",
                    step.package_path.display()
                ));
            }
            3010 => {
                reboot_required = true;
                logger::info(&format!(
                    "DISM installed '{}' (exit 3010: reboot required).",
                    step.package_path.display()
                ));
            }
            code => {
                let hex = format!("0x{:08X}", code as u32);
                logger::error(&format!(
                    "DISM failed installing '{}' (code={code} / {hex}):\n{}",
                    step.package_path.display(),
                    res.full_output
                ));
                return Err(DismError::Failed(StatusMessage::DismPackageFailed {
                    filename: step.technical_filename.clone(),
                    code,
                    hex,
                    detail: res.output_tail,
                }));
            }
        }
    }

    let total_files = packages.len();
    let cleanup_paths: Vec<PathBuf> = packages.iter().map(|p| p.path.clone()).collect();
    downloader::cleanup_cached_files(
        &cleanup_paths,
        options.auto_delete_cache && !options.is_local_files,
        options.download_only,
    );

    let summary = StatusMessage::DismInstallComplete {
        count: total_files,
        reboot_required,
        restore_warning: restore_point_warning.clone(),
    };

    Ok(DismInstallOutcome {
        installed_count: total_files,
        reboot_required,
        restore_point_warning,
        summary,
    })
}

/// Enumerates installed Windows update packages (`DISM /Get-Packages` enriched with `Win32_QuickFixEngineering`).
pub fn list_installed_packages() -> Result<Vec<InstalledPackage>, String> {
    let script = r#"
$ErrorActionPreference = 'Stop'
$qfeMap = @{}
try {
    foreach ($q in (Get-CimInstance -ClassName Win32_QuickFixEngineering -ErrorAction SilentlyContinue)) {
        if ($q.HotFixID) {
            $qfeMap[$q.HotFixID.ToUpperInvariant()] = $q
        }
    }
} catch {}

$raw = & dism.exe /Online /Get-Packages /Format:Table /English 2>&1
if ($LASTEXITCODE -ne 0) {
    throw ("DISM Get-Packages failed ($LASTEXITCODE): " + ($raw -join "`n"))
}

$list = @()
foreach ($line in $raw) {
    $t = [string]$line
    if ($t -match '^(Package_for_[^\s|]+)\s*\|\s*([^|]+)\|\s*([^|]+)\|\s*(.*)$') {
        $ident = $matches[1].Trim()
        $state = $matches[2].Trim()
        $rtype = $matches[3].Trim()
        $inst = $matches[4].Trim()
        $kb = ''
        if ($ident -match '(KB\d{6,8})') {
            $kb = $matches[1].ToUpperInvariant()
        } else {
            try {
                $cbsReg = Get-ItemProperty -Path ("HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\Packages\" + $ident) -ErrorAction SilentlyContinue
                if ($cbsReg -and $cbsReg.InstallLocation -and ([string]$cbsReg.InstallLocation -match '(KB\d{6,8})')) {
                    $kb = $matches[1].ToUpperInvariant()
                }
            } catch {}
        }
        $title = $ident
        if ($kb -and $qfeMap.ContainsKey($kb)) {
            $q = $qfeMap[$kb]
            if ($q.Description) {
                $title = "$kb - $($q.Description)"
            }
            if (-not $inst -and $q.InstalledOn) {
                $inst = [string]$q.InstalledOn
            }
        } elseif ($kb) {
            $title = "$kb ($rtype)"
        }
        $list += [PSCustomObject]@{
            package_identity = $ident
            kb_id = $kb
            title = $title
            installed_on = $inst
            state = $state
        }
    }
}
if ($list.Count -eq 0) {
    Write-Output '[]'
} else {
    ConvertTo-Json -InputObject @($list) -Depth 3 -Compress
}
"#;

    let output = system::run_powershell_script_file(script)?;
    if output.exit_code != 0 {
        let details = if output.stderr.is_empty() {
            output.stdout
        } else {
            output.stderr
        };
        return Err(format!("Failed to list installed DISM packages: {details}"));
    }

    parse_installed_packages_json(&output.stdout)
}

pub fn parse_installed_packages_json(raw_stdout: &str) -> Result<Vec<InstalledPackage>, String> {
    let trimmed = raw_stdout.trim().trim_start_matches('\u{FEFF}');
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let json_start = trimmed
        .find(['[', '{'])
        .ok_or_else(|| format!("Unexpected installed packages output: {trimmed}"))?;
    let val: Value = serde_json::from_str(&trimmed[json_start..])
        .map_err(|err| format!("Failed parsing installed packages JSON: {err}"))?;

    let raw: Vec<RawInstalledPkg> = match val {
        Value::Array(_) => serde_json::from_value(val)
            .map_err(|err| format!("Failed decoding installed packages array: {err}"))?,
        Value::Object(_) => vec![serde_json::from_value(val)
            .map_err(|err| format!("Failed decoding installed package object: {err}"))?],
        _ => return Ok(Vec::new()),
    };

    let mut list: Vec<InstalledPackage> = raw
        .into_iter()
        .filter(|r| !r.package_identity.trim().is_empty())
        .map(|r| InstalledPackage {
            package_identity: r.package_identity,
            kb_id: r.kb_id,
            title: r.title,
            installed_on: r.installed_on,
            state: r.state,
        })
        .collect();
    list.reverse();
    Ok(list)
}

pub async fn uninstall_package_via_dism<F>(
    package_identity: &str,
    create_restore_point: bool,
    cancel: Option<&Arc<TaskCancelToken>>,
    mut on_progress: F,
) -> Result<DismInstallOutcome, DismError>
where
    F: FnMut(Option<f32>, StatusMessage) + Send,
{
    let _sleep_guard = system::SleepGuard::acquire();

    let mut restore_point_warning = None;
    if create_restore_point {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(DismError::Cancelled);
        }
        on_progress(None, StatusMessage::CreatingRestorePoint);
        match tokio::task::spawn_blocking(|| system::create_restore_point("FastWU Pre-Uninstall"))
            .await
        {
            Ok(system::RestorePointOutcome::Created) => {}
            Ok(system::RestorePointOutcome::DisabledOrSkipped(msg))
            | Ok(system::RestorePointOutcome::Failed(msg)) => {
                restore_point_warning = Some(msg);
            }
            Err(err) => {
                restore_point_warning = Some(format!("Restore point task error: {err}"));
            }
        }
    }

    let args = vec![
        "/Online".to_string(),
        "/Remove-Package".to_string(),
        format!("/PackageName:{package_identity}"),
        "/NoRestart".to_string(),
    ];
    let label = StatusMessage::UninstallingPackage {
        package: package_identity.to_string(),
    };
    let res = run_dism_with_progress(&args, label, cancel, on_progress).await?;

    match res.exit_code {
        0 => Ok(DismInstallOutcome {
            installed_count: 1,
            reboot_required: false,
            restore_point_warning,
            summary: StatusMessage::DismUninstallComplete {
                package: package_identity.to_string(),
                reboot_required: false,
            },
        }),
        3010 => Ok(DismInstallOutcome {
            installed_count: 1,
            reboot_required: true,
            restore_point_warning,
            summary: StatusMessage::DismUninstallComplete {
                package: package_identity.to_string(),
                reboot_required: true,
            },
        }),
        code => {
            let hex = format!("0x{:08X}", code as u32);
            logger::error(&format!(
                "DISM uninstall failed for '{package_identity}' (code={code} / {hex}):\n{}",
                res.full_output
            ));
            Err(DismError::Failed(StatusMessage::DismUninstallFailed {
                package: package_identity.to_string(),
                code,
                hex,
                detail: res.output_tail,
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_dism_percentage_handles_dot_and_comma_locales() {
        assert_eq!(parse_dism_percentage("[==========================100.0%==========================]"), Some(1.0));
        assert!((parse_dism_percentage("[====       24.5%       ]").unwrap() - 0.245).abs() < 0.001);
        assert!((parse_dism_percentage("Обработка: 42,8%").unwrap() - 0.428).abs() < 0.001);
        assert!((parse_dism_percentage("12.0%\r[=== 34.5% ===]").unwrap() - 0.345).abs() < 0.001);
        assert!(parse_dism_percentage("The operation completed successfully.").is_none());
    }

    #[test]
    fn parse_installed_packages_json_handles_single_and_array() {
        let single = r#"{"package_identity":"Package_for_RollupFix~31bf3856ad364e35~amd64~~26100.2033","kb_id":"KB5044285","title":"KB5044285 - Security Update","installed_on":"11/12/2026","state":"Installed"}"#;
        let parsed = parse_installed_packages_json(single).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].kb_id, "KB5044285");
    }

    #[test]
    fn summarize_dism_error_output_strips_progress_bars_and_hotpatch_chatter() {
        let stdout_lines = vec![
            "Система DISM".to_string(),
            "Версия: 10.0.26100.9549".to_string(),
            "[===========================63.0%====                      ]".to_string(),
            "[==========================100.0%==========================]".to_string(),
            "[==========================100.0%==========================]".to_string(),
            "HOTPATCHUTIL 35 GetSystemReadyForHotPatchStatus --> called".to_string(),
            "HOTPATCHUTIL 952 IsProcessElevated --> Elevated".to_string(),
            "Произошла ошибка - \"windows11.0-kb5132057-x64.msu\" Ошибка: 0x800f081f".to_string(),
            "Ошибка: 0x800f081f".to_string(),
            "Файл журнала DISM находится по адресу C:\\WINDOWS\\Logs\\DISM\\dism.log".to_string(),
        ];
        let summary = summarize_dism_error_output(&stdout_lines, "");
        assert!(!summary.contains("100.0%"));
        assert!(!summary.contains("HOTPATCHUTIL"));
        assert!(summary.contains("0x800f081f"));
        assert!(summary.contains("dism.log"));
    }

    #[test]
    fn build_dism_install_plan_invokes_dism_once_on_main_checkpoint_msu() {
        let packages = vec![
            downloader::DownloadedPackage {
                path: PathBuf::from(
                    r"C:\Cache\KB5132061\windows11.0-kb5043080-x64_953449672073f8fb99badb4cc6d5d7849b9c83e8.msu",
                ),
                update_headline: "KB5132061 — Cumulative Update Preview".to_string(),
                kb_tag: "KB5132061".to_string(),
                file_index: 1,
                file_total: 2,
                file_role: PackageFileRole::CheckpointPrerequisite,
                raw_filename:
                    "windows11.0-kb5043080-x64_953449672073f8fb99badb4cc6d5d7849b9c83e8.msu"
                        .to_string(),
                bundle_id: Some("u-kb5132061".to_string()),
            },
            downloader::DownloadedPackage {
                path: PathBuf::from(
                    r"C:\Cache\KB5132061\windows11.0-kb5132061-x64_aedc878e9e078df2ec7e2cfb98dd5b21831cdbcc.msu",
                ),
                update_headline: "KB5132061 — Cumulative Update Preview".to_string(),
                kb_tag: "KB5132061".to_string(),
                file_index: 2,
                file_total: 2,
                file_role: PackageFileRole::MainUpdate,
                raw_filename:
                    "windows11.0-kb5132061-x64_aedc878e9e078df2ec7e2cfb98dd5b21831cdbcc.msu"
                        .to_string(),
                bundle_id: Some("u-kb5132061".to_string()),
            },
        ];

        let plan = build_dism_install_plan(&packages, false).unwrap();
        assert_eq!(plan.len(), 1);
        assert!(plan[0].is_checkpoint_bundle);
        assert_eq!(plan[0].bundle_file_count, 2);
        assert!(plan[0].package_path.to_string_lossy().contains("kb5132061"));
        assert!(!plan[0].package_path.to_string_lossy().contains("kb5043080"));
    }
}
