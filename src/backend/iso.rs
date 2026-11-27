use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use scraper::{Html, Selector};
use serde_json::Value;
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

use crate::backend::downloader::{
    self, DownloadControl, DownloadError, DownloadJobConfig, DownloadProgressSample,
};
use crate::backend::{system, OsMetadata};
use crate::config::{self, DownloadEngine};
use crate::i18n::StatusMessage;
use crate::logger;

const MS_DOWNLOAD_PROFILE_ID: &str = "606624d44113";
const MS_DOWNLOAD_ORG_ID: &str = "y6jn8c31";
const MS_TAGS_URL: &str = "https://vlscppe.microsoft.com/tags";
const MS_SKU_INFO_URL: &str =
    "https://www.microsoft.com/software-download-connector/api/getskuinformationbyproductedition";
const MS_DOWNLOAD_LINKS_URL: &str =
    "https://www.microsoft.com/software-download-connector/api/GetProductDownloadLinksBySku";
const FIDO_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.4 Safari/605.1.15";

static SESSION_UUID_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
pub struct IsoSystemProfile {
    pub ui_language: String,
    pub os_family: String,
    pub edition_id: String,
    pub arch: String,
    pub official_page_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FidoSkuMatch {
    pub sku_id: String,
    pub language: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedIsoLink {
    pub url: String,
    pub filename: String,
    pub matched_language: String,
    pub edition_id: String,
    pub sku_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IsoResolveError {
    SessionBlocked { code: String },
    Failed(String),
}

impl IsoResolveError {
    pub fn to_status_message(&self) -> StatusMessage {
        match self {
            Self::SessionBlocked { code } => StatusMessage::IsoSessionBlocked { code: code.clone() },
            Self::Failed(detail) => StatusMessage::IsoResolutionFailed {
                detail: detail.clone(),
            },
        }
    }
}

fn detect_ui_language_from_registry() -> String {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(desktop) = hkcu.open_subkey(r"Control Panel\Desktop") {
        if let Ok(langs) = desktop.get_value::<Vec<String>, _>("PreferredUILanguages") {
            if let Some(first) = langs.into_iter().find(|s| !s.trim().is_empty()) {
                return first.trim().to_string();
            }
        }
    }
    if let Ok(intl) = hkcu.open_subkey(r"Control Panel\International") {
        if let Ok(locale) = intl.get_value::<String, _>("LocaleName") {
            let trimmed = locale.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    "en-US".to_string()
}

pub fn portal_url_for_os(is_win11: bool, arch: &str) -> &'static str {
    if is_win11 {
        if arch.eq_ignore_ascii_case("arm64") {
            "https://www.microsoft.com/software-download/windows11arm64"
        } else {
            "https://www.microsoft.com/software-download/windows11"
        }
    } else {
        "https://www.microsoft.com/software-download/windows10ISO"
    }
}

pub fn detect_iso_system_profile(os_info: &OsMetadata) -> IsoSystemProfile {
    let ui_language = detect_ui_language_from_registry();
    let is_win11 = os_info.is_windows_11();
    let os_family = if is_win11 {
        "Windows 11".to_string()
    } else {
        "Windows 10".to_string()
    };

    IsoSystemProfile {
        ui_language,
        os_family,
        edition_id: os_info.edition_id.clone(),
        arch: os_info.arch.clone(),
        official_page_url: portal_url_for_os(is_win11, &os_info.arch).to_string(),
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

pub fn generate_session_uuid() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    let seq = SESSION_UUID_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id() as u64;
    let hi = splitmix64(nanos ^ (seq << 16) ^ pid);
    let lo = splitmix64(nanos.wrapping_mul(0x517C_C1B7_2722_0A95) ^ seq ^ (pid << 32));

    let b = ((hi >> 16) & 0xFFFF) as u16;
    let a = (hi >> 32) as u32;
    let c = ((hi & 0x0FFF) as u16) | 0x4000;
    let d = (((lo >> 48) as u16) & 0x3FFF) | 0x8000;
    let e = lo & 0xFFFF_FFFF_FFFF;

    format!("{a:08x}-{b:04x}-{c:04x}-{d:04x}-{e:012x}")
}

fn build_fido_http_client(proxy_url: &str) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .user_agent(FIDO_USER_AGENT);

    let trimmed = proxy_url.trim();
    if !trimmed.is_empty() {
        let safe = config::sanitize_url(trimmed);
        let proxy = reqwest::Proxy::all(trimmed)
            .map_err(|err| format!("Invalid proxy URL ({safe}): {err}"))?;
        builder = builder.proxy(proxy);
    }

    builder
        .build()
        .map_err(|err| format!("Failed to construct HTTP client: {err}"))
}

pub fn detect_ms_block_code(text: &str) -> Option<String> {
    if let Some(pos) = text.find("715-") {
        let tail = &text[pos..];
        let end = tail[4..]
            .find(|c: char| !c.is_ascii_digit())
            .map(|i| 4 + i)
            .unwrap_or(tail.len());
        if end > 4 {
            return Some(tail[..end].to_string());
        }
    }
    let lower = text.to_ascii_lowercase();
    if lower.contains("sentinel") || lower.contains("rejected this request") || lower.contains("error 715") {
        return Some("715-123130".to_string());
    }
    None
}

pub fn parse_product_edition_html(
    html: &str,
    is_win11: bool,
    arch: &str,
) -> Result<String, IsoResolveError> {
    if let Some(code) = detect_ms_block_code(html) {
        return Err(IsoResolveError::SessionBlocked { code });
    }

    let doc = Html::parse_document(html);
    let sel = Selector::parse("select#product-edition option").expect("valid edition option CSS");

    let mut best: Option<(i32, String)> = None;
    for opt in doc.select(&sel) {
        let val = opt.value().attr("value").unwrap_or("").trim();
        if val.is_empty() || !val.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let label = opt
            .text()
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .to_ascii_lowercase();

        let mut score = 0i32;
        if label.contains("multi-edition") || label.contains("windows 11") || label.contains("windows 10") {
            score += 50;
        }
        if (is_win11 && label.contains("windows 11"))
            || (!is_win11 && label.contains("windows 10"))
        {
            score += 30;
        }
        if arch.eq_ignore_ascii_case("arm64") && label.contains("arm64") {
            score += 40;
        }
        if label.contains("home china") || label.contains("china") {
            score -= 60;
        }

        let replace = best.as_ref().is_none_or(|(best_score, _)| score > *best_score);
        if replace {
            best = Some((score, val.to_string()));
        }
    }

    best.map(|(_, val)| val).ok_or_else(|| {
        IsoResolveError::Failed(
            "Microsoft software download page did not expose a product edition ID.".to_string(),
        )
    })
}

pub fn locale_to_ms_language_candidates(ui_language: &str) -> Vec<&'static str> {
    let norm = ui_language.trim().replace('_', "-").to_ascii_lowercase();
    let primary = norm.split('-').next().unwrap_or("");

    match norm.as_str() {
        "ru-ru" => vec!["Russian", "Русский"],
        "en-us" => vec!["English (United States)", "English"],
        "en-gb" | "en-au" | "en-ca" | "en-in" | "en-nz" => {
            vec!["English International", "English (United States)", "English"]
        }
        "fr-ca" => vec!["French Canadian", "French"],
        "es-mx" | "es-419" => vec!["Spanish (Mexico)", "Spanish"],
        "pt-br" => vec!["Brazilian Portuguese", "Portuguese"],
        "zh-cn" | "zh-sg" | "zh-hans" => vec!["Chinese (Simplified)", "Chinese Simplified"],
        "zh-tw" | "zh-hk" | "zh-mo" | "zh-hant" => {
            vec!["Chinese (Traditional)", "Chinese Traditional"]
        }
        _ => match primary {
            "ru" => vec!["Russian", "Русский"],
            "de" => vec!["German", "Deutsch"],
            "fr" => vec!["French", "Français"],
            "es" => vec!["Spanish", "Español"],
            "pt" => vec!["Portuguese", "Brazilian Portuguese"],
            "it" => vec!["Italian", "Italiano"],
            "ja" => vec!["Japanese", "日本語"],
            "ko" => vec!["Korean", "한국어"],
            "uk" => vec!["Ukrainian", "Українська"],
            "pl" => vec!["Polish", "Polski"],
            "tr" => vec!["Turkish", "Türkçe"],
            "nl" => vec!["Dutch", "Nederlands"],
            "cs" => vec!["Czech", "Čeština"],
            "sv" => vec!["Swedish", "Svenska"],
            "fi" => vec!["Finnish", "Suomi"],
            "da" => vec!["Danish", "Dansk"],
            "nb" | "nn" | "no" => vec!["Norwegian", "Norsk"],
            "hu" => vec!["Hungarian", "Magyar"],
            "ro" => vec!["Romanian", "Română"],
            "bg" => vec!["Bulgarian", "Български"],
            "el" => vec!["Greek"],
            "he" => vec!["Hebrew"],
            "ar" => vec!["Arabic"],
            "th" => vec!["Thai"],
            _ => vec!["English (United States)", "English International", "English"],
        },
    }
}

fn check_fido_errors(val: &Value, raw_text: &str) -> Result<(), IsoResolveError> {
    if let Some(errors) = val.get("Errors").and_then(Value::as_array) {
        if !errors.is_empty() {
            let mut msgs = Vec::new();
            for err in errors {
                if let Some(v) = err.get("Value").and_then(Value::as_str) {
                    msgs.push(v.to_string());
                } else if let Some(s) = err.as_str() {
                    msgs.push(s.to_string());
                }
            }
            let joined = msgs.join("; ");
            if let Some(code) = detect_ms_block_code(&joined).or_else(|| detect_ms_block_code(raw_text)) {
                return Err(IsoResolveError::SessionBlocked { code });
            }
            return Err(IsoResolveError::Failed(if joined.is_empty() {
                "Microsoft download API returned an unspecified error.".to_string()
            } else {
                joined
            }));
        }
    }
    if let Some(code) = detect_ms_block_code(raw_text) {
        return Err(IsoResolveError::SessionBlocked { code });
    }
    Ok(())
}

pub fn parse_fido_skus_json(json_str: &str, ui_language: &str) -> Result<FidoSkuMatch, IsoResolveError> {
    let trimmed = json_str.trim().trim_start_matches('\u{FEFF}');
    let val: Value = serde_json::from_str(trimmed).map_err(|err| {
        if let Some(code) = detect_ms_block_code(trimmed) {
            IsoResolveError::SessionBlocked { code }
        } else {
            IsoResolveError::Failed(format!("Failed parsing Microsoft SKU metadata JSON: {err}"))
        }
    })?;

    check_fido_errors(&val, trimmed)?;

    let skus = val
        .get("Skus")
        .and_then(Value::as_array)
        .ok_or_else(|| IsoResolveError::Failed("Microsoft SKU response contained no Skus array.".to_string()))?;

    let parsed: Vec<FidoSkuMatch> = skus
        .iter()
        .filter_map(|sku| {
            let id = sku
                .get("Id")
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => String::new(),
                })
                .filter(|s| !s.is_empty())?;
            let language = sku
                .get("Language")
                .and_then(Value::as_str)
                .or_else(|| sku.get("LocalizedLanguage").and_then(Value::as_str))
                .unwrap_or("")
                .trim()
                .to_string();
            Some(FidoSkuMatch { sku_id: id, language })
        })
        .collect();

    if parsed.is_empty() {
        return Err(IsoResolveError::Failed(
            "No language SKUs returned by Microsoft download service.".to_string(),
        ));
    }

    let candidates = locale_to_ms_language_candidates(ui_language);
    for cand in &candidates {
        if let Some(hit) = parsed
            .iter()
            .find(|s| s.language.eq_ignore_ascii_case(cand))
        {
            return Ok(hit.clone());
        }
    }
    for cand in &candidates {
        let cand_lc = cand.to_ascii_lowercase();
        if let Some(hit) = parsed
            .iter()
            .find(|s| s.language.to_ascii_lowercase().contains(&cand_lc))
        {
            return Ok(hit.clone());
        }
    }

    // Fallback to English (United States) if host UI language has no retail ISO SKU, else first item.
    if let Some(en) = parsed
        .iter()
        .find(|s| s.language.to_ascii_lowercase().contains("english (united states)"))
        .or_else(|| parsed.iter().find(|s| s.language.to_ascii_lowercase().starts_with("english")))
    {
        return Ok(en.clone());
    }

    Ok(parsed[0].clone())
}

fn is_valid_ms_iso_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if !lower.starts_with("https://") {
        return false;
    }
    let host = lower
        .trim_start_matches("https://")
        .split(['/', '?'])
        .next()
        .unwrap_or("");
    host.ends_with(".microsoft.com") || host == "microsoft.com"
}

pub fn parse_fido_download_links_json(
    json_str: &str,
    arch: &str,
) -> Result<ResolvedIsoLink, IsoResolveError> {
    let trimmed = json_str.trim().trim_start_matches('\u{FEFF}');
    let val: Value = serde_json::from_str(trimmed).map_err(|err| {
        if let Some(code) = detect_ms_block_code(trimmed) {
            IsoResolveError::SessionBlocked { code }
        } else {
            IsoResolveError::Failed(format!("Failed parsing Microsoft download links JSON: {err}"))
        }
    })?;

    check_fido_errors(&val, trimmed)?;

    let options = val
        .get("ProductDownloadOptions")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            IsoResolveError::Failed(
                "Microsoft download links response omitted ProductDownloadOptions.".to_string(),
            )
        })?;

    let target_arch = arch.trim().to_ascii_lowercase();
    let mut best: Option<(i32, String)> = None;

    for opt in options {
        let Some(uri) = opt.get("Uri").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if !is_valid_ms_iso_url(uri) {
            continue;
        }
        let dl_type_num = opt.get("DownloadType").and_then(Value::as_i64);
        let dl_type_str = opt
            .get("DownloadType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let uri_lc = uri.to_ascii_lowercase();

        let mut score = 0i32;
        match target_arch.as_str() {
            "x64" | "amd64" => {
                if dl_type_num == Some(1) || dl_type_str.contains("64") && !dl_type_str.contains("arm") {
                    score += 100;
                }
                if uri_lc.contains("_x64") || uri_lc.contains("x64fre") {
                    score += 50;
                }
                if dl_type_num == Some(0) || uri_lc.contains("_x86") || uri_lc.contains("_x32") {
                    score -= 100;
                }
                if dl_type_num == Some(2) || uri_lc.contains("arm64") {
                    score -= 100;
                }
            }
            "arm64" | "aarch64" => {
                if dl_type_num == Some(2) || dl_type_str.contains("arm") {
                    score += 100;
                }
                if uri_lc.contains("arm64") || uri_lc.contains("aarch64") {
                    score += 50;
                }
                if dl_type_num == Some(1) || uri_lc.contains("_x64") {
                    score -= 80;
                }
            }
            "x86" => {
                if dl_type_num == Some(0) || dl_type_str.contains("32") || dl_type_str.contains("x86") {
                    score += 100;
                }
                if uri_lc.contains("_x86") || uri_lc.contains("_x32") {
                    score += 50;
                }
            }
            _ => {}
        }

        if best.as_ref().is_none_or(|(bs, _)| score > *bs) {
            best = Some((score, uri.to_string()));
        }
    }

    let (_, url) = best.ok_or_else(|| {
        IsoResolveError::Failed(
            "No valid Microsoft HTTPS ISO URL was present in ProductDownloadOptions.".to_string(),
        )
    })?;

    Ok(ResolvedIsoLink {
        filename: infer_iso_filename(&url),
        url,
        matched_language: String::new(),
        edition_id: String::new(),
        sku_id: String::new(),
    })
}

/// Resolves a temporary direct official Microsoft Windows ISO URL via standard Fido-style REST calls
/// matching the host OS family, architecture, and UI language. Never attempts to bypass CAPTCHA/PoW
/// anti-bot challenges; returns `IsoResolveError::SessionBlocked` cleanly if Microsoft rejects the session.
pub async fn resolve_official_iso_download_url(
    os_info: &OsMetadata,
    ui_language: &str,
    proxy_url: &str,
) -> Result<ResolvedIsoLink, IsoResolveError> {
    let client = build_fido_http_client(proxy_url).map_err(IsoResolveError::Failed)?;
    let is_win11 = os_info.is_windows_11();
    let portal_url = portal_url_for_os(is_win11, &os_info.arch);
    let session_id = generate_session_uuid();
    let locale = if ui_language.trim().is_empty() {
        "en-US"
    } else {
        ui_language.trim()
    };

    logger::info(&format!(
        "Resolving official Microsoft ISO URL (portal='{portal_url}', arch='{}', locale='{locale}').",
        os_info.arch
    ));

    let portal_resp = client
        .get(portal_url)
        .send()
        .await
        .map_err(|err| IsoResolveError::Failed(format!("Failed contacting Microsoft download page: {err}")))?;

    if portal_resp.status() == reqwest::StatusCode::FORBIDDEN {
        return Err(IsoResolveError::SessionBlocked {
            code: "HTTP 403".to_string(),
        });
    }
    if !portal_resp.status().is_success() {
        return Err(IsoResolveError::Failed(format!(
            "Microsoft download page returned HTTP {}.",
            portal_resp.status()
        )));
    }

    let portal_html = portal_resp
        .text()
        .await
        .map_err(|err| IsoResolveError::Failed(format!("Failed reading Microsoft download page HTML: {err}")))?;

    let edition_id = parse_product_edition_html(&portal_html, is_win11, &os_info.arch)?;

    // Standard session registration GET used by Microsoft's download frontend.
    let _ = client
        .get(MS_TAGS_URL)
        .query(&[
            ("org_id", MS_DOWNLOAD_ORG_ID),
            ("session_id", session_id.as_str()),
        ])
        .header(reqwest::header::REFERER, portal_url)
        .send()
        .await;

    let sku_resp = client
        .get(MS_SKU_INFO_URL)
        .query(&[
            ("profile", MS_DOWNLOAD_PROFILE_ID),
            ("productEditionId", edition_id.as_str()),
            ("SKU", "undefined"),
            ("friendlyFileName", "undefined"),
            ("Locale", locale),
            ("sessionID", session_id.as_str()),
        ])
        .header(reqwest::header::REFERER, portal_url)
        .header(reqwest::header::ACCEPT, "application/json, text/plain, */*")
        .send()
        .await
        .map_err(|err| IsoResolveError::Failed(format!("SKU lookup request failed: {err}")))?;

    let sku_status = sku_resp.status();
    let sku_body = sku_resp
        .text()
        .await
        .map_err(|err| IsoResolveError::Failed(format!("Failed reading SKU response body: {err}")))?;

    if sku_status == reqwest::StatusCode::FORBIDDEN {
        let code = detect_ms_block_code(&sku_body).unwrap_or_else(|| "715-123130".to_string());
        return Err(IsoResolveError::SessionBlocked { code });
    }
    if !sku_status.is_success() {
        if let Some(code) = detect_ms_block_code(&sku_body) {
            return Err(IsoResolveError::SessionBlocked { code });
        }
        return Err(IsoResolveError::Failed(format!(
            "Microsoft SKU endpoint returned HTTP {sku_status}."
        )));
    }

    let sku_match = parse_fido_skus_json(&sku_body, locale)?;

    let dl_resp = client
        .get(MS_DOWNLOAD_LINKS_URL)
        .query(&[
            ("profile", MS_DOWNLOAD_PROFILE_ID),
            ("productEditionId", edition_id.as_str()),
            ("SKU", sku_match.sku_id.as_str()),
            ("friendlyFileName", "undefined"),
            ("Locale", locale),
            ("sessionID", session_id.as_str()),
        ])
        .header(reqwest::header::REFERER, portal_url)
        .header(reqwest::header::ACCEPT, "application/json, text/plain, */*")
        .send()
        .await
        .map_err(|err| IsoResolveError::Failed(format!("Download link request failed: {err}")))?;

    let dl_status = dl_resp.status();
    let dl_body = dl_resp
        .text()
        .await
        .map_err(|err| IsoResolveError::Failed(format!("Failed reading download link response: {err}")))?;

    if dl_status == reqwest::StatusCode::FORBIDDEN {
        let code = detect_ms_block_code(&dl_body).unwrap_or_else(|| "715-123130".to_string());
        return Err(IsoResolveError::SessionBlocked { code });
    }
    if !dl_status.is_success() {
        if let Some(code) = detect_ms_block_code(&dl_body) {
            return Err(IsoResolveError::SessionBlocked { code });
        }
        return Err(IsoResolveError::Failed(format!(
            "Microsoft download links endpoint returned HTTP {dl_status}."
        )));
    }

    let mut link = parse_fido_download_links_json(&dl_body, &os_info.arch)?;
    link.matched_language = sku_match.language;
    link.edition_id = edition_id;
    link.sku_id = sku_match.sku_id;

    logger::info(&format!(
        "Resolved official Microsoft ISO link: file='{}', lang='{}', edition='{}', sku='{}'.",
        link.filename, link.matched_language, link.edition_id, link.sku_id
    ));
    Ok(link)
}

pub async fn download_iso_from_url<F>(
    url: &str,
    cfg: &DownloadJobConfig,
    control: &Arc<DownloadControl>,
    mut on_progress: F,
) -> Result<PathBuf, DownloadError>
where
    F: FnMut(DownloadProgressSample) + Send,
{
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err(DownloadError::FailedStatus(StatusMessage::InvalidIsoUrl));
    }

    let _sleep_guard = system::SleepGuard::acquire();

    let client = downloader::build_download_client(&cfg.proxy_url).map_err(DownloadError::Failed)?;
    let probed_meta = downloader::probe_remote_file(&client, trimmed).await.ok();
    let expected_bytes = probed_meta
        .as_ref()
        .and_then(|m| m.content_length)
        .unwrap_or(0);

    system::check_preflight_disk_space(&cfg.cache_dir, expected_bytes, true)
        .map_err(|e| DownloadError::FailedStatus(e.to_status_message()))?;

    let iso_dir = cfg.cache_dir.join("ISO");
    fs::create_dir_all(&iso_dir).map_err(|err| {
        DownloadError::Failed(format!("Failed creating ISO folder '{}': {err}", iso_dir.display()))
    })?;

    let filename = infer_iso_filename(trimmed);
    let dest_file = iso_dir.join(&filename);
    let summary_msg = StatusMessage::DownloadingIso {
        filename: filename.clone(),
    };

    let mut progress_cb =
        |dl: u64, tot: Option<u64>, mb_s: f64, mbps: f64, eta: Option<u64>, paused: bool| {
            let eff_tot = tot.or(if expected_bytes > 0 { Some(expected_bytes) } else { None });
            let fraction = eff_tot
                .filter(|&t| t > 0)
                .map(|t| (dl as f32 / t as f32).clamp(0.0, 1.0));
            on_progress(DownloadProgressSample {
                message: summary_msg.clone(),
                detail: None,
                technical_filename: None,
                compact_label: None,
                downloaded_bytes: dl,
                total_bytes: eff_tot,
                fraction,
                speed_mb_s: mb_s,
                speed_mbps: mbps,
                eta_seconds: eta,
                is_paused: paused,
            });
        };

    let use_aria2 =
        cfg.engine == DownloadEngine::Aria2 && downloader::is_aria2_installed(&cfg.data_dir);
    if use_aria2 {
        let aria2_path = downloader::aria2_exe_path(&cfg.data_dir);
        downloader::download_file_aria2(
            &aria2_path,
            trimmed,
            &dest_file,
            cfg.threads,
            cfg.speed_limit_mb_s,
            &cfg.proxy_url,
            control,
            &mut progress_cb,
        )
        .await?;
    } else {
        downloader::download_file_native(
            &client,
            trimmed,
            &dest_file,
            cfg.threads,
            cfg.speed_limit_mb_s,
            control,
            probed_meta,
            &mut progress_cb,
        )
        .await?;
    }

    Ok(dest_file)
}

pub fn infer_iso_filename(url: &str) -> String {
    let without_query = url.split('?').next().unwrap_or(url);
    let candidate = without_query
        .rsplit('/')
        .next()
        .unwrap_or("Windows_Recovery.iso")
        .trim();
    let clean: String = candidate
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();

    if clean.to_ascii_lowercase().ends_with(".iso") && clean.len() > 4 {
        clean
    } else {
        "Windows_Recovery.iso".to_string()
    }
}

/// Mounts the selected ISO, verifies Microsoft Authenticode signature on `<Drive>:\setup.exe`,
/// and launches Windows in-place repair. Automatically dismounts if verification fails.
pub fn mount_verify_and_launch_iso(iso_path: &Path, auto_upgrade: bool) -> Result<String, StatusMessage> {
    if !iso_path.is_file() {
        return Err(StatusMessage::IsoFileMissing {
            path: iso_path.display().to_string(),
        });
    }

    let iso_dir = iso_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(system::system_drive_root);
    system::check_preflight_disk_space(&iso_dir, 0, true)
        .map_err(|e| e.to_status_message())?;

    let escaped = system::escape_ps_single_quoted(&iso_path.to_string_lossy());
    let mount_script = format!(
        "$ErrorActionPreference = 'Stop'; \
         $img = Mount-DiskImage -ImagePath '{escaped}' -PassThru; \
         $vol = $img | Get-Volume; \
         $dl = ($vol | Select-Object -First 1 -ExpandProperty DriveLetter); \
         if (-not $dl) {{ throw 'Mounted ISO did not receive a drive letter.' }}; \
         Write-Output $dl"
    );

    let out = system::run_powershell_utf8(&mount_script)
        .map_err(|detail| StatusMessage::IsoMountFailed { detail })?;
    if out.exit_code != 0 {
        let details = if out.stderr.is_empty() {
            out.stdout
        } else {
            out.stderr
        };
        return Err(StatusMessage::IsoMountFailed { detail: details });
    }

    let drive_letter = out
        .stdout
        .lines()
        .last()
        .unwrap_or("")
        .trim()
        .trim_end_matches(':')
        .to_string();
    if drive_letter.is_empty() {
        let _ = dismount_iso(iso_path);
        return Err(StatusMessage::IsoMountFailed {
            detail: "Mounted ISO returned an empty drive letter.".to_string(),
        });
    }

    let setup_exe = PathBuf::from(format!("{drive_letter}:\\setup.exe"));
    if !setup_exe.is_file() {
        let _ = dismount_iso(iso_path);
        return Err(StatusMessage::IsoMountFailed {
            detail: format!("Invalid Windows ISO: '{}' was not found.", setup_exe.display()),
        });
    }

    if let Err(err) = system::verify_microsoft_signature(&setup_exe) {
        let _ = dismount_iso(iso_path);
        return Err(StatusMessage::Raw(err));
    }

    let mut cmd = Command::new(&setup_exe);
    if auto_upgrade {
        cmd.args(["/Auto", "Upgrade", "/DynamicUpdate", "Disable"]);
    }
    cmd.spawn().map_err(|err| {
        let _ = dismount_iso(iso_path);
        StatusMessage::IsoMountFailed {
            detail: format!("Failed to launch '{}': {err}", setup_exe.display()),
        }
    })?;

    logger::info(&format!(
        "Launched verified in-place repair '{}' (auto_upgrade={auto_upgrade}).",
        setup_exe.display()
    ));
    Ok(drive_letter)
}

pub fn dismount_iso(iso_path: &Path) -> Result<(), String> {
    let escaped = system::escape_ps_single_quoted(&iso_path.to_string_lossy());
    let script = format!("Dismount-DiskImage -ImagePath '{escaped}' -ErrorAction SilentlyContinue");
    let out = system::run_powershell_utf8(&script)?;
    if out.exit_code == 0 {
        logger::info(&format!("Dismounted ISO '{}'.", iso_path.display()));
        Ok(())
    } else {
        Err(format!("Failed to dismount ISO: {}", out.stderr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_product_edition_html_extracts_matching_edition_id() {
        let html = r#"
        <html><body>
            <select id="product-edition">
                <option value="">Select edition</option>
                <option value="3113">Windows 11 (multi-edition ISO for x64 devices)</option>
                <option value="3115">Windows 11 Home China</option>
            </select>
        </body></html>
        "#;
        assert_eq!(parse_product_edition_html(html, true, "x64").unwrap(), "3113");
    }

    #[test]
    fn parse_fido_skus_and_download_links_match_language_and_arch() {
        let skus_json = r#"{
            "Skus": [
                {"Id": "19510", "Language": "English (United States)", "LocalizedLanguage": "English (United States)"},
                {"Id": "19529", "Language": "Russian", "LocalizedLanguage": "русский"}
            ],
            "Errors": []
        }"#;
        let ru_sku = parse_fido_skus_json(skus_json, "ru-RU").unwrap();
        assert_eq!(ru_sku.sku_id, "19529");
        assert_eq!(ru_sku.language, "Russian");

        let en_sku = parse_fido_skus_json(skus_json, "en-US").unwrap();
        assert_eq!(en_sku.sku_id, "19510");

        let dl_json = r#"{
            "ProductDownloadOptions": [
                {"DownloadType": 0, "Uri": "https://software.download.prss.microsoft.com/dbazure/Win11_26H2_Russian_x32.iso?t=abc"},
                {"DownloadType": 1, "Uri": "https://software.download.prss.microsoft.com/dbazure/Win11_26H2_Russian_x64.iso?t=xyz"},
                {"DownloadType": 2, "Uri": "https://software.download.prss.microsoft.com/dbazure/Win11_26H2_Russian_arm64.iso?t=arm"}
            ],
            "Errors": []
        }"#;
        let x64_link = parse_fido_download_links_json(dl_json, "x64").unwrap();
        assert_eq!(x64_link.filename, "Win11_26H2_Russian_x64.iso");
        assert!(x64_link.url.contains("_x64.iso"));

        let arm_link = parse_fido_download_links_json(dl_json, "ARM64").unwrap();
        assert_eq!(arm_link.filename, "Win11_26H2_Russian_arm64.iso");
    }

    #[test]
    fn parse_fido_responses_detect_sentinel_715_123130_block() {
        let blocked_json = r#"{
            "Skus": [],
            "Errors": [
                {"Key": "ErrorCode", "Value": "715-123130", "Type": 9}
            ]
        }"#;
        assert_eq!(
            parse_fido_skus_json(blocked_json, "ru-RU"),
            Err(IsoResolveError::SessionBlocked {
                code: "715-123130".to_string()
            })
        );
    }

    #[test]
    fn session_uuid_has_valid_v4_shape() {
        let u1 = generate_session_uuid();
        let u2 = generate_session_uuid();
        assert_eq!(u1.len(), 36);
        assert_ne!(u1, u2);
        assert_eq!(&u1[14..15], "4");
    }
}
