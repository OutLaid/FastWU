use std::collections::HashSet;
use std::time::Duration;

use scraper::{Html, Selector};

use crate::backend::system::InstalledUpdateState;
use crate::backend::{
    downloader, CatalogEnrichState, DeliveryMethod, OsMetadata, UpdateCategory, UpdateItem,
};
use crate::config;
use crate::logger;

const CATALOG_SEARCH_URL: &str = "https://www.catalog.update.microsoft.com/Search.aspx";
const CATALOG_DOWNLOAD_DIALOG_URL: &str =
    "https://www.catalog.update.microsoft.com/DownloadDialog.aspx";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogDownloadFile {
    pub url: String,
    pub filename: String,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct CatalogEntry {
    pub catalog_id: String,
    pub kb_id: String,
    pub title: String,
    pub products: String,
    pub classification: String,
    #[allow(dead_code)]
    pub last_updated: String,
    #[allow(dead_code)]
    pub size_display: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct CatalogPackageBundle {
    pub entry: CatalogEntry,
    pub files: Vec<CatalogDownloadFile>,
    #[allow(dead_code)]
    pub is_checkpoint_bundle: bool,
}

pub fn build_http_client(proxy_url: &str) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(USER_AGENT);

    let trimmed_proxy = proxy_url.trim();
    if !trimmed_proxy.is_empty() {
        let safe_proxy = config::sanitize_url(trimmed_proxy);
        logger::info(&format!("Catalog HTTP client using proxy: {safe_proxy}"));
        let proxy = reqwest::Proxy::all(trimmed_proxy)
            .map_err(|err| format!("Invalid proxy URL ({safe_proxy}): {err}"))?;
        builder = builder.proxy(proxy);
    }

    builder
        .build()
        .map_err(|err| format!("Failed to construct HTTP client: {err}"))
}

pub fn normalize_kb_query(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let upper = trimmed.to_ascii_uppercase();
    if let Some(kb) = extract_kb_token(&upper) {
        kb
    } else if upper.chars().all(|c| c.is_ascii_digit()) {
        format!("KB{upper}")
    } else {
        trimmed.to_string()
    }
}

pub fn extract_kb_token(text: &str) -> Option<String> {
    let upper = text.to_ascii_uppercase();
    let bytes = upper.as_bytes();
    let mut i = 0;
    while i + 3 <= bytes.len() {
        if bytes[i] == b'K' && bytes[i + 1] == b'B' && bytes[i + 2].is_ascii_digit() {
            let mut end = i + 2;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end - (i + 2) >= 6 {
                return Some(upper[i..end].to_string());
            }
        }
        i += 1;
    }
    None
}

pub fn extract_kb_number(text: &str) -> Option<u64> {
    let kb = extract_kb_token(text)?;
    kb.strip_prefix("KB")?.parse::<u64>().ok()
}

pub async fn search_catalog_raw(
    client: &reqwest::Client,
    query: &str,
) -> Result<Vec<CatalogEntry>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("Search query is empty.".to_string());
    }

    let resp = client
        .get(CATALOG_SEARCH_URL)
        .query(&[("q", trimmed)])
        .send()
        .await
        .map_err(|err| format!("Microsoft Update Catalog search request failed: {err}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Microsoft Update Catalog returned HTTP {}.",
            resp.status()
        ));
    }

    let html = resp
        .text()
        .await
        .map_err(|err| format!("Failed to read Catalog search HTML: {err}"))?;

    Ok(parse_search_html(&html, trimmed))
}

pub async fn search_catalog(
    client: &reqwest::Client,
    kb_query: &str,
) -> Result<Vec<CatalogEntry>, String> {
    let normalized = normalize_kb_query(kb_query);
    if normalized.is_empty() {
        return Err("Search query is empty.".to_string());
    }
    search_catalog_raw(client, &normalized).await
}

pub fn parse_search_html(html: &str, default_kb: &str) -> Vec<CatalogEntry> {
    let document = Html::parse_document(html);
    let row_selector = Selector::parse("table#ctl00_catalogBody_updateMatches tr, table.resultsBorder tr")
        .expect("valid catalog row CSS selector");
    let cell_selector = Selector::parse("td").expect("valid td CSS selector");
    let button_selector =
        Selector::parse("input[type=\"button\"]").expect("valid input CSS selector");

    let mut entries = Vec::new();

    for row in document.select(&row_selector) {
        let cells: Vec<_> = row.select(&cell_selector).collect();
        if cells.len() < 7 {
            continue;
        }

        let catalog_id = row
            .select(&button_selector)
            .filter_map(|btn| btn.value().attr("id"))
            .map(str::trim)
            .find(|id| looks_like_guid(id))
            .map(str::to_string)
            .or_else(|| {
                row.value()
                    .attr("id")
                    .and_then(|rid| rid.split('_').next())
                    .map(str::trim)
                    .filter(|id| looks_like_guid(id))
                    .map(str::to_string)
            });

        let Some(catalog_id) = catalog_id else {
            continue;
        };

        let title = clean_cell_text(&cells[1]);
        if title.is_empty() {
            continue;
        }
        let products = clean_cell_text(&cells[2]);
        let classification = clean_cell_text(&cells[3]);
        let last_updated = clean_cell_text(&cells[4]);
        let size_display = clean_cell_text(&cells[cells.len() - 2]);
        let size_bytes = parse_size_to_bytes(&size_display);
        let kb_id = extract_kb_token(&title).unwrap_or_else(|| default_kb.to_string());

        entries.push(CatalogEntry {
            catalog_id,
            kb_id,
            title,
            products,
            classification,
            last_updated,
            size_display,
            size_bytes,
        });
    }

    entries
}

fn looks_like_guid(id: &str) -> bool {
    id.len() == 36 && id.chars().filter(|&c| c == '-').count() == 4
}

fn clean_cell_text(cell: &scraper::ElementRef<'_>) -> String {
    cell.text()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn parse_size_to_bytes(size_str: &str) -> u64 {
    let parts: Vec<&str> = size_str.split_whitespace().collect();
    if parts.is_empty() {
        return 0;
    }
    let numeric = parts[0].replace(',', "").parse::<f64>().unwrap_or(0.0);
    if numeric <= 0.0 {
        return 0;
    }
    let unit = parts
        .get(1)
        .map(|u| u.to_ascii_uppercase())
        .unwrap_or_default();
    let multiplier = match unit.as_str() {
        "B" => 1.0,
        "KB" | "KIB" => 1024.0,
        "MB" | "MIB" => 1024.0 * 1024.0,
        "GB" | "GIB" => 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    (numeric * multiplier).round() as u64
}

/// Filters and ranks Catalog rows strictly by host OS (Windows 10/11),
/// `DisplayVersion`/build (e.g. `24H2`), and CPU architecture (`x64`/`ARM64`).
pub fn filter_and_rank_entries(
    entries: Vec<CatalogEntry>,
    os_info: &OsMetadata,
) -> Vec<CatalogEntry> {
    let is_win11 = os_info.is_windows_11();
    let host_arch = os_info.arch.to_ascii_lowercase();
    let host_ver = os_info.display_version.trim().to_ascii_lowercase();
    let host_build = os_info.current_build.trim().to_ascii_lowercase();

    let mut scored: Vec<(i32, CatalogEntry)> = entries
        .into_iter()
        .filter_map(|entry| {
            let title_lc = entry.title.to_ascii_lowercase();
            let prod_lc = entry.products.to_ascii_lowercase();
            let combined = format!("{title_lc} {prod_lc}");

            if combined.contains("windows server") || combined.contains("server operating system") {
                return None;
            }

            if !matches_arch(&combined, &host_arch) {
                return None;
            }

            if !matches_os_family(&combined, is_win11) {
                return None;
            }

            if !matches_release_version(&combined, &host_ver, &host_build) {
                return None;
            }

            let mut score = 0i32;
            if !host_ver.is_empty() && combined.contains(&host_ver) {
                score += 100;
            }
            if (is_win11 && combined.contains("windows 11"))
                || (!is_win11 && combined.contains("windows 10"))
            {
                score += 50;
            }
            if (!host_arch.is_empty()) && combined.contains(&host_arch) {
                score += 30;
            }
            if title_lc.contains("cumulative update") {
                score += 20;
            }
            if title_lc.contains("dynamic") {
                score -= 40;
            }

            Some((score, entry))
        })
        .collect();

    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    scored.into_iter().map(|(_, entry)| entry).collect()
}

fn matches_arch(combined: &str, host_arch: &str) -> bool {
    match host_arch {
        "x64" => {
            if combined.contains("arm64")
                || combined.contains("ia64")
                || combined.contains("itanium")
            {
                return false;
            }
            let has_x64 = combined.contains("x64") || combined.contains("amd64");
            let has_x86 = combined.contains("x86");
            !(has_x86 && !has_x64)
        }
        "arm64" => {
            if combined.contains("x64") || combined.contains("x86") {
                return combined.contains("arm64");
            }
            combined.contains("arm64") || !combined.contains("based systems")
        }
        "x86" => !combined.contains("x64") && !combined.contains("arm64"),
        _ => true,
    }
}

fn matches_os_family(combined: &str, is_win11: bool) -> bool {
    let mentions_w11 = combined.contains("windows 11");
    let mentions_w10 = combined.contains("windows 10");
    if is_win11 {
        !(mentions_w10 && !mentions_w11)
    } else {
        !(mentions_w11 && !mentions_w10)
    }
}

/// Extracts Windows release version tokens (`1903`, `1909`, `2004`, `20h2`..`29h2`, including `26h2`)
/// at alphanumeric word boundaries so unrelated build/KB digits never false-match.
pub fn extract_release_version_tokens(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;

    while i + 4 <= bytes.len() {
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        let next_ok = i + 4 == bytes.len() || !bytes[i + 4].is_ascii_alphanumeric();
        if prev_ok && next_ok {
            let tok = &lower[i..i + 4];
            let is_legacy = matches!(tok, "1903" | "1909" | "2004");
            let tb = tok.as_bytes();
            let is_hx = tb[0] == b'2'
                && tb[1].is_ascii_digit()
                && tb[2] == b'h'
                && (tb[3] == b'1' || tb[3] == b'2');
            if (is_legacy || is_hx) && !found.iter().any(|x| x == tok) {
                found.push(tok.to_string());
            }
        }
        i += 1;
    }

    found
}

fn matches_release_version(combined: &str, host_ver: &str, host_build: &str) -> bool {
    if host_ver.is_empty() {
        return true;
    }
    let mentioned_versions = extract_release_version_tokens(combined);

    if mentioned_versions.is_empty() {
        return true;
    }

    mentioned_versions.iter().any(|v| v == host_ver)
        || (!host_build.is_empty() && combined.contains(host_build))
}

pub async fn resolve_download_links(
    client: &reqwest::Client,
    catalog_id: &str,
) -> Result<Vec<CatalogDownloadFile>, String> {
    let payload = serde_json::json!([{
        "size": 0,
        "languages": "",
        "uidInfo": catalog_id,
        "updateID": catalog_id
    }])
    .to_string();

    let resp = client
        .post(CATALOG_DOWNLOAD_DIALOG_URL)
        .form(&[("updateIDs", payload.as_str())])
        .send()
        .await
        .map_err(|err| format!("DownloadDialog.aspx POST failed for {catalog_id}: {err}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "DownloadDialog.aspx returned HTTP {} for {catalog_id}.",
            resp.status()
        ));
    }

    let html = resp
        .text()
        .await
        .map_err(|err| format!("Failed to read DownloadDialog.aspx body: {err}"))?;

    Ok(parse_download_dialog_html(&html))
}

/// Extracts all direct download URLs from `DownloadDialog.aspx`, preserving multi-file order
/// for Checkpoint Cumulative Updates.
pub fn parse_download_dialog_html(html: &str) -> Vec<CatalogDownloadFile> {
    let normalized = html.replace(r"\u002f", "/").replace(r"\/", "/");
    let mut files = Vec::new();
    let mut cursor = 0;

    while let Some(rel) = find_next_http(&normalized[cursor..]) {
        let start = cursor + rel;
        let rest = &normalized[start..];
        let end = rest
            .find(|c: char| matches!(c, '\'' | '"' | '<' | '>' | '\\') || c.is_whitespace())
            .unwrap_or(rest.len());
        let candidate = &rest[..end];

        if is_catalog_payload_url(candidate)
            && !files.iter().any(|existing: &CatalogDownloadFile| existing.url == candidate)
        {
            files.push(CatalogDownloadFile {
                url: candidate.to_string(),
                filename: filename_from_url(candidate),
                size_bytes: None,
            });
        }

        cursor = start + end.max(1);
    }

    files
}

fn find_next_http(haystack: &str) -> Option<usize> {
    let https = haystack.find("https://");
    let http = haystack.find("http://");
    match (https, http) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn is_catalog_payload_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let host_ok = lower.contains("download.windowsupdate.com")
        || lower.contains("dl.delivery.mp.microsoft.com");
    let path_only = lower.split('?').next().unwrap_or(&lower);
    let ext_ok = path_only.ends_with(".msu")
        || path_only.ends_with(".cab")
        || path_only.ends_with(".exe")
        || path_only.ends_with(".psf");
    host_ok && ext_ok
}

fn filename_from_url(url: &str) -> String {
    let without_query = url.split('?').next().unwrap_or(url);
    without_query
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("update_package.msu")
        .to_string()
}

/// Sorts Catalog bundle files deterministically so Checkpoint prerequisites precede the main target
/// `.msu` package (`target_kb`, or highest KB `.msu` fallback) which is always placed last.
pub fn sort_checkpoint_files(files: &mut [CatalogDownloadFile], target_kb: &str) {
    if files.len() <= 1 {
        return;
    }

    let normalized_target = normalize_kb_query(target_kb);
    let has_explicit_target_msu = !normalized_target.is_empty()
        && files.iter().any(|f| {
            f.filename.to_ascii_lowercase().ends_with(".msu")
                && extract_kb_token(&f.filename).as_deref() == Some(normalized_target.as_str())
        });
    let max_msu_kb = files
        .iter()
        .filter(|f| f.filename.to_ascii_lowercase().ends_with(".msu"))
        .filter_map(|f| extract_kb_number(&f.filename))
        .max();

    files.sort_by(|a, b| {
        let key = |f: &CatalogDownloadFile| {
            let lower = f.filename.to_ascii_lowercase();
            let is_msu = lower.ends_with(".msu");
            let kb_tok = extract_kb_token(&f.filename);
            let kb_num = extract_kb_number(&f.filename).unwrap_or(0);
            let is_main = if !is_msu {
                false
            } else if has_explicit_target_msu {
                kb_tok.as_deref() == Some(normalized_target.as_str())
            } else {
                max_msu_kb.is_some_and(|max_num| kb_num == max_num)
            };
            let ext_rank: u8 = if lower.ends_with(".cab") || lower.ends_with(".psf") {
                0
            } else if is_msu {
                1
            } else {
                2
            };
            (is_main, ext_rank, kb_num, lower)
        };
        key(a).cmp(&key(b))
    });
}

pub async fn search_and_resolve_kb(
    kb_query: &str,
    os_info: &OsMetadata,
    proxy_url: &str,
) -> Result<Vec<CatalogPackageBundle>, String> {
    let client = build_http_client(proxy_url)?;
    let raw_entries = search_catalog(&client, kb_query).await?;
    let filtered = filter_and_rank_entries(raw_entries, os_info);

    let mut bundles = Vec::new();
    for entry in filtered.into_iter().take(5) {
        match resolve_download_links(&client, &entry.catalog_id).await {
            Ok(mut files) if !files.is_empty() => {
                sort_checkpoint_files(&mut files, &entry.kb_id);
                let is_checkpoint_bundle = files.len() > 1;
                logger::info(&format!(
                    "Catalog resolved {} ({}) -> {} file(s){}",
                    entry.kb_id,
                    entry.catalog_id,
                    files.len(),
                    if is_checkpoint_bundle {
                        " [Checkpoint bundle]"
                    } else {
                        ""
                    }
                ));
                bundles.push(CatalogPackageBundle {
                    entry,
                    files,
                    is_checkpoint_bundle,
                });
            }
            Ok(_) => {
                logger::warn(&format!(
                    "Catalog entry {} ({}) returned no payload URLs.",
                    entry.kb_id, entry.catalog_id
                ));
            }
            Err(err) => {
                logger::warn(&err);
            }
        }
    }

    Ok(bundles)
}

pub async fn resolve_kb_for_update(
    kb_id: &str,
    os_info: &OsMetadata,
    proxy_url: &str,
) -> Result<Option<CatalogPackageBundle>, String> {
    let client = build_http_client(proxy_url)?;
    let raw_entries = search_catalog(&client, kb_id).await?;
    let filtered = filter_and_rank_entries(raw_entries, os_info);

    for entry in filtered.into_iter().take(3) {
        let mut files = resolve_download_links(&client, &entry.catalog_id).await?;
        if !files.is_empty() {
            sort_checkpoint_files(&mut files, &entry.kb_id);
            let is_checkpoint_bundle = files.len() > 1;
            return Ok(Some(CatalogPackageBundle {
                entry,
                files,
                is_checkpoint_bundle,
            }));
        }
    }

    Ok(None)
}

pub fn build_preview_search_queries(os_info: &OsMetadata) -> Vec<String> {
    let os_family = if os_info.is_windows_11() {
        "Windows 11"
    } else {
        "Windows 10"
    };
    let ver = os_info.display_version.trim();
    let arch = os_info.arch.trim();

    let mut q1_parts = vec!["Cumulative Update Preview", os_family];
    if !ver.is_empty() {
        q1_parts.push(ver);
    }
    if !arch.is_empty() {
        q1_parts.push(arch);
    }

    let mut q2_parts = vec!["Preview Update", os_family];
    if !ver.is_empty() {
        q2_parts.push(ver);
    }
    if !arch.is_empty() {
        q2_parts.push(arch);
    }

    vec![q1_parts.join(" "), q2_parts.join(" ")]
}

pub fn extract_build_ubr_from_title(title: &str) -> Option<(u32, u32)> {
    let bytes = title.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let mut dot_pos = None;
            let mut end = i;
            while end < bytes.len() {
                if bytes[end].is_ascii_digit() {
                    end += 1;
                } else if bytes[end] == b'.' && dot_pos.is_none() {
                    dot_pos = Some(end);
                    end += 1;
                } else {
                    break;
                }
            }
            if let Some(dot) = dot_pos {
                let left = &title[i..dot];
                let right = &title[dot + 1..end];
                if left.len() == 5 && !right.is_empty() {
                    if let (Ok(build), Ok(ubr)) = (left.parse::<u32>(), right.parse::<u32>()) {
                        if build >= 18000 {
                            return Some((build, ubr));
                        }
                    }
                }
            }
            i = end.max(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

pub fn parse_catalog_date(date_str: &str) -> Option<(i32, u32, u32)> {
    let trimmed = date_str.trim();
    if let Some((y, rest)) = trimmed.split_once('-') {
        if y.len() == 4 {
            let mut parts = rest.split('-');
            let m = parts.next()?.parse::<u32>().ok()?;
            let d = parts.next()?.parse::<u32>().ok()?;
            return Some((y.parse::<i32>().ok()?, m, d));
        }
    }
    let mut slash = trimmed.split('/');
    let m = slash.next()?.trim().parse::<u32>().ok()?;
    let d = slash.next()?.trim().parse::<u32>().ok()?;
    let y = slash.next()?.trim().parse::<i32>().ok()?;
    if (1..=12).contains(&m) && (1..=31).contains(&d) && y >= 2000 {
        Some((y, m, d))
    } else {
        None
    }
}

pub fn parse_title_year_month(title: &str) -> Option<(i32, u32)> {
    let tok = title.split_whitespace().next()?;
    let (y_s, m_s) = tok.split_once('-')?;
    if y_s.len() != 4 || m_s.len() != 2 {
        return None;
    }
    let y = y_s.parse::<i32>().ok()?;
    let m = m_s.parse::<u32>().ok()?;
    if (2000..=2100).contains(&y) && (1..=12).contains(&m) {
        Some((y, m))
    } else {
        None
    }
}

fn is_windows_cumulative_preview_title(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    lower.contains("preview")
        && (lower.contains("cumulative update") || lower.contains("quality update"))
        && !lower.contains(".net")
        && !lower.contains("language")
        && !lower.contains("dynamic")
        && !lower.contains("windows server")
}

/// Selects the newest non-installed Cumulative Update Preview from Catalog results,
/// comparing build/UBR, release date, and KB number against the installed host state
/// and deduplicating against `existing_kbs` (active and hidden WUA entries).
pub fn select_newer_preview_entries(
    entries: Vec<CatalogEntry>,
    os_info: &OsMetadata,
    installed: &InstalledUpdateState,
    existing_kbs: &HashSet<String>,
) -> Vec<CatalogEntry> {
    let host_filtered = filter_and_rank_entries(entries, os_info);

    let mut deduped: Vec<CatalogEntry> = Vec::new();
    let mut seen_ids = HashSet::new();
    for entry in host_filtered {
        if !is_windows_cumulative_preview_title(&entry.title) {
            continue;
        }
        if extract_kb_token(&entry.kb_id).is_none() {
            continue;
        }
        if seen_ids.insert(entry.catalog_id.clone()) {
            deduped.push(entry);
        }
    }

    deduped.sort_by(|a, b| {
        let key = |e: &CatalogEntry| {
            (
                parse_title_year_month(&e.title).unwrap_or((0, 0)),
                parse_catalog_date(&e.last_updated).unwrap_or((0, 0, 0)),
                extract_kb_number(&e.kb_id).unwrap_or(0),
            )
        };
        key(b).cmp(&key(a))
    });

    let Some(newest) = deduped.into_iter().next() else {
        return Vec::new();
    };

    let kb_upper = normalize_kb_query(&newest.kb_id);
    if installed.installed_kbs.contains(&kb_upper) || existing_kbs.contains(&kb_upper) {
        return Vec::new();
    }

    let host_build = os_info.current_build.trim().parse::<u32>().ok();
    if let Some((cand_build, cand_ubr)) = extract_build_ubr_from_title(&newest.title) {
        if host_build == Some(cand_build) {
            if cand_ubr <= os_info.ubr {
                return Vec::new();
            }
        } else if installed.servicing_build == Some(cand_build) {
            if cand_ubr <= installed.servicing_ubr.unwrap_or(0) {
                return Vec::new();
            }
        } else if let Some(hb) = host_build {
            let min_build = installed.servicing_build.unwrap_or(hb).min(hb);
            if cand_build < min_build {
                return Vec::new();
            }
        }
    } else {
        let cand_ymd = parse_catalog_date(&newest.last_updated);
        let cand_kb = extract_kb_number(&kb_upper);
        if let (Some(cy), Some(iy)) = (cand_ymd, installed.latest_rollup_ymd) {
            if cy < iy {
                return Vec::new();
            }
            if cy == iy {
                if let (Some(ck), Some(ik)) = (cand_kb, installed.latest_rollup_kb_num) {
                    if ck <= ik {
                        return Vec::new();
                    }
                }
            }
        } else if let (Some(ck), Some(ik)) = (cand_kb, installed.latest_rollup_kb_num) {
            if ck <= ik {
                return Vec::new();
            }
        }
    }

    vec![newest]
}

#[derive(Debug, Clone)]
pub struct PreviewDiscoveryOutcome {
    pub items: Vec<UpdateItem>,
    pub queries_run: Vec<String>,
    pub raw_candidates: usize,
    pub installed_rollup_kb: Option<String>,
}

/// Queries Microsoft Update Catalog for the latest Cumulative Update Preview matching the
/// host OS build & architecture, deduplicates against WUA + installed CBS packages, and
/// enriches any newly discovered Preview update with sorted files and CDN sizes.
pub async fn discover_preview_updates(
    os_info: &OsMetadata,
    existing_kbs: &HashSet<String>,
    proxy_url: &str,
) -> Result<PreviewDiscoveryOutcome, String> {
    let installed = tokio::task::spawn_blocking(crate::backend::system::read_installed_cbs_state)
        .await
        .map_err(|err| format!("Failed reading installed CBS state: {err}"))?;

    let client = build_http_client(proxy_url)?;
    let queries = build_preview_search_queries(os_info);
    let mut all_entries = Vec::new();
    let mut seen_catalog_ids = HashSet::new();

    for query in &queries {
        match search_catalog_raw(&client, query).await {
            Ok(rows) => {
                for row in rows {
                    if seen_catalog_ids.insert(row.catalog_id.clone()) {
                        all_entries.push(row);
                    }
                }
            }
            Err(err) => {
                logger::warn(&format!("Catalog preview query '{query}' failed: {err}"));
            }
        }
    }

    let raw_candidates = all_entries.len();
    let selected = select_newer_preview_entries(all_entries, os_info, &installed, existing_kbs);
    let probe_client = downloader::build_download_client(proxy_url).ok();

    let mut items = Vec::new();
    for entry in selected {
        match resolve_download_links(&client, &entry.catalog_id).await {
            Ok(mut files) if !files.is_empty() => {
                sort_checkpoint_files(&mut files, &entry.kb_id);
                let mut probed_sum = 0u64;
                if let Some(pc) = &probe_client {
                    for file in &mut files {
                        if let Ok(meta) = downloader::probe_remote_file(pc, &file.url).await {
                            file.size_bytes = meta.content_length;
                            if let Some(sz) = meta.content_length {
                                probed_sum = probed_sum.saturating_add(sz);
                            }
                        }
                    }
                }
                let is_checkpoint_bundle = files.len() > 1;
                let mut bundle_entry = entry.clone();
                if probed_sum > 0 {
                    bundle_entry.size_bytes = probed_sum;
                }
                let bundle = CatalogPackageBundle {
                    entry: bundle_entry,
                    files,
                    is_checkpoint_bundle,
                };
                let mut item = bundle_to_update_item(&bundle);
                item.update_id = format!("preview-catalog:{}", bundle.entry.catalog_id);
                item.category = UpdateCategory::Preview;
                item.catalog_enrich_state = CatalogEnrichState::Resolved;
                items.push(item);
            }
            Ok(_) => {
                logger::warn(&format!(
                    "Discovered Preview entry {} ({}) returned no payload URLs.",
                    entry.kb_id, entry.catalog_id
                ));
            }
            Err(err) => {
                logger::warn(&format!(
                    "Failed resolving Preview links for {} ({}): {err}",
                    entry.kb_id, entry.catalog_id
                ));
            }
        }
    }

    Ok(PreviewDiscoveryOutcome {
        items,
        queries_run: queries,
        raw_candidates,
        installed_rollup_kb: installed.latest_rollup_kb,
    })
}

pub fn kb_support_url(kb_id: &str) -> String {
    let digits: String = kb_id.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        format!("https://www.catalog.update.microsoft.com/Search.aspx?q={kb_id}")
    } else {
        format!("https://support.microsoft.com/help/{digits}")
    }
}

pub fn bundle_to_update_item(bundle: &CatalogPackageBundle) -> UpdateItem {
    let lower_title = bundle.entry.title.to_ascii_lowercase();
    let lower_class = bundle.entry.classification.to_ascii_lowercase();
    let category = if lower_title.contains("preview") {
        UpdateCategory::Preview
    } else if lower_title.contains("cumulative") {
        UpdateCategory::Cumulative
    } else if lower_class.contains("security") {
        UpdateCategory::Security
    } else {
        UpdateCategory::Other
    };

    UpdateItem {
        update_id: format!("catalog:{}", bundle.entry.catalog_id),
        revision_number: None,
        title: bundle.entry.title.clone(),
        kb_ids: vec![bundle.entry.kb_id.clone()],
        category,
        min_download_size: 0,
        max_download_size: bundle.entry.size_bytes,
        catalog_size_bytes: (bundle.entry.size_bytes > 0).then_some(bundle.entry.size_bytes),
        is_mandatory: false,
        is_hidden: false,
        is_downloaded: false,
        support_url: Some(kb_support_url(&bundle.entry.kb_id)),
        delivery_method: DeliveryMethod::CatalogDism,
        catalog_id: Some(bundle.entry.catalog_id.clone()),
        catalog_files: bundle.files.clone(),
        catalog_enrich_state: CatalogEnrichState::Resolved,
        selected: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_kb_and_parse_sizes() {
        assert_eq!(normalize_kb_query("5044285"), "KB5044285");
        assert_eq!(normalize_kb_query(" kb5044285 "), "KB5044285");
        assert_eq!(parse_size_to_bytes("640.0 MB"), 671_088_640);
        assert_eq!(parse_size_to_bytes("1.0 GB"), 1_073_741_824);
    }

    #[test]
    fn parse_search_html_and_filter_matches_host_os_arch() {
        let html = r#"
        <table id="ctl00_catalogBody_updateMatches">
            <tr id="11111111-1111-1111-1111-111111111111_R0">
                <td><input type="checkbox" /></td>
                <td><a>2026-11 Cumulative Update for Windows 11 Version 24H2 for x64-based Systems (KB5044285)</a></td>
                <td>Windows 11</td>
                <td>Security Updates</td>
                <td>11/12/2026</td>
                <td>n/a</td>
                <td>640.0 MB</td>
                <td><input type="button" id="11111111-1111-1111-1111-111111111111" value="Download" /></td>
            </tr>
            <tr id="22222222-2222-2222-2222-222222222222_R1">
                <td><input type="checkbox" /></td>
                <td><a>2026-11 Cumulative Update for Windows 11 Version 24H2 for ARM64-based Systems (KB5044285)</a></td>
                <td>Windows 11</td>
                <td>Security Updates</td>
                <td>11/12/2026</td>
                <td>n/a</td>
                <td>690.0 MB</td>
                <td><input type="button" id="22222222-2222-2222-2222-222222222222" value="Download" /></td>
            </tr>
            <tr id="33333333-3333-3333-3333-333333333333_R2">
                <td><input type="checkbox" /></td>
                <td><a>2026-11 Cumulative Update for Windows Server 2022 (KB5044285)</a></td>
                <td>Windows Server 2022</td>
                <td>Security Updates</td>
                <td>11/12/2026</td>
                <td>n/a</td>
                <td>810.0 MB</td>
                <td><input type="button" id="33333333-3333-3333-3333-333333333333" value="Download" /></td>
            </tr>
            <tr id="44444444-4444-4444-4444-444444444444_R3">
                <td><input type="checkbox" /></td>
                <td><a>2026-11 Cumulative Update for Windows 11 Version 23H2 for x64-based Systems (KB5044285)</a></td>
                <td>Windows 11</td>
                <td>Security Updates</td>
                <td>11/12/2026</td>
                <td>n/a</td>
                <td>610.0 MB</td>
                <td><input type="button" id="44444444-4444-4444-4444-444444444444" value="Download" /></td>
            </tr>
        </table>
        "#;

        let entries = parse_search_html(html, "KB5044285");
        assert_eq!(entries.len(), 4);

        let host = OsMetadata {
            product_name: "Windows 11 Pro".to_string(),
            edition_id: "Professional".to_string(),
            display_version: "24H2".to_string(),
            current_build: "26100".to_string(),
            ubr: 2033,
            arch: "x64".to_string(),
        };

        let filtered = filter_and_rank_entries(entries, &host);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].catalog_id, "11111111-1111-1111-1111-111111111111");
    }

    #[test]
    fn parse_download_dialog_extracts_checkpoint_multifile_urls() {
        let dialog = r#"
        <script type="text/javascript">
            downloadInformation[0].files[0].url = 'https://catalog.s.download.windowsupdate.com/d/msdownload/update/software/secu/2024/10/windows11.0-kb5043080-x64_111.msu';
            downloadInformation[0].files[1].url = 'https://catalog.s.download.windowsupdate.com/d/msdownload/update/software/secu/2024/10/windows11.0-kb5044284-x64_222.msu';
        </script>
        "#;

        let files = parse_download_dialog_html(dialog);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].filename, "windows11.0-kb5043080-x64_111.msu");
        assert_eq!(files[1].filename, "windows11.0-kb5044284-x64_222.msu");
    }

    #[test]
    fn sort_checkpoint_files_always_places_main_target_msu_last() {
        let mut files = vec![
            CatalogDownloadFile {
                url: "https://download.windowsupdate.com/kb5132061.msu".to_string(),
                filename: "windows11.0-kb5132061-x64_aedc878e9e078df2ec7e2cfb98dd5b21831cdbcc.msu"
                    .to_string(),
                size_bytes: None,
            },
            CatalogDownloadFile {
                url: "https://download.windowsupdate.com/kb5043080.msu".to_string(),
                filename: "windows11.0-kb5043080-x64_953449672073f8fb99badb4cc6d5d7849b9c83e8.msu"
                    .to_string(),
                size_bytes: None,
            },
            CatalogDownloadFile {
                url: "https://download.windowsupdate.com/ssu.cab".to_string(),
                filename: "ssu-26100.1-x64_0000000000000000000000000000000000000000.cab"
                    .to_string(),
                size_bytes: None,
            },
        ];
        sort_checkpoint_files(&mut files, "KB5132061");
        assert!(files[0].filename.ends_with(".cab"));
        assert!(files[1].filename.contains("kb5043080"));
        assert!(files[2].filename.contains("kb5132061"));
    }

    #[test]
    fn preview_version_matching_and_build_comparison_handle_26h2() {
        assert_eq!(
            extract_release_version_tokens("2026-11 Cumulative Update Preview for Windows 11, version 26H2 (KB5132061)"),
            vec!["26h2".to_string()]
        );
        assert_eq!(
            extract_build_ubr_from_title("2026-11 Cumulative Update Preview for Windows 11 (26300.10090)"),
            Some((26300, 10090))
        );

        let host = OsMetadata {
            product_name: "Windows 11 Pro".to_string(),
            edition_id: "Professional".to_string(),
            display_version: "26H2".to_string(),
            current_build: "26300".to_string(),
            ubr: 9974,
            arch: "x64".to_string(),
        };
        let mut installed = InstalledUpdateState {
            installed_kbs: HashSet::from(["KB5132057".to_string()]),
            servicing_build: Some(26100),
            servicing_ubr: Some(10075),
            latest_rollup_kb: Some("KB5132057".to_string()),
            latest_rollup_kb_num: Some(5132057),
            latest_rollup_ymd: Some((2026, 11, 23)),
        };
        let existing_kbs = HashSet::new();

        let entries = vec![
            CatalogEntry {
                catalog_id: "id-old".to_string(),
                kb_id: "KB5132057".to_string(),
                title: "2026-11 Cumulative Update Preview for Windows 11, version 26H2 for x64-based Systems (KB5132057)".to_string(),
                products: "Windows 11".to_string(),
                classification: "Updates".to_string(),
                last_updated: "11/23/2026".to_string(),
                size_display: "4.5 GB".to_string(),
                size_bytes: 4_500_000_000,
            },
            CatalogEntry {
                catalog_id: "id-new".to_string(),
                kb_id: "KB5132061".to_string(),
                title: "2026-11 Cumulative Update Preview for Windows 11, version 26H2 for x64-based Systems (KB5132061)".to_string(),
                products: "Windows 11".to_string(),
                classification: "Updates".to_string(),
                last_updated: "11/24/2026".to_string(),
                size_display: "4.6 GB".to_string(),
                size_bytes: 4_600_000_000,
            },
        ];

        let selected = select_newer_preview_entries(entries.clone(), &host, &installed, &existing_kbs);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].kb_id, "KB5132061");

        // Deduplicates when WUA already discovered KB5132061.
        let dedup_kbs = HashSet::from(["KB5132061".to_string()]);
        assert!(select_newer_preview_entries(entries.clone(), &host, &installed, &dedup_kbs).is_empty());

        // Rejects older preview if newer rollup is already installed.
        installed.installed_kbs.insert("KB5132061".to_string());
        installed.latest_rollup_kb_num = Some(5132061);
        installed.latest_rollup_ymd = Some((2026, 11, 24));
        assert!(select_newer_preview_entries(entries, &host, &installed, &existing_kbs).is_empty());
    }
}
