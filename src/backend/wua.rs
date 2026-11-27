use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

use crate::backend::{
    system, CatalogEnrichState, DeliveryMethod, TaskCancelToken, UpdateCategory, UpdateItem,
    CREATE_NO_WINDOW,
};
use crate::i18n::{Language, StatusMessage};
use crate::logger;

static WUA_PS_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
pub enum WuaScanError {
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum WuaInstallError {
    Cancelled,
    Failed(StatusMessage),
}

impl WuaInstallError {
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

#[derive(Debug, Clone)]
pub struct WuaInstallResult {
    pub succeeded: usize,
    pub failed: usize,
    pub already_installed: usize,
    pub not_found: bool,
    pub reboot_required: bool,
    pub summary: StatusMessage,
    #[allow(dead_code)]
    pub error_hresult: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WuaUpdateTarget {
    pub update_id: String,
    pub is_catalog_id: bool,
    pub revision_number: Option<u32>,
    pub kb_ids: Vec<String>,
    pub title: String,
    pub is_driver_or_defender: bool,
}

impl WuaUpdateTarget {
    pub fn from_item(item: &UpdateItem) -> Self {
        let is_catalog_id = item.is_catalog_sourced();
        let clean_id = if is_catalog_id {
            String::new()
        } else {
            normalize_guid(&item.update_id)
        };
        Self {
            update_id: clean_id,
            is_catalog_id,
            revision_number: item.revision_number,
            kb_ids: item.kb_ids.clone(),
            title: item.title.clone(),
            is_driver_or_defender: matches!(
                item.category,
                UpdateCategory::Driver | UpdateCategory::Defender
            ),
        }
    }
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WuaCandidateRef {
    pub update_id: String,
    pub revision_number: u32,
    pub kb_ids: Vec<String>,
    pub title: String,
}

pub fn normalize_guid(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .trim()
        .to_ascii_lowercase()
}

/// Deterministic Rust mirror of the PowerShell WUA matching cascade used to verify target matching
/// across exact `UpdateID` + `RevisionNumber`, revised `UpdateID`, rotated Defender KBs, and titles.
#[cfg(test)]
pub fn match_wua_candidate<'a>(
    target: &WuaUpdateTarget,
    candidates: &'a [WuaCandidateRef],
) -> Option<&'a WuaCandidateRef> {
    let target_id = normalize_guid(&target.update_id);

    if !target.is_catalog_id && !target_id.is_empty() {
        if let Some(rev) = target.revision_number {
            if let Some(exact) = candidates
                .iter()
                .find(|c| normalize_guid(&c.update_id) == target_id && c.revision_number == rev)
            {
                return Some(exact);
            }
        }
        if let Some(any_rev) = candidates
            .iter()
            .filter(|c| normalize_guid(&c.update_id) == target_id)
            .max_by_key(|c| c.revision_number)
        {
            return Some(any_rev);
        }
    }

    if !target.kb_ids.is_empty() {
        let target_kbs: Vec<String> = target
            .kb_ids
            .iter()
            .map(|k| normalize_kb_id(k))
            .filter(|k| !k.is_empty())
            .collect();
        if let Some(kb_match) = candidates.iter().find(|c| {
            c.kb_ids
                .iter()
                .map(|k| normalize_kb_id(k))
                .any(|ck| target_kbs.contains(&ck))
        }) {
            return Some(kb_match);
        }
    }

    if target.is_driver_or_defender || target.is_catalog_id {
        let norm_title = target.title.trim().to_ascii_lowercase();
        if !norm_title.is_empty() {
            if let Some(title_match) = candidates
                .iter()
                .find(|c| c.title.trim().to_ascii_lowercase() == norm_title)
            {
                return Some(title_match);
            }
        }
    }

    None
}

#[derive(Debug, Deserialize)]
struct RawWuaUpdate {
    #[serde(default)]
    update_id: String,
    #[serde(default)]
    revision_number: Option<u32>,
    #[serde(default)]
    title: String,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    kb_ids: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    categories: Vec<String>,
    #[serde(default)]
    min_download_size: u64,
    #[serde(default)]
    max_download_size: u64,
    #[serde(default)]
    is_mandatory: bool,
    #[serde(default)]
    is_hidden: bool,
    #[serde(default)]
    is_downloaded: bool,
    #[serde(default)]
    support_url: Option<String>,
    #[serde(default)]
    browse_only: bool,
}

#[derive(Debug, Deserialize)]
struct RawWuaInstallResponse {
    #[serde(default)]
    succeeded: usize,
    #[serde(default)]
    failed: usize,
    #[serde(default)]
    already_installed: usize,
    #[serde(default)]
    not_found: bool,
    #[serde(default)]
    reboot_required: bool,
    #[serde(default)]
    result_code: i32,
    #[serde(default)]
    hresult: Option<String>,
    #[serde(default)]
    error_detail: Option<String>,
}

fn deserialize_string_or_vec<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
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
            .filter_map(|item| item.as_str().map(str::to_string))
            .filter(|s| !s.trim().is_empty())
            .collect()),
        Value::String(s) => {
            if s.trim().is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![s])
            }
        }
        _ => Ok(Vec::new()),
    }
}

pub fn build_wua_search_criteria(include_drivers: bool) -> &'static str {
    // Never add `BrowseOnly=0` so optional/preview updates remain discoverable and can be
    // revealed immediately when enabled without exclusion at the COM query layer.
    if include_drivers {
        "IsInstalled=0"
    } else {
        "IsInstalled=0 and Type='Software'"
    }
}

/// Queries the Windows Update Agent (`Microsoft.Update.Session`) for all non-installed updates
/// (Security, Cumulative, Optional/Preview, Drivers, Defender, and Hidden) in a single PowerShell call.
pub fn scan_updates() -> Result<Vec<UpdateItem>, String> {
    match scan_updates_with_options(true, true, None) {
        Ok(items) => Ok(items),
        Err(WuaScanError::Cancelled) => Err("Operation cancelled.".to_string()),
        Err(WuaScanError::Failed(msg)) => Err(msg),
    }
}

pub fn scan_updates_with_options(
    online: bool,
    include_drivers: bool,
    cancel: Option<&TaskCancelToken>,
) -> Result<Vec<UpdateItem>, WuaScanError> {
    let online_lit = if online { "$true" } else { "$false" };
    let criteria = build_wua_search_criteria(include_drivers);

    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$session = New-Object -ComObject Microsoft.Update.Session
$searcher = $session.CreateUpdateSearcher()
$searcher.Online = {online_lit}
$result = $searcher.Search("{criteria}")
$items = [System.Collections.Generic.List[object]]::new()
foreach ($u in $result.Updates) {{
    $kbs = [System.Collections.Generic.List[string]]::new()
    foreach ($kb in $u.KBArticleIDs) {{
        if ($kb) {{ $kbs.Add([string]$kb) }}
    }}
    $cats = [System.Collections.Generic.List[string]]::new()
    foreach ($c in $u.Categories) {{
        if ($c -and $c.Name) {{ $cats.Add([string]$c.Name) }}
    }}
    $sup = $null
    if ($u.SupportUrl) {{
        $sup = [string]$u.SupportUrl
    }} elseif ($u.MoreInfoUrls -and $u.MoreInfoUrls.Count -gt 0) {{
        $sup = [string]$u.MoreInfoUrls.Item(0)
    }}
    $minSize = 0
    if ($u.MinDownloadSize) {{
        $minSize = [uint64]$u.MinDownloadSize
    }}
    $maxSize = 0
    if ($u.MaxDownloadSize) {{
        $maxSize = [uint64]$u.MaxDownloadSize
    }}
    $rev = 0
    if ($null -ne $u.Identity.RevisionNumber) {{
        $rev = [int]$u.Identity.RevisionNumber
    }}
    $items.Add([PSCustomObject]@{{
        update_id = [string]$u.Identity.UpdateID
        revision_number = $rev
        title = [string]$u.Title
        kb_ids = $kbs.ToArray()
        categories = $cats.ToArray()
        min_download_size = $minSize
        max_download_size = $maxSize
        is_mandatory = [bool]$u.IsMandatory
        is_hidden = [bool]$u.IsHidden
        is_downloaded = [bool]$u.IsDownloaded
        support_url = $sup
        browse_only = [bool]$u.BrowseOnly
    }})
}}
if ($items.Count -eq 0) {{
    Write-Output '[]'
}} else {{
    ConvertTo-Json -InputObject $items.ToArray() -Depth 4 -Compress
}}
"#
    );

    let output = match system::run_powershell_script_file_cancellable(&script, cancel) {
        Ok(out) => out,
        Err(err) => {
            if cancel.is_some_and(TaskCancelToken::is_cancelled) {
                return Err(WuaScanError::Cancelled);
            }
            return Err(WuaScanError::Failed(err));
        }
    };
    if output.exit_code != 0 {
        let details = if output.stderr.is_empty() {
            output.stdout
        } else {
            output.stderr
        };
        return Err(WuaScanError::Failed(format!(
            "Windows Update Agent scan failed (exit {}): {details}",
            output.exit_code
        )));
    }

    parse_wua_scan_json(&output.stdout).map_err(WuaScanError::Failed)
}

pub fn parse_wua_scan_json(raw_stdout: &str) -> Result<Vec<UpdateItem>, String> {
    let trimmed = raw_stdout.trim().trim_start_matches('\u{FEFF}');
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let json_start = trimmed
        .find(['[', '{'])
        .ok_or_else(|| format!("Unexpected WUA output format: {trimmed}"))?;
    let json_slice = &trimmed[json_start..];

    let value: Value = serde_json::from_str(json_slice)
        .map_err(|err| format!("Failed to parse WUA JSON response: {err}"))?;

    let raw_items: Vec<RawWuaUpdate> = match value {
        Value::Array(_) => serde_json::from_value(value)
            .map_err(|err| format!("Failed to decode WUA update array: {err}"))?,
        Value::Object(_) => {
            let single: RawWuaUpdate = serde_json::from_value(value)
                .map_err(|err| format!("Failed to decode WUA update object: {err}"))?;
            vec![single]
        }
        _ => return Ok(Vec::new()),
    };

    Ok(raw_items
        .into_iter()
        .filter(|raw| !raw.update_id.trim().is_empty() && !raw.title.trim().is_empty())
        .map(convert_raw_update)
        .collect())
}

fn convert_raw_update(raw: RawWuaUpdate) -> UpdateItem {
    let kb_ids: Vec<String> = raw
        .kb_ids
        .into_iter()
        .map(|kb| normalize_kb_id(&kb))
        .filter(|kb| !kb.is_empty())
        .collect();

    let category = classify_update(&raw.title, &raw.categories, raw.browse_only);
    let delivery_method = determine_delivery_method(category, &kb_ids);
    let support_url = raw
        .support_url
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty());

    UpdateItem {
        update_id: raw.update_id,
        revision_number: raw.revision_number,
        title: raw.title,
        kb_ids,
        category,
        min_download_size: raw.min_download_size,
        max_download_size: raw.max_download_size,
        catalog_size_bytes: None,
        is_mandatory: raw.is_mandatory,
        is_hidden: raw.is_hidden,
        is_downloaded: raw.is_downloaded,
        support_url,
        delivery_method,
        catalog_id: None,
        catalog_files: Vec::new(),
        catalog_enrich_state: CatalogEnrichState::Idle,
        selected: false,
    }
}

pub fn normalize_kb_id(raw: &str) -> String {
    let clean = raw.trim().to_ascii_uppercase();
    if clean.is_empty() {
        String::new()
    } else if clean.starts_with("KB") {
        clean
    } else if clean.chars().all(|c| c.is_ascii_digit()) {
        format!("KB{clean}")
    } else {
        clean
    }
}

pub fn classify_update(title: &str, categories: &[String], browse_only: bool) -> UpdateCategory {
    let mut combined = title.to_ascii_lowercase();
    for cat in categories {
        combined.push(' ');
        combined.push_str(&cat.to_ascii_lowercase());
    }

    if combined.contains("defender")
        || combined.contains("security intelligence")
        || combined.contains("antivirus")
        || combined.contains("definition update")
    {
        UpdateCategory::Defender
    } else if combined.contains("driver") {
        UpdateCategory::Driver
    } else if combined.contains("preview")
        || combined.contains("optional")
        || combined.contains("предварительн")
        || combined.contains("необязательн")
        || browse_only
    {
        UpdateCategory::Preview
    } else if combined.contains("cumulative") || combined.contains("quality update") {
        UpdateCategory::Cumulative
    } else if combined.contains("security") || combined.contains("critical") {
        UpdateCategory::Security
    } else {
        UpdateCategory::Other
    }
}

pub fn determine_delivery_method(category: UpdateCategory, kb_ids: &[String]) -> DeliveryMethod {
    match category {
        UpdateCategory::Defender | UpdateCategory::Driver => DeliveryMethod::Wua,
        _ if kb_ids.is_empty() => DeliveryMethod::Wua,
        _ => DeliveryMethod::CatalogDism,
    }
}

pub fn is_visible_for_settings(
    item: &UpdateItem,
    include_defender: bool,
    include_drivers: bool,
    include_optional_preview: bool,
) -> bool {
    if item.is_hidden {
        return false;
    }
    match item.category {
        UpdateCategory::Defender => include_defender,
        UpdateCategory::Driver => include_drivers,
        UpdateCategory::Preview => include_optional_preview,
        UpdateCategory::Security | UpdateCategory::Cumulative | UpdateCategory::Other => true,
    }
}

/// Sets `IsHidden` on a WUA update matching `update_id` (`wushowhide` behavior).
/// Checks offline WUA store first (`<1s`), falling back to an online search if needed.
pub fn set_update_hidden(update_id: &str, hide: bool) -> Result<(), String> {
    let escaped_id = system::escape_ps_single_quoted(&normalize_guid(update_id));
    let bool_lit = if hide { "$true" } else { "$false" };

    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$targetId = '{escaped_id}'
$session = New-Object -ComObject Microsoft.Update.Session
$searcher = $session.CreateUpdateSearcher()
$found = $false
foreach ($isOnline in @($false, $true)) {{
    $searcher.Online = $isOnline
    if (-not $isOnline) {{
        $res = $searcher.Search("UpdateID='$targetId'")
        if ($res.Updates.Count -eq 0) {{
            $res = $searcher.Search("IsInstalled=0")
        }}
    }} else {{
        $res = $searcher.Search("IsInstalled=0")
    }}
    foreach ($u in $res.Updates) {{
        $uid = ([string]$u.Identity.UpdateID).Trim().Trim('{{','}}').ToLowerInvariant()
        if ($uid -eq $targetId) {{
            $u.IsHidden = {bool_lit}
            $found = $true
            break
        }}
    }}
    if ($found) {{ break }}
}}
if ($found) {{
    Write-Output 'OK'
}} else {{
    Write-Output 'NOT_FOUND'
}}
"#
    );

    let output = system::run_powershell_script_file(&script)?;
    if output.exit_code != 0 {
        let details = if output.stderr.is_empty() {
            output.stdout
        } else {
            output.stderr
        };
        return Err(format!("Failed to update hidden state via WUA: {details}"));
    }

    if output.stdout.lines().last().unwrap_or("").trim() == "OK" {
        logger::info(&format!("Set WUA IsHidden={hide} for '{update_id}'."));
        Ok(())
    } else {
        Err(format!(
            "Update '{update_id}' was not found in active WUA results."
        ))
    }
}

/// Read-only verification helper for `--live-audit`: verifies that WUA update targets resolve
/// cleanly against the local WUA store (`Online = $false`) without downloading or installing anything.
pub fn verify_wua_targets_readonly(targets: &[WuaUpdateTarget]) -> Result<(usize, usize), String> {
    if targets.is_empty() {
        return Ok((0, 0));
    }

    let targets_json = serde_json::to_string(targets)
        .map_err(|err| format!("Failed serializing WUA targets: {err}"))?;
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$targetsJson = @'
{targets_json}
'@
$targets = ConvertFrom-Json -InputObject $targetsJson
if ($targets -isnot [System.Array]) {{ $targets = @($targets) }}

$session = New-Object -ComObject Microsoft.Update.Session
$searcher = $session.CreateUpdateSearcher()
$searcher.Online = $false
$cached = $searcher.Search("IsInstalled=0")

function Norm-Guid([string]$g) {{
    if (-not $g) {{ return '' }}
    return $g.Trim().Trim('{{','}}').ToLowerInvariant()
}}

$matched = 0
foreach ($t in $targets) {{
    $found = $false
    $wantId = Norm-Guid([string]$t.update_id)
    if ($wantId) {{
        foreach ($u in $cached.Updates) {{
            if ((Norm-Guid([string]$u.Identity.UpdateID)) -eq $wantId) {{
                $found = $true
                break
            }}
        }}
    }}
    if (-not $found -and $t.kb_ids) {{
        foreach ($u in $cached.Updates) {{
            foreach ($kb in $u.KBArticleIDs) {{
                $normKb = 'KB' + ([string]$kb).Trim().ToUpperInvariant().TrimStart('K','B')
                if ($t.kb_ids -contains $normKb) {{ $found = $true; break }}
            }}
            if ($found) {{ break }}
        }}
    }}
    if (-not $found -and $t.title) {{
        $wantTitle = ([string]$t.title).Trim().ToLowerInvariant()
        foreach ($u in $cached.Updates) {{
            if (([string]$u.Title).Trim().ToLowerInvariant() -eq $wantTitle) {{
                $found = $true
                break
            }}
        }}
    }}
    if ($found) {{ $matched++ }}
}}
[PSCustomObject]@{{ total = $targets.Count; matched = $matched }} | ConvertTo-Json -Compress
"#
    );

    let output = system::run_powershell_script_file(&script)?;
    if output.exit_code != 0 {
        return Err(format!("Read-only WUA check failed: {}", output.stderr));
    }
    let val: Value = serde_json::from_str(output.stdout.trim().trim_start_matches('\u{FEFF}'))
        .map_err(|err| format!("Failed parsing read-only WUA check JSON: {err}"))?;
    let total = val.get("total").and_then(Value::as_u64).unwrap_or(0) as usize;
    let matched = val.get("matched").and_then(Value::as_u64).unwrap_or(0) as usize;
    Ok((matched, total))
}

struct AsyncTempScriptGuard {
    path: std::path::PathBuf,
}

impl Drop for AsyncTempScriptGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Downloads and installs explicitly selected WUA updates via Windows Update COM API with
/// resilient matching (`UpdateID` + `RevisionNumber` -> `UpdateID` -> `KBArticleID` -> `Title`),
/// live step-by-step progress streaming, and `TaskCancelToken` cancellation.
pub async fn install_wua_updates_with_progress<F>(
    targets: &[WuaUpdateTarget],
    cancel: Option<&Arc<TaskCancelToken>>,
    mut on_progress: F,
) -> Result<WuaInstallResult, WuaInstallError>
where
    F: FnMut(Option<f32>, StatusMessage) + Send,
{
    if targets.is_empty() {
        return Err(WuaInstallError::Failed(StatusMessage::WuaUpdatesNotFound));
    }
    if cancel.is_some_and(|c| c.is_cancelled()) {
        return Err(WuaInstallError::Cancelled);
    }

    let _sleep_guard = system::SleepGuard::acquire();
    on_progress(
        Some(0.05),
        StatusMessage::WuaMatchingUpdates {
            count: targets.len(),
        },
    );

    let targets_json = serde_json::to_string(targets).map_err(|err| {
        WuaInstallError::Failed(StatusMessage::WuaActionFailed {
            detail: format!("Failed serializing WUA targets: {err}"),
        })
    })?;

    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$targetsJson = @'
{targets_json}
'@
$targets = ConvertFrom-Json -InputObject $targetsJson
if ($targets -isnot [System.Array]) {{ $targets = @($targets) }}

function Norm-Guid([string]$g) {{
    if (-not $g) {{ return '' }}
    return $g.Trim().Trim('{{','}}').ToLowerInvariant()
}}

function Norm-Kb([string]$k) {{
    if (-not $k) {{ return '' }}
    $u = $k.Trim().ToUpperInvariant()
    if ($u.StartsWith('KB')) {{ return $u }}
    return ('KB' + $u)
}}

function Match-TargetInPool($target, $pool) {{
    $wantId = Norm-Guid([string]$target.update_id)
    if ((-not [bool]$target.is_catalog_id) -and $wantId) {{
        if ($null -ne $target.revision_number) {{
            $wantRev = [int]$target.revision_number
            foreach ($u in $pool) {{
                if ((Norm-Guid([string]$u.Identity.UpdateID)) -eq $wantId -and ([int]$u.Identity.RevisionNumber) -eq $wantRev) {{
                    return $u
                }}
            }}
        }}
        $best = $null
        $bestRev = -1
        foreach ($u in $pool) {{
            if ((Norm-Guid([string]$u.Identity.UpdateID)) -eq $wantId) {{
                $rev = [int]$u.Identity.RevisionNumber
                if ($rev -gt $bestRev) {{ $best = $u; $bestRev = $rev }}
            }}
        }}
        if ($null -ne $best) {{ return $best }}
    }}

    if ($target.kb_ids -and $target.kb_ids.Count -gt 0) {{
        $wantedKbs = @()
        foreach ($k in $target.kb_ids) {{
            $nk = Norm-Kb([string]$k)
            if ($nk) {{ $wantedKbs += $nk }}
        }}
        foreach ($u in $pool) {{
            foreach ($uk in $u.KBArticleIDs) {{
                if ($wantedKbs -contains (Norm-Kb([string]$uk))) {{
                    return $u
                }}
            }}
        }}
    }}

    if ([bool]$target.is_driver_or_defender -or [bool]$target.is_catalog_id) {{
        $wantTitle = ([string]$target.title).Trim().ToLowerInvariant()
        if ($wantTitle) {{
            foreach ($u in $pool) {{
                if (([string]$u.Title).Trim().ToLowerInvariant() -eq $wantTitle) {{
                    return $u
                }}
            }}
        }}
    }}
    return $null
}}

Write-Output 'PROGRESS|matching'
[Console]::Out.Flush()

$session = New-Object -ComObject Microsoft.Update.Session
$searcher = $session.CreateUpdateSearcher()
$matchedList = [System.Collections.Generic.List[object]]::new()
$seenKeys = [System.Collections.Generic.HashSet[string]]::new()
$unresolved = [System.Collections.Generic.List[object]]::new()
$alreadyInstalled = 0

# Pass 1: Fast offline WUA cache lookup via UpdateID first, then offline IsInstalled=0 pool.
$searcher.Online = $false
$offlinePool = $null
foreach ($t in $targets) {{
    $picked = $null
    $wantId = Norm-Guid([string]$t.update_id)
    if ((-not [bool]$t.is_catalog_id) -and $wantId) {{
        try {{
            $idRes = $searcher.Search("UpdateID='$wantId'")
            if ($idRes.Updates.Count -gt 0) {{
                $anyInstalled = $false
                $uninstalledPool = @()
                foreach ($u in $idRes.Updates) {{
                    if ([bool]$u.IsInstalled) {{
                        $anyInstalled = $true
                    }} else {{
                        $uninstalledPool += $u
                    }}
                }}
                if ($uninstalledPool.Count -gt 0) {{
                    $picked = Match-TargetInPool $t $uninstalledPool
                }} elseif ($anyInstalled) {{
                    $alreadyInstalled++
                    continue
                }}
            }}
        }} catch {{}}
    }}
    if ($null -eq $picked) {{
        if ($null -eq $offlinePool) {{
            try {{
                $offlineRes = $searcher.Search("IsInstalled=0")
                $offlinePool = @($offlineRes.Updates)
            }} catch {{
                $offlinePool = @()
            }}
        }}
        $picked = Match-TargetInPool $t $offlinePool
    }}
    if ($null -ne $picked) {{
        $key = (Norm-Guid([string]$picked.Identity.UpdateID)) + ':' + [string]$picked.Identity.RevisionNumber
        if ($seenKeys.Add($key)) {{ $matchedList.Add($picked) }}
    }} else {{
        $unresolved.Add($t)
    }}
}}

# Pass 2: Online WUA lookup only if any selected updates were not present in the local store.
if ($unresolved.Count -gt 0) {{
    $searcher.Online = $true
    $onlineRes = $searcher.Search("IsInstalled=0")
    $onlinePool = @($onlineRes.Updates)
    foreach ($t in $unresolved) {{
        $picked = Match-TargetInPool $t $onlinePool
        if ($null -ne $picked) {{
            $key = (Norm-Guid([string]$picked.Identity.UpdateID)) + ':' + [string]$picked.Identity.RevisionNumber
            if ($seenKeys.Add($key)) {{ $matchedList.Add($picked) }}
        }}
    }}
}}

if ($matchedList.Count -eq 0) {{
    $out = [PSCustomObject]@{{
        succeeded = 0
        failed = 0
        already_installed = $alreadyInstalled
        not_found = ($alreadyInstalled -eq 0)
        reboot_required = $false
        result_code = 0
        hresult = $null
        error_detail = $null
    }}
    Write-Output ('RESULT|' + (ConvertTo-Json -InputObject $out -Compress))
    exit 0
}}

$toInstall = New-Object -ComObject Microsoft.Update.UpdateColl
$dlFailed = 0
$firstErrHex = $null
$firstErrDetail = $null
$totalMatched = $matchedList.Count

for ($i = 0; $i -lt $totalMatched; $i++) {{
    $u = $matchedList[$i]
    if (-not $u.EulaAccepted) {{
        $u.AcceptEula()
    }}
    $cleanTitle = ([string]$u.Title) -replace '[\r\n|]+', ' '
    if ($u.IsDownloaded) {{
        [void]$toInstall.Add($u)
        continue
    }}

    Write-Output ("PROGRESS|downloading|{{0}}|{{1}}|{{2}}" -f ($i + 1), $totalMatched, $cleanTitle)
    [Console]::Out.Flush()

    $singleColl = New-Object -ComObject Microsoft.Update.UpdateColl
    [void]$singleColl.Add($u)
    $downloader = $session.CreateUpdateDownloader()
    $downloader.Updates = $singleColl
    $dlRes = $downloader.Download()
    $uDlRes = $dlRes.GetUpdateResult(0)
    if ($uDlRes.ResultCode -eq 2 -or $uDlRes.ResultCode -eq 3 -or $u.IsDownloaded) {{
        [void]$toInstall.Add($u)
    }} else {{
        $dlFailed++
        if (-not $firstErrHex) {{
            $hrVal = if ($uDlRes.HResult -ne 0) {{ $uDlRes.HResult }} else {{ $dlRes.HResult }}
            if ($hrVal -ne 0) {{
                $firstErrHex = ("0x{{0:X8}}" -f ($hrVal -band 0xFFFFFFFF))
            }}
            $firstErrDetail = "Download failed for '$cleanTitle' (resultCode=$($uDlRes.ResultCode))."
        }}
    }}
}}

$succeeded = 0
$failed = $dlFailed
$rebootRequired = $false
$finalResultCode = 4

if ($toInstall.Count -gt 0) {{
    $instCount = $toInstall.Count
    for ($i = 0; $i -lt $instCount; $i++) {{
        $u = $toInstall.Item($i)
        $cleanTitle = ([string]$u.Title) -replace '[\r\n|]+', ' '
        Write-Output ("PROGRESS|installing|{{0}}|{{1}}|{{2}}" -f ($i + 1), $instCount, $cleanTitle)
        [Console]::Out.Flush()
    }}

    $installer = $session.CreateUpdateInstaller()
    $installer.Updates = $toInstall
    $instResult = $installer.Install()
    $finalResultCode = [int]$instResult.ResultCode
    $rebootRequired = [bool]$instResult.RebootRequired

    for ($i = 0; $i -lt $toInstall.Count; $i++) {{
        $r = $instResult.GetUpdateResult($i)
        if ($r.ResultCode -eq 2 -or $r.ResultCode -eq 3) {{
            $succeeded++
        }} else {{
            $failed++
            if (-not $firstErrHex -and $r.HResult -ne 0) {{
                $firstErrHex = ("0x{{0:X8}}" -f ($r.HResult -band 0xFFFFFFFF))
            }}
            if (-not $firstErrDetail) {{
                $uTitle = ([string]$toInstall.Item($i).Title) -replace '[\r\n]+', ' '
                $firstErrDetail = "Install failed for '$uTitle' (resultCode=$($r.ResultCode))."
            }}
        }}
    }}
    if (-not $firstErrHex -and $instResult.HResult -ne 0) {{
        $firstErrHex = ("0x{{0:X8}}" -f ($instResult.HResult -band 0xFFFFFFFF))
    }}
}}

$out = [PSCustomObject]@{{
    succeeded = $succeeded
    failed = $failed
    already_installed = $alreadyInstalled
    not_found = $false
    reboot_required = $rebootRequired
    result_code = $finalResultCode
    hresult = $firstErrHex
    error_detail = $firstErrDetail
}}
Write-Output ('RESULT|' + (ConvertTo-Json -InputObject $out -Compress))
"#
    );

    let seq = WUA_PS_SEQ.fetch_add(1, Ordering::Relaxed);
    let script_path =
        std::env::temp_dir().join(format!("fastwu_wua_{}_{seq}.ps1", std::process::id()));

    let mut content = String::with_capacity(script.len() + 128);
    content.push('\u{FEFF}');
    content.push_str(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\r\n\
         $OutputEncoding = [System.Text.Encoding]::UTF8\r\n",
    );
    content.push_str(&script);
    content.push_str("\r\n");

    std::fs::write(&script_path, content.as_bytes()).map_err(|err| {
        WuaInstallError::Failed(StatusMessage::WuaActionFailed {
            detail: format!("Failed writing WUA PowerShell script: {err}"),
        })
    })?;
    let _guard = AsyncTempScriptGuard {
        path: script_path.clone(),
    };

    let path_str = script_path.to_string_lossy().into_owned();
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &path_str,
    ]);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|err| {
        WuaInstallError::Failed(StatusMessage::WuaActionFailed {
            detail: format!("Failed to spawn powershell.exe: {err}"),
        })
    })?;

    if let Some(tok) = cancel {
        tok.register_pid(child.id());
    }

    let err_fut = child.stderr.take().map(|mut err_stream| {
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = err_stream.read_to_end(&mut buf).await;
            String::from_utf8_lossy(&buf).trim().to_string()
        })
    });

    let mut result_json_line: Option<String> = None;
    let mut non_progress_lines: Vec<String> = Vec::new();

    if let Some(out_stream) = child.stdout.take() {
        let mut lines = BufReader::new(out_stream).lines();
        loop {
            let next_res = if let Some(tok) = cancel {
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
                        return Err(WuaInstallError::Cancelled);
                    }
                    res = lines.next_line() => res,
                }
            } else {
                lines.next_line().await
            };

            match next_res {
                Ok(Some(raw_line)) => {
                    let line = raw_line.trim().trim_start_matches('\u{FEFF}');
                    if line.is_empty() {
                        continue;
                    }
                    if let Some(rest) = line.strip_prefix("PROGRESS|") {
                        let mut parts = rest.splitn(4, '|');
                        match parts.next() {
                            Some("matching") => {
                                on_progress(
                                    Some(0.08),
                                    StatusMessage::WuaMatchingUpdates {
                                        count: targets.len(),
                                    },
                                );
                            }
                            Some("downloading") => {
                                let idx: usize =
                                    parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
                                let total = parts
                                    .next()
                                    .and_then(|s| s.parse::<usize>().ok())
                                    .unwrap_or(1)
                                    .max(1);
                                let title = parts.next().unwrap_or("").trim().to_string();
                                let frac: f32 =
                                    0.10 + 0.40 * ((idx.saturating_sub(1)) as f32 / total as f32);
                                on_progress(
                                    Some(frac.clamp(0.10, 0.48)),
                                    StatusMessage::WuaDownloadingUpdate {
                                        index: idx,
                                        total,
                                        title,
                                    },
                                );
                            }
                            Some("installing") => {
                                let idx: usize =
                                    parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
                                let total = parts
                                    .next()
                                    .and_then(|s| s.parse::<usize>().ok())
                                    .unwrap_or(1)
                                    .max(1);
                                let title = parts.next().unwrap_or("").trim().to_string();
                                let frac: f32 =
                                    0.50 + 0.45 * ((idx.saturating_sub(1)) as f32 / total as f32);
                                on_progress(
                                    Some(frac.clamp(0.50, 0.95)),
                                    StatusMessage::WuaInstallingUpdate {
                                        index: idx,
                                        total,
                                        title,
                                    },
                                );
                            }
                            _ => {}
                        }
                    } else if let Some(json_part) = line.strip_prefix("RESULT|") {
                        result_json_line = Some(json_part.trim().to_string());
                    } else {
                        non_progress_lines.push(line.to_string());
                    }
                }
                Ok(None) => break,
                Err(_) => break,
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
                return Err(WuaInstallError::Cancelled);
            }
            res = child.wait() => {
                tok.clear_pid();
                res.map_err(|err| {
                    WuaInstallError::Failed(StatusMessage::WuaActionFailed {
                        detail: format!("Failed waiting for WUA PowerShell process: {err}"),
                    })
                })?
            }
        }
    } else {
        child.wait().await.map_err(|err| {
            WuaInstallError::Failed(StatusMessage::WuaActionFailed {
                detail: format!("Failed waiting for WUA PowerShell process: {err}"),
            })
        })?
    };

    let stderr_text = if let Some(fut) = err_fut {
        fut.await.unwrap_or_default()
    } else {
        String::new()
    };

    if !status.success() {
        let full_err = if stderr_text.is_empty() {
            non_progress_lines.join("\n")
        } else {
            stderr_text.clone()
        };
        logger::error(&format!("WUA installation failed (exit {:?}): {full_err}", status.code()));
        let concise = full_err
            .lines()
            .next()
            .unwrap_or("Unknown PowerShell error")
            .trim()
            .to_string();
        return Err(WuaInstallError::Failed(StatusMessage::WuaActionFailed {
            detail: concise,
        }));
    }

    let json_payload = result_json_line.ok_or_else(|| {
        let extra = non_progress_lines.join(" ");
        WuaInstallError::Failed(StatusMessage::WuaActionFailed {
            detail: format!("Unexpected WUA installer output: {extra}"),
        })
    })?;

    let parsed: RawWuaInstallResponse = serde_json::from_str(&json_payload).map_err(|err| {
        WuaInstallError::Failed(StatusMessage::WuaActionFailed {
            detail: format!("Failed parsing WUA installer JSON: {err}"),
        })
    })?;

    if parsed.not_found {
        logger::warn("Selected WUA update(s) were not offered by Windows Update Agent during installation.");
        return Ok(WuaInstallResult {
            succeeded: 0,
            failed: targets.len(),
            already_installed: 0,
            not_found: true,
            reboot_required: false,
            summary: StatusMessage::WuaUpdatesNotFound,
            error_hresult: None,
        });
    }

    if parsed.succeeded == 0 && parsed.failed == 0 && parsed.already_installed > 0 {
        return Ok(WuaInstallResult {
            succeeded: 0,
            failed: 0,
            already_installed: parsed.already_installed,
            not_found: false,
            reboot_required: false,
            summary: StatusMessage::WuaAlreadyInstalled {
                count: parsed.already_installed,
            },
            error_hresult: None,
        });
    }

    let summary = if parsed.failed == 0 {
        StatusMessage::WuaInstallComplete {
            succeeded: parsed.succeeded + parsed.already_installed,
            reboot_required: parsed.reboot_required,
        }
    } else {
        if let Some(ref detail) = parsed.error_detail {
            logger::error(&format!("WUA partial/failed detail: {detail}"));
        }
        let code_note = parsed
            .hresult
            .as_deref()
            .unwrap_or("unknown HRESULT")
            .to_string();
        StatusMessage::WuaInstallPartialFail {
            succeeded: parsed.succeeded,
            failed: parsed.failed,
            code: code_note,
            result_code: parsed.result_code,
        }
    };

    logger::info(&summary.is_english_log());
    Ok(WuaInstallResult {
        succeeded: parsed.succeeded,
        failed: parsed.failed,
        already_installed: parsed.already_installed,
        not_found: false,
        reboot_required: parsed.reboot_required,
        summary,
        error_hresult: parsed.hresult,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_wua_scan_json_handles_empty_single_object_and_array() {
        assert!(parse_wua_scan_json("").unwrap().is_empty());
        assert!(parse_wua_scan_json("[]").unwrap().is_empty());

        let single = r#"{"update_id":"abc-1","revision_number":2,"title":"Security Intelligence Update for Microsoft Defender Antivirus - KB2267602","kb_ids":"2267602","categories":"Definition Updates","min_download_size":512,"max_download_size":1024,"is_mandatory":false,"is_hidden":false,"is_downloaded":false,"support_url":null,"browse_only":false}"#;
        let items = parse_wua_scan_json(single).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].category, UpdateCategory::Defender);
        assert_eq!(items[0].delivery_method, DeliveryMethod::Wua);
        assert_eq!(items[0].revision_number, Some(2));
        assert_eq!(items[0].kb_ids, vec!["KB2267602"]);
        assert_eq!(items[0].display_size_bytes(), Some(512));

        let array = r#"[{"update_id":"abc-2","revision_number":1,"title":"2026-11 Cumulative Update for Windows 11 Version 24H2 for x64-based Systems (KB5044285)","kb_ids":["5044285"],"categories":["Security Updates"],"min_download_size":650000000,"max_download_size":97216585728,"is_mandatory":false,"is_hidden":false,"is_downloaded":false,"support_url":"https://support.microsoft.com/help/5044285","browse_only":false}]"#;
        let arr_items = parse_wua_scan_json(array).unwrap();
        assert_eq!(arr_items.len(), 1);
        assert_eq!(arr_items[0].category, UpdateCategory::Cumulative);
        assert_eq!(arr_items[0].delivery_method, DeliveryMethod::CatalogDism);
        // Prefers sane min_download_size over inflated 90.54 GB MaxDownloadSize
        assert_eq!(arr_items[0].display_size_bytes(), Some(650_000_000));
    }

    #[test]
    fn inflated_wua_size_and_driver_support_links_handled_cleanly() {
        let item = UpdateItem {
            update_id: "drv-1".to_string(),
            revision_number: Some(1),
            title: "Intel - Net - 23.10.0.8".to_string(),
            kb_ids: Vec::new(),
            category: UpdateCategory::Driver,
            min_download_size: 0,
            max_download_size: 97_216_585_728, // ~90.54 GB inflated WUA report
            catalog_size_bytes: None,
            is_mandatory: false,
            is_hidden: false,
            is_downloaded: false,
            support_url: Some("https://winqual.microsoft.com/".to_string()),
            delivery_method: DeliveryMethod::Wua,
            catalog_id: None,
            catalog_files: Vec::new(),
            catalog_enrich_state: CatalogEnrichState::Idle,
            selected: false,
        };
        assert_eq!(item.display_size_bytes(), None);
        assert_eq!(item.support_link(), None);
    }

    #[test]
    fn visibility_filters_respect_settings_and_hidden_flag() {
        let mut item = UpdateItem {
            update_id: "id-1".to_string(),
            revision_number: Some(1),
            title: "Preview Update".to_string(),
            kb_ids: vec!["KB5044380".to_string()],
            category: UpdateCategory::Preview,
            min_download_size: 0,
            max_download_size: 100,
            catalog_size_bytes: None,
            is_mandatory: false,
            is_hidden: false,
            is_downloaded: false,
            support_url: None,
            delivery_method: DeliveryMethod::CatalogDism,
            catalog_id: None,
            catalog_files: Vec::new(),
            catalog_enrich_state: CatalogEnrichState::Idle,
            selected: false,
        };

        assert!(!is_visible_for_settings(&item, true, true, false));
        assert!(is_visible_for_settings(&item, true, true, true));

        item.is_hidden = true;
        assert!(!is_visible_for_settings(&item, true, true, true));
    }

    #[test]
    fn build_wua_search_criteria_filters_drivers_and_never_excludes_browse_only() {
        assert_eq!(build_wua_search_criteria(true), "IsInstalled=0");
        assert_eq!(
            build_wua_search_criteria(false),
            "IsInstalled=0 and Type='Software'"
        );
        assert!(!build_wua_search_criteria(true).contains("BrowseOnly=0"));
        assert!(!build_wua_search_criteria(false).contains("BrowseOnly=0"));

        let raw_preview = r#"{"update_id":"prev-1","revision_number":1,"title":"2026-11 Cumulative Update for Windows 11","kb_ids":"5132057","categories":"Updates","min_download_size":500,"max_download_size":900,"is_mandatory":false,"is_hidden":false,"is_downloaded":false,"support_url":null,"browse_only":true}"#;
        let parsed = parse_wua_scan_json(raw_preview).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].category, UpdateCategory::Preview);
        assert!(is_visible_for_settings(&parsed[0], false, false, true));
        assert!(!is_visible_for_settings(&parsed[0], true, true, false));
    }

    #[test]
    fn match_wua_candidate_handles_guid_revisions_rotated_defender_kb_and_driver_titles() {
        let candidates = vec![
            WuaCandidateRef {
                update_id: "11111111-2222-3333-4444-555555555555".to_string(),
                revision_number: 2,
                kb_ids: vec!["2267602".to_string()],
                title: "Security Intelligence Update for Microsoft Defender Antivirus - KB2267602 (Version 1.421.100.0)".to_string(),
            },
            WuaCandidateRef {
                update_id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string(),
                revision_number: 3,
                kb_ids: Vec::new(),
                title: "Intel Corporation - Net - 23.80.1.3".to_string(),
            },
        ];

        // 1. Exact GUID match with brace/uppercase tolerance
        let drv_target = WuaUpdateTarget {
            update_id: "{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}".to_string(),
            is_catalog_id: false,
            revision_number: Some(3),
            kb_ids: Vec::new(),
            title: "Intel Corporation - Net - 23.80.1.3".to_string(),
            is_driver_or_defender: true,
        };
        assert_eq!(
            match_wua_candidate(&drv_target, &candidates).unwrap().revision_number,
            3
        );

        // 2. Rotated Defender GUID falls back to KB2267602 match cleanly
        let rotated_defender = WuaUpdateTarget {
            update_id: "99999999-9999-9999-9999-999999999999".to_string(),
            is_catalog_id: false,
            revision_number: Some(1),
            kb_ids: vec!["KB2267602".to_string()],
            title: "Security Intelligence Update for Microsoft Defender Antivirus - KB2267602 (Version 1.421.95.0)".to_string(),
            is_driver_or_defender: true,
        };
        assert_eq!(
            match_wua_candidate(&rotated_defender, &candidates).unwrap().update_id,
            "11111111-2222-3333-4444-555555555555"
        );

        // 3. Driver title match when UpdateID changed
        let driver_title_only = WuaUpdateTarget {
            update_id: "00000000-0000-0000-0000-000000000000".to_string(),
            is_catalog_id: false,
            revision_number: None,
            kb_ids: Vec::new(),
            title: "intel corporation - net - 23.80.1.3".to_string(),
            is_driver_or_defender: true,
        };
        assert_eq!(
            match_wua_candidate(&driver_title_only, &candidates).unwrap().update_id,
            "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"
        );
    }
}
