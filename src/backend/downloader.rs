use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::sync::{Mutex, Notify};

use crate::backend::{catalog, system, UpdateItem, CREATE_NO_WINDOW};
use crate::config::{self, DownloadEngine};
use crate::i18n::{Language, PackageFileRole, StatusMessage};
use crate::logger;

pub const ARIA2_VERSION: &str = "1.37.0";
pub const ARIA2_DOWNLOAD_URL: &str = "https://github.com/aria2/aria2/releases/download/release-1.37.0/aria2-1.37.0-win-64bit-build1.zip";
pub const ARIA2_ZIP_SHA256: &str =
    "67d015301eef0b612191212d564c5bb0a14b5b9c4796b76454276a4d28d9b288";

const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub fn aria2_exe_path(data_dir: &Path) -> PathBuf {
    data_dir.join("tools").join("aria2c.exe")
}

pub fn is_aria2_installed(data_dir: &Path) -> bool {
    aria2_exe_path(data_dir).is_file()
}

#[derive(Debug, Clone)]
pub enum DownloadError {
    Cancelled,
    Failed(String),
    FailedStatus(StatusMessage),
}

impl DownloadError {
    pub fn into_status_message(self) -> StatusMessage {
        match self {
            Self::Cancelled => StatusMessage::DownloadCancelledPartialSaved,
            Self::Failed(msg) => StatusMessage::Raw(msg),
            Self::FailedStatus(msg) => msg,
        }
    }

    pub fn into_english_string(self) -> String {
        self.into_status_message().format(Language::En)
    }
}

#[derive(Debug, Clone)]
pub struct PendingDownloadPrompt {
    pub items: Vec<UpdateItem>,
    pub missing_from_catalog: Vec<UpdateItem>,
    pub total_bytes: u64,
    pub is_iso: bool,
    pub iso_url: Option<String>,
    pub download_only: bool,
    pub create_restore_point: bool,
    pub auto_delete_cache: bool,
}

#[derive(Debug, Clone)]
pub struct DownloadJobConfig {
    pub cache_dir: PathBuf,
    pub data_dir: PathBuf,
    pub engine: DownloadEngine,
    pub threads: u8,
    pub speed_limit_mb_s: u32,
    pub proxy_url: String,
    pub warn_on_metered: bool,
    pub metered_confirmed: bool,
    pub download_only: bool,
}

#[derive(Debug, Clone)]
pub struct DownloadProgressSample {
    pub message: StatusMessage,
    pub detail: Option<StatusMessage>,
    pub technical_filename: Option<String>,
    pub compact_label: Option<StatusMessage>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub fraction: Option<f32>,
    pub speed_mb_s: f64,
    pub speed_mbps: f64,
    pub eta_seconds: Option<u64>,
    pub is_paused: bool,
}

#[derive(Debug, Clone)]
pub struct DownloadedPackage {
    pub path: PathBuf,
    pub update_headline: String,
    pub kb_tag: String,
    pub file_index: usize,
    pub file_total: usize,
    pub file_role: PackageFileRole,
    pub raw_filename: String,
    pub bundle_id: Option<String>,
}

impl DownloadedPackage {
    pub fn from_local_paths(paths: &[PathBuf]) -> Vec<Self> {
        let total = paths.len().max(1);
        paths
            .iter()
            .enumerate()
            .map(|(idx, p)| {
                let raw = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("package")
                    .to_string();
                let stripped = system::strip_catalog_hash_suffix(&raw);
                let kb = catalog::extract_kb_token(&stripped)
                    .or_else(|| catalog::extract_kb_token(&p.to_string_lossy()))
                    .unwrap_or_else(|| stripped.clone());
                let role = if total <= 1 {
                    PackageFileRole::Single
                } else if idx + 1 < total {
                    PackageFileRole::CheckpointPrerequisite
                } else {
                    PackageFileRole::MainUpdate
                };
                Self {
                    path: p.clone(),
                    update_headline: stripped,
                    kb_tag: kb,
                    file_index: idx + 1,
                    file_total: total,
                    file_role: role,
                    raw_filename: raw,
                    bundle_id: None,
                }
            })
            .collect()
    }
}

pub fn format_update_headline(item: &UpdateItem) -> (String, String) {
    let kb_opt = item
        .kb_ids
        .first()
        .cloned()
        .or_else(|| catalog::extract_kb_token(&item.title));
    let Some(kb) = kb_opt else {
        return (item.title.clone(), item.title.clone());
    };

    let paren_upper = format!("({})", kb.to_ascii_uppercase());
    let mut clean_title = item.title.clone();
    if let Some(pos) = clean_title.to_ascii_uppercase().find(&paren_upper) {
        let mut rebuilt = String::with_capacity(clean_title.len());
        rebuilt.push_str(clean_title[..pos].trim_end());
        let after = clean_title[pos + paren_upper.len()..].trim_start();
        if !after.is_empty() {
            if !rebuilt.is_empty() {
                rebuilt.push(' ');
            }
            rebuilt.push_str(after);
        }
        clean_title = rebuilt;
    }
    let clean_trimmed = clean_title
        .trim()
        .trim_end_matches(&['-', '—', '–', ' '][..])
        .trim();
    if clean_trimmed.is_empty() || clean_trimmed.eq_ignore_ascii_case(&kb) {
        (kb.clone(), kb)
    } else {
        (format!("{kb} — {clean_trimmed}"), kb)
    }
}

pub fn determine_package_file_role(
    item_file_index: usize,
    item_file_count: usize,
    main_kb: &str,
    filename: &str,
) -> PackageFileRole {
    if item_file_count <= 1 {
        return PackageFileRole::Single;
    }
    let norm_main = catalog::normalize_kb_query(main_kb);
    let file_kb = catalog::extract_kb_token(filename);
    let is_main = (!norm_main.is_empty() && file_kb.as_deref() == Some(norm_main.as_str()))
        || (file_kb.is_none() && item_file_index + 1 == item_file_count);
    if is_main {
        PackageFileRole::MainUpdate
    } else {
        PackageFileRole::CheckpointPrerequisite
    }
}

/// Cooperative pause / resume / cancel token shared between the UI worker and active downloads.
pub struct DownloadControl {
    paused: AtomicBool,
    cancelled: AtomicBool,
    notify: Notify,
}

impl DownloadControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            paused: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            notify: Notify::new(),
        })
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub async fn cancelled(&self) {
        loop {
            if self.is_cancelled() {
                return;
            }
            let notified = self.notify.notified();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }

    /// Blocks while paused; returns `false` if cancelled, `true` when ready to continue.
    pub async fn wait_if_paused(&self) -> bool {
        loop {
            if self.is_cancelled() {
                return false;
            }
            if !self.is_paused() {
                return true;
            }
            let notified = self.notify.notified();
            if self.is_cancelled() {
                return false;
            }
            if !self.is_paused() {
                return true;
            }
            notified.await;
        }
    }
}

struct BucketState {
    tokens: f64,
    last_refill: Instant,
}

/// Async token-bucket rate limiter shared across concurrent download chunk tasks.
pub struct TokenBucket {
    rate_bytes_per_sec: f64,
    burst_bytes: f64,
    state: Mutex<BucketState>,
}

impl TokenBucket {
    pub fn new(speed_limit_mb_s: u32) -> Arc<Self> {
        let rate = (speed_limit_mb_s as f64) * 1024.0 * 1024.0;
        let burst = if rate > 0.0 {
            rate.max(65_536.0)
        } else {
            0.0
        };
        Arc::new(Self {
            rate_bytes_per_sec: rate,
            burst_bytes: burst,
            state: Mutex::new(BucketState {
                tokens: burst,
                last_refill: Instant::now(),
            }),
        })
    }

    pub async fn acquire(&self, bytes: usize, control: &DownloadControl) -> bool {
        if self.rate_bytes_per_sec <= 0.0 || bytes == 0 {
            return control.wait_if_paused().await;
        }

        let need = (bytes as f64).min(self.burst_bytes);
        loop {
            if !control.wait_if_paused().await {
                return false;
            }

            let wait_dur = {
                let mut st = self.state.lock().await;
                let now = Instant::now();
                let elapsed = now.duration_since(st.last_refill).as_secs_f64();
                st.last_refill = now;
                st.tokens = (st.tokens + elapsed * self.rate_bytes_per_sec).min(self.burst_bytes);

                if st.tokens >= need {
                    st.tokens -= need;
                    return true;
                }
                let deficit = need - st.tokens;
                Duration::from_secs_f64((deficit / self.rate_bytes_per_sec).clamp(0.005, 0.25))
            };

            let notified = control.notify.notified();
            tokio::select! {
                _ = tokio::time::sleep(wait_dur) => {}
                _ = notified => {}
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkRange {
    pub start: u64,
    pub end: u64,
    pub downloaded: u64,
}

impl ChunkRange {
    pub fn total_len(&self) -> u64 {
        self.end.saturating_sub(self.start).saturating_add(1)
    }

    pub fn is_complete(&self) -> bool {
        self.downloaded >= self.total_len()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DownloadSidecar {
    url: String,
    etag: Option<String>,
    content_length: u64,
    accept_ranges: bool,
    chunks: Vec<ChunkRange>,
}

#[derive(Debug, Clone)]
pub struct RemoteFileMeta {
    pub content_length: Option<u64>,
    pub etag: Option<String>,
    pub accept_ranges: bool,
}

struct SpeedTracker {
    window_start: Instant,
    window_start_bytes: u64,
    last_speed_bps: f64,
}

impl SpeedTracker {
    fn new(initial_bytes: u64) -> Self {
        Self {
            window_start: Instant::now(),
            window_start_bytes: initial_bytes,
            last_speed_bps: 0.0,
        }
    }

    fn update(&mut self, current_bytes: u64, paused: bool) -> (f64, f64) {
        if paused {
            self.window_start = Instant::now();
            self.window_start_bytes = current_bytes;
            self.last_speed_bps = 0.0;
            return (0.0, 0.0);
        }

        let now = Instant::now();
        let elapsed = now.duration_since(self.window_start).as_secs_f64();
        if elapsed >= 0.4 {
            let delta = current_bytes.saturating_sub(self.window_start_bytes) as f64;
            let inst_bps = delta / elapsed;
            self.last_speed_bps = if self.last_speed_bps > 0.0 {
                self.last_speed_bps * 0.45 + inst_bps * 0.55
            } else {
                inst_bps
            };
            if elapsed >= 2.0 {
                self.window_start = now;
                self.window_start_bytes = current_bytes;
            }
        }

        let mb_s = self.last_speed_bps / (1024.0 * 1024.0);
        let mbps = (self.last_speed_bps * 8.0) / 1_000_000.0;
        (mb_s, mbps)
    }
}

pub fn build_download_client(proxy_url: &str) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .http1_only()
        .pool_max_idle_per_host(16)
        .tcp_nodelay(true)
        .user_agent(USER_AGENT);

    let trimmed = proxy_url.trim();
    if !trimmed.is_empty() {
        let safe = config::sanitize_url(trimmed);
        let proxy = reqwest::Proxy::all(trimmed)
            .map_err(|err| format!("Invalid proxy URL ({safe}): {err}"))?;
        builder = builder.proxy(proxy);
    }

    builder
        .build()
        .map_err(|err| format!("Failed to build download HTTP client: {err}"))
}

pub async fn probe_remote_file(
    client: &reqwest::Client,
    url: &str,
) -> Result<RemoteFileMeta, String> {
    if let Ok(resp) = client.head(url).send().await {
        if resp.status().is_success() {
            let headers = resp.headers();
            let content_length = headers
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .filter(|&n| n > 0);
            let etag = headers
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim().to_string());
            let accept_ranges_hdr = headers
                .get(reqwest::header::ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_ascii_lowercase());

            // Only trust HEAD immediately if `Accept-Ranges: bytes` OR `Accept-Ranges: none` is explicit.
            // If `Accept-Ranges` is absent on HEAD, fall through to `GET bytes=0-0` to verify true Range support.
            if let Some(len) = content_length {
                if let Some(ar) = accept_ranges_hdr {
                    if ar.contains("bytes") {
                        return Ok(RemoteFileMeta {
                            content_length: Some(len),
                            etag,
                            accept_ranges: true,
                        });
                    }
                    if ar.contains("none") {
                        return Ok(RemoteFileMeta {
                            content_length: Some(len),
                            etag,
                            accept_ranges: false,
                        });
                    }
                }
            }
        }
    }

    // Fallback (and when HEAD omitted Accept-Ranges): GET bytes=0-0 to reveal total size and Range support.
    let resp = client
        .get(url)
        .header(reqwest::header::RANGE, "bytes=0-0")
        .send()
        .await
        .map_err(|err| format!("Remote probe request failed for '{url}': {err}"))?;

    if !resp.status().is_success() && resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(format!(
            "Server returned HTTP {} for '{}'.",
            resp.status(),
            url
        ));
    }

    let headers = resp.headers();
    let etag = headers
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string());

    if resp.status() == reqwest::StatusCode::PARTIAL_CONTENT {
        let total_from_range = headers
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|cr| cr.rsplit('/').next())
            .and_then(|tot| tot.trim().parse::<u64>().ok())
            .filter(|&n| n > 0)
            .or_else(|| {
                headers
                    .get(reqwest::header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .filter(|&n| n > 1)
            });

        return Ok(RemoteFileMeta {
            content_length: total_from_range,
            etag,
            accept_ranges: true,
        });
    }

    let content_length = headers
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|&n| n > 0);
    let accept_ranges = headers
        .get(reqwest::header::ACCEPT_RANGES)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_lowercase().contains("bytes"))
        .unwrap_or(false);

    Ok(RemoteFileMeta {
        content_length,
        etag,
        accept_ranges,
    })
}

pub fn build_chunk_ranges(total_bytes: u64, threads: u8) -> Vec<ChunkRange> {
    if total_bytes == 0 {
        return Vec::new();
    }
    let min_chunk_size = 512 * 1024;
    let max_useful_threads = (total_bytes / min_chunk_size).max(1);
    let count = (threads.clamp(1, 16) as u64).min(max_useful_threads).max(1);
    let base = total_bytes / count;
    let rem = total_bytes % count;

    let mut ranges = Vec::with_capacity(count as usize);
    let mut offset = 0u64;
    for idx in 0..count {
        let len = base + u64::from(idx < rem);
        let start = offset;
        let end = offset + len - 1;
        ranges.push(ChunkRange {
            start,
            end,
            downloaded: 0,
        });
        offset = end + 1;
    }
    ranges
}

pub fn part_path_for(dest_file: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", dest_file.display()))
}

pub fn sidecar_path_for(dest_file: &Path) -> PathBuf {
    PathBuf::from(format!("{}.fastwu.json", dest_file.display()))
}

fn load_valid_sidecar(
    sidecar_path: &Path,
    part_path: &Path,
    url: &str,
    meta: &RemoteFileMeta,
) -> Option<DownloadSidecar> {
    if !sidecar_path.is_file() || !part_path.is_file() {
        return None;
    }
    let raw = fs::read_to_string(sidecar_path).ok()?;
    let sidecar: DownloadSidecar = serde_json::from_str(&raw).ok()?;
    let expected_len = meta.content_length?;

    if sidecar.url != url || sidecar.content_length != expected_len || sidecar.chunks.is_empty() {
        return None;
    }
    if let (Some(old_etag), Some(new_etag)) = (&sidecar.etag, &meta.etag) {
        if old_etag != new_etag {
            return None;
        }
    }
    let part_len = fs::metadata(part_path).ok()?.len();
    if part_len != expected_len {
        return None;
    }
    Some(sidecar)
}

fn save_sidecar(sidecar_path: &Path, sidecar: &DownloadSidecar) {
    if let Ok(json) = serde_json::to_string_pretty(sidecar) {
        let _ = fs::write(sidecar_path, json);
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn download_file_native<F>(
    client: &reqwest::Client,
    url: &str,
    dest_file: &Path,
    threads: u8,
    speed_limit_mb_s: u32,
    control: &Arc<DownloadControl>,
    pre_probed: Option<RemoteFileMeta>,
    mut on_progress: F,
) -> Result<(), DownloadError>
where
    F: FnMut(u64, Option<u64>, f64, f64, Option<u64>, bool) + Send,
{
    if let Some(parent) = dest_file.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| DownloadError::Failed(format!("Failed to create cache dir: {err}")))?;
    }

    let meta = match pre_probed {
        Some(m) if m.content_length.is_some() => m,
        _ => probe_remote_file(client, url)
            .await
            .map_err(DownloadError::Failed)?,
    };

    if dest_file.is_file() {
        if let (Some(expected), Ok(existing)) = (meta.content_length, fs::metadata(dest_file)) {
            if existing.len() == expected {
                if system::extract_catalog_sha1_suffix(&dest_file.to_string_lossy()).is_some() {
                    let check_path = dest_file.to_path_buf();
                    match tokio::task::spawn_blocking(move || system::verify_catalog_sha1(&check_path))
                        .await
                    {
                        Ok(Ok(system::CatalogHashCheck::Matched(sha1))) => {
                            logger::info(&format!(
                                "Using SHA-1 verified cached file '{}' ({expected} bytes, sha1={sha1}).",
                                dest_file.display()
                            ));
                            on_progress(expected, Some(expected), 0.0, 0.0, Some(0), false);
                            return Ok(());
                        }
                        Ok(Ok(system::CatalogHashCheck::Mismatch {
                            expected: exp_h,
                            actual: act_h,
                        })) => {
                            logger::warn(&format!(
                                "Cached file '{}' failed SHA-1 check (expected={exp_h}, actual={act_h}); removing before re-download.",
                                dest_file.display()
                            ));
                            let _ = fs::remove_file(dest_file);
                        }
                        _ => {}
                    }
                } else {
                    logger::info(&format!(
                        "Using cached file '{}' ({expected} bytes).",
                        dest_file.display()
                    ));
                    on_progress(expected, Some(expected), 0.0, 0.0, Some(0), false);
                    return Ok(());
                }
            }
        }
    }

    let part_path = part_path_for(dest_file);
    let sidecar_path = sidecar_path_for(dest_file);

    let Some(total_bytes) = meta.content_length else {
        return download_unbounded_stream(
            client,
            url,
            dest_file,
            &part_path,
            speed_limit_mb_s,
            control,
            on_progress,
        )
        .await;
    };

    let mut sidecar = if let Some(existing) = load_valid_sidecar(&sidecar_path, &part_path, url, &meta)
    {
        let resumed_bytes: u64 = existing.chunks.iter().map(|c| c.downloaded).sum();
        logger::info(&format!(
            "Resuming '{}' from {resumed_bytes}/{total_bytes} bytes ({} chunks).",
            dest_file.display(),
            existing.chunks.len()
        ));
        existing
    } else {
        let effective_threads = if meta.accept_ranges && total_bytes >= 1_048_576 {
            threads
        } else {
            1
        };
        let chunks = build_chunk_ranges(total_bytes, effective_threads);
        logger::info(&format!(
            "Starting native download '{}' ({total_bytes} bytes, accept_ranges={}, {} stream(s)).",
            dest_file.display(),
            meta.accept_ranges,
            chunks.len()
        ));
        DownloadSidecar {
            url: url.to_string(),
            etag: meta.etag.clone(),
            content_length: total_bytes,
            accept_ranges: meta.accept_ranges,
            chunks,
        }
    };

    let initial_downloaded: u64 = sidecar.chunks.iter().map(|c| c.downloaded).sum();
    let total_downloaded = Arc::new(AtomicU64::new(initial_downloaded));
    let chunk_progress: Arc<Vec<AtomicU64>> = Arc::new(
        sidecar
            .chunks
            .iter()
            .map(|c| AtomicU64::new(c.downloaded))
            .collect(),
    );

    let part_file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&part_path)
        .map_err(|err| {
            DownloadError::Failed(format!("Failed to open '{}': {err}", part_path.display()))
        })?;
    part_file.set_len(total_bytes).map_err(|err| {
        DownloadError::Failed(format!("Failed to pre-allocate '{}': {err}", part_path.display()))
    })?;
    let shared_file = Arc::new(part_file);
    save_sidecar(&sidecar_path, &sidecar);

    let bucket = TokenBucket::new(speed_limit_mb_s);
    let mut handles = Vec::new();
    for (idx, chunk) in sidecar.chunks.iter().enumerate() {
        if chunk.is_complete() {
            continue;
        }
        let client_c = client.clone();
        let url_c = url.to_string();
        let file_c = Arc::clone(&shared_file);
        let chunk_prog_c = Arc::clone(&chunk_progress);
        let total_dl_c = Arc::clone(&total_downloaded);
        let bucket_c = Arc::clone(&bucket);
        let control_c = Arc::clone(control);
        let use_range = sidecar.accept_ranges;
        let start = chunk.start;
        let end = chunk.end;

        handles.push(tokio::spawn(async move {
            download_chunk_task(
                idx,
                start,
                end,
                client_c,
                url_c,
                use_range,
                file_c,
                chunk_prog_c,
                total_dl_c,
                bucket_c,
                control_c,
            )
            .await
        }));
    }

    let mut tracker = SpeedTracker::new(initial_downloaded);
    let mut last_sidecar_flush = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    while handles.iter().any(|h| !h.is_finished()) {
        tick.tick().await;
        let current = total_downloaded.load(Ordering::Relaxed);
        let paused = control.is_paused();
        let (mb_s, mbps) = tracker.update(current, paused);
        let remaining = total_bytes.saturating_sub(current);
        let eta = if !paused && mb_s > 0.001 {
            Some(((remaining as f64) / (mb_s * 1024.0 * 1024.0)).ceil() as u64)
        } else {
            None
        };
        on_progress(current, Some(total_bytes), mb_s, mbps, eta, paused);

        if paused || last_sidecar_flush.elapsed() >= Duration::from_secs(1) {
            for (idx, ch) in sidecar.chunks.iter_mut().enumerate() {
                ch.downloaded = chunk_progress[idx].load(Ordering::Relaxed);
            }
            save_sidecar(&sidecar_path, &sidecar);
            last_sidecar_flush = Instant::now();
        }
    }

    let mut first_error: Option<DownloadError> = None;
    for handle in handles {
        match handle.await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
            Err(join_err) => {
                if first_error.is_none() {
                    first_error = Some(DownloadError::Failed(format!(
                        "Chunk worker panicked: {join_err}"
                    )));
                }
            }
        }
    }

    for (idx, ch) in sidecar.chunks.iter_mut().enumerate() {
        ch.downloaded = chunk_progress[idx].load(Ordering::Relaxed);
    }
    save_sidecar(&sidecar_path, &sidecar);
    let _ = shared_file.sync_all();
    drop(shared_file);

    if let Some(err) = first_error {
        return Err(err);
    }
    if control.is_cancelled() {
        return Err(DownloadError::Cancelled);
    }

    finalize_part_file(&part_path, dest_file, Some(&sidecar_path))?;
    on_progress(total_bytes, Some(total_bytes), 0.0, 0.0, Some(0), false);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn download_chunk_task(
    idx: usize,
    start: u64,
    end: u64,
    client: reqwest::Client,
    url: String,
    use_range: bool,
    file: Arc<File>,
    chunk_progress: Arc<Vec<AtomicU64>>,
    total_downloaded: Arc<AtomicU64>,
    bucket: Arc<TokenBucket>,
    control: Arc<DownloadControl>,
) -> Result<(), DownloadError> {
    const WRITE_BUFFER_THRESHOLD: usize = 256 * 1024;
    let mut retries_left = 3u8;

    loop {
        if !control.wait_if_paused().await {
            return Err(DownloadError::Cancelled);
        }

        let already = chunk_progress[idx].load(Ordering::Relaxed);
        let cur_offset = start.saturating_add(already);
        if cur_offset > end {
            return Ok(());
        }

        let mut req = client.get(&url);
        if use_range {
            req = req.header(reqwest::header::RANGE, format!("bytes={cur_offset}-{end}"));
        }

        let resp = tokio::select! {
            biased;
            _ = control.cancelled() => {
                return Err(DownloadError::Cancelled);
            }
            res = req.send() => match res {
                Ok(r) => r,
                Err(err) => {
                    if control.is_cancelled() {
                        return Err(DownloadError::Cancelled);
                    }
                    if retries_left > 0 {
                        retries_left -= 1;
                        tokio::time::sleep(Duration::from_millis(600)).await;
                        continue;
                    }
                    return Err(DownloadError::Failed(format!(
                        "HTTP chunk request failed: {err}"
                    )));
                }
            }
        };

        if use_range && cur_offset > 0 && resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            return Err(DownloadError::Failed(format!(
                "Server ignored Range header (HTTP {}) at offset {cur_offset} for '{}'.",
                resp.status(),
                url
            )));
        }

        if !resp.status().is_success() && resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            return Err(DownloadError::Failed(format!(
                "Server returned HTTP {} while downloading '{}'.",
                resp.status(),
                url
            )));
        }

        let mut stream = resp.bytes_stream();
        let mut write_pos = cur_offset;
        let mut local_written = 0u64;
        let mut write_buf: Vec<u8> = Vec::with_capacity(WRITE_BUFFER_THRESHOLD + 65_536);
        let mut reconnect_for_pause = false;

        let flush_buf = |buf: &mut Vec<u8>,
                         pos: &mut u64,
                         written_acc: &mut u64|
         -> Result<(), DownloadError> {
            if buf.is_empty() {
                return Ok(());
            }
            write_all_at(&file, buf, *pos).map_err(|err| {
                DownloadError::Failed(format!("Disk write error at offset {}: {err}", *pos))
            })?;
            let delta = buf.len() as u64;
            *pos += delta;
            *written_acc += delta;
            buf.clear();
            total_downloaded.fetch_add(delta, Ordering::Relaxed);
            chunk_progress[idx].store(already + *written_acc, Ordering::Relaxed);
            Ok(())
        };

        while let Some(chunk_res) = stream.next().await {
            if control.is_cancelled() {
                let _ = flush_buf(&mut write_buf, &mut write_pos, &mut local_written);
                return Err(DownloadError::Cancelled);
            }
            if control.is_paused() {
                flush_buf(&mut write_buf, &mut write_pos, &mut local_written)?;
                reconnect_for_pause = true;
                break;
            }

            let bytes = match chunk_res {
                Ok(b) => b,
                Err(err) => {
                    flush_buf(&mut write_buf, &mut write_pos, &mut local_written)?;
                    if control.is_cancelled() {
                        return Err(DownloadError::Cancelled);
                    }
                    if retries_left > 0 {
                        retries_left -= 1;
                        reconnect_for_pause = true;
                        break;
                    }
                    return Err(DownloadError::Failed(format!(
                        "Stream read error during download: {err}"
                    )));
                }
            };

            if bytes.is_empty() {
                continue;
            }
            if !bucket.acquire(bytes.len(), &control).await {
                let _ = flush_buf(&mut write_buf, &mut write_pos, &mut local_written);
                return Err(DownloadError::Cancelled);
            }

            let committed_end = write_pos.saturating_add(write_buf.len() as u64);
            if committed_end > end {
                break;
            }
            let remaining_in_chunk = end.saturating_sub(committed_end).saturating_add(1);
            let slice_len = (bytes.len() as u64).min(remaining_in_chunk) as usize;
            if slice_len == 0 {
                break;
            }

            write_buf.extend_from_slice(&bytes[..slice_len]);
            if write_buf.len() >= WRITE_BUFFER_THRESHOLD {
                flush_buf(&mut write_buf, &mut write_pos, &mut local_written)?;
            }

            if write_pos.saturating_add(write_buf.len() as u64) > end {
                flush_buf(&mut write_buf, &mut write_pos, &mut local_written)?;
                break;
            }
        }

        flush_buf(&mut write_buf, &mut write_pos, &mut local_written)?;

        if reconnect_for_pause {
            if !use_range {
                // Non-Range stream cannot resume mid-body cleanly; reset and restart when resumed.
                let prev = chunk_progress[idx].swap(0, Ordering::Relaxed);
                total_downloaded.fetch_sub(prev, Ordering::Relaxed);
            }
            continue;
        }

        return Ok(());
    }
}

fn write_all_at(file: &File, mut data: &[u8], mut offset: u64) -> std::io::Result<()> {
    while !data.is_empty() {
        let written = file.seek_write(data, offset)?;
        if written == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "seek_write returned 0 bytes",
            ));
        }
        data = &data[written..];
        offset += written as u64;
    }
    Ok(())
}

async fn download_unbounded_stream<F>(
    client: &reqwest::Client,
    url: &str,
    dest_file: &Path,
    part_path: &Path,
    speed_limit_mb_s: u32,
    control: &Arc<DownloadControl>,
    mut on_progress: F,
) -> Result<(), DownloadError>
where
    F: FnMut(u64, Option<u64>, f64, f64, Option<u64>, bool) + Send,
{
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|err| DownloadError::Failed(format!("Download request failed: {err}")))?;
    if !resp.status().is_success() {
        return Err(DownloadError::Failed(format!(
            "Server returned HTTP {} for '{}'.",
            resp.status(),
            url
        )));
    }

    let mut out = File::create(part_path).map_err(|err| {
        DownloadError::Failed(format!("Failed to create '{}': {err}", part_path.display()))
    })?;
    let bucket = TokenBucket::new(speed_limit_mb_s);
    let mut stream = resp.bytes_stream();
    let mut downloaded = 0u64;
    let mut tracker = SpeedTracker::new(0);
    let mut last_emit = Instant::now();

    while let Some(chunk_res) = stream.next().await {
        if !control.wait_if_paused().await {
            return Err(DownloadError::Cancelled);
        }
        let bytes = chunk_res
            .map_err(|err| DownloadError::Failed(format!("Download stream error: {err}")))?;
        if !bucket.acquire(bytes.len(), control).await {
            return Err(DownloadError::Cancelled);
        }
        out.write_all(&bytes)
            .map_err(|err| DownloadError::Failed(format!("Failed to write file: {err}")))?;
        downloaded += bytes.len() as u64;

        if last_emit.elapsed() >= Duration::from_millis(250) {
            let (mb_s, mbps) = tracker.update(downloaded, control.is_paused());
            on_progress(downloaded, None, mb_s, mbps, None, control.is_paused());
            last_emit = Instant::now();
        }
    }

    out.flush()
        .map_err(|err| DownloadError::Failed(format!("Failed to flush output: {err}")))?;
    out.sync_all()
        .map_err(|err| DownloadError::Failed(format!("Failed to sync output: {err}")))?;
    drop(out);

    finalize_part_file(part_path, dest_file, None)?;
    on_progress(downloaded, Some(downloaded), 0.0, 0.0, Some(0), false);
    Ok(())
}

fn finalize_part_file(
    part_path: &Path,
    dest_file: &Path,
    sidecar_path: Option<&Path>,
) -> Result<(), DownloadError> {
    if dest_file.exists() {
        let _ = fs::remove_file(dest_file);
    }
    fs::rename(part_path, dest_file).map_err(|err| {
        DownloadError::Failed(format!(
            "Failed to finalize '{}' -> '{}': {err}",
            part_path.display(),
            dest_file.display()
        ))
    })?;
    if let Some(sc) = sidecar_path {
        let _ = fs::remove_file(sc);
    }
    Ok(())
}

/// Downloads the official Windows `aria2c` release archive, verifies its SHA-256 against
/// `ARIA2_ZIP_SHA256`, and extracts `aria2c.exe` into `<data_dir>\tools\aria2c.exe`.
pub async fn download_and_install_aria2<F>(
    data_dir: &Path,
    proxy_url: &str,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(Option<f32>, StatusMessage) + Send,
{
    let tools_dir = data_dir.join("tools");
    fs::create_dir_all(&tools_dir)
        .map_err(|err| format!("Failed to create tools directory: {err}"))?;

    let zip_tmp = tools_dir.join(format!("aria2-{ARIA2_VERSION}.zip.tmp"));
    let target_exe = aria2_exe_path(data_dir);

    logger::info(&format!(
        "Downloading aria2c v{ARIA2_VERSION} from {ARIA2_DOWNLOAD_URL}."
    ));
    let dl_msg = StatusMessage::DownloadingAria2 {
        version: ARIA2_VERSION.to_string(),
    };
    on_progress(Some(0.0), dl_msg.clone());

    let client = build_download_client(proxy_url)?;
    let resp = client
        .get(ARIA2_DOWNLOAD_URL)
        .send()
        .await
        .map_err(|err| format!("Failed to download aria2c archive: {err}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub returned HTTP {} for aria2c archive.",
            resp.status()
        ));
    }

    let total_len = resp.content_length();
    let mut file = File::create(&zip_tmp)
        .map_err(|err| format!("Failed to create temp file '{}': {err}", zip_tmp.display()))?;
    let mut hasher = Sha256::new();
    let mut stream = resp.bytes_stream();
    let mut downloaded = 0u64;
    let mut last_emit = Instant::now();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|err| {
            let _ = fs::remove_file(&zip_tmp);
            format!("Error reading aria2c archive stream: {err}")
        })?;
        hasher.update(&bytes);
        if let Err(err) = file.write_all(&bytes) {
            let _ = fs::remove_file(&zip_tmp);
            return Err(format!("Failed writing temp aria2c archive: {err}"));
        }
        downloaded += bytes.len() as u64;

        if last_emit.elapsed() >= Duration::from_millis(200) {
            let frac = total_len.map(|tot| (downloaded as f32 / tot.max(1) as f32).clamp(0.0, 0.95));
            on_progress(frac, dl_msg.clone());
            last_emit = Instant::now();
        }
    }
    let _ = file.flush();
    let _ = file.sync_all();
    drop(file);

    let actual_hash = hex_lower(&hasher.finalize());
    if actual_hash != ARIA2_ZIP_SHA256 {
        let _ = fs::remove_file(&zip_tmp);
        logger::error(&format!(
            "aria2c SHA-256 verification failed: expected={ARIA2_ZIP_SHA256}, actual={actual_hash}"
        ));
        return Err(format!(
            "Security check failed: aria2c archive SHA-256 mismatch (expected {ARIA2_ZIP_SHA256}, got {actual_hash})."
        ));
    }

    on_progress(Some(0.97), StatusMessage::ExtractingAria2);

    let zip_tmp_clone = zip_tmp.clone();
    let target_clone = target_exe.clone();
    let extract_res = tokio::task::spawn_blocking(move || {
        extract_aria2_from_zip(&zip_tmp_clone, &target_clone)?;
        let _ = fs::remove_file(&zip_tmp_clone);
        Ok::<(), String>(())
    })
    .await
    .map_err(|err| format!("Extraction task panicked: {err}"))?;

    if let Err(err) = extract_res {
        let _ = fs::remove_file(&zip_tmp);
        return Err(err);
    }

    logger::info(&format!(
        "Verified SHA-256 and installed aria2c.exe to '{}'.",
        target_exe.display()
    ));
    Ok(target_exe)
}

fn extract_aria2_from_zip(zip_path: &Path, dest_exe: &Path) -> Result<(), String> {
    let file = File::open(zip_path)
        .map_err(|err| format!("Failed to open downloaded zip '{}': {err}", zip_path.display()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|err| format!("Invalid aria2c ZIP archive: {err}"))?;

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|err| format!("Failed reading ZIP entry {idx}: {err}"))?;
        let name = entry.name().replace('\\', "/");
        if name.eq_ignore_ascii_case("aria2c.exe") || name.to_ascii_lowercase().ends_with("/aria2c.exe")
        {
            let tmp_exe = dest_exe.with_extension("exe.tmp");
            let mut out = File::create(&tmp_exe)
                .map_err(|err| format!("Failed creating '{}': {err}", tmp_exe.display()))?;
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = entry
                    .read(&mut buf)
                    .map_err(|err| format!("Failed decompressing aria2c.exe: {err}"))?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])
                    .map_err(|err| format!("Failed writing aria2c.exe: {err}"))?;
            }
            drop(out);
            if dest_exe.exists() {
                let _ = fs::remove_file(dest_exe);
            }
            fs::rename(&tmp_exe, dest_exe)
                .map_err(|err| format!("Failed finalizing aria2c.exe: {err}"))?;
            return Ok(());
        }
    }

    Err("aria2c.exe was not found inside the downloaded archive.".to_string())
}

pub fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub async fn download_file_aria2<F>(
    aria2_path: &Path,
    url: &str,
    dest_file: &Path,
    threads: u8,
    speed_limit_mb_s: u32,
    proxy_url: &str,
    control: &Arc<DownloadControl>,
    mut on_progress: F,
) -> Result<(), DownloadError>
where
    F: FnMut(u64, Option<u64>, f64, f64, Option<u64>, bool) + Send,
{
    let dest_dir = dest_file
        .parent()
        .ok_or_else(|| DownloadError::Failed("Invalid destination path".to_string()))?;
    let filename = dest_file
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| DownloadError::Failed("Invalid destination filename".to_string()))?;

    fs::create_dir_all(dest_dir)
        .map_err(|err| DownloadError::Failed(format!("Failed creating cache dir: {err}")))?;

    let threads_str = threads.clamp(1, 16).to_string();
    let dir_str = dest_dir.to_string_lossy().into_owned();

    loop {
        if !control.wait_if_paused().await {
            return Err(DownloadError::Cancelled);
        }

        let mut cmd = tokio::process::Command::new(aria2_path);
        cmd.args([
            "-x",
            &threads_str,
            "-s",
            &threads_str,
            "-k",
            "1M",
            "-c",
            "--file-allocation=none",
            "--summary-interval=1",
            "--console-log-level=notice",
            "--download-result=hide",
            "--dir",
            &dir_str,
            "--out",
            filename,
        ]);

        if speed_limit_mb_s > 0 {
            cmd.arg(format!("--max-download-limit={speed_limit_mb_s}M"));
        }
        if !proxy_url.trim().is_empty() {
            cmd.arg(format!("--all-proxy={}", proxy_url.trim()));
        }
        cmd.arg(url);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
        cmd.kill_on_drop(true);

        let mut child = cmd.spawn().map_err(|err| {
            DownloadError::Failed(format!(
                "Failed to spawn aria2c.exe ({}): {err}",
                aria2_path.display()
            ))
        })?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let stderr_buf = Arc::new(Mutex::new(String::new()));
        let stderr_clone = Arc::clone(&stderr_buf);

        if let Some(err_stream) = stderr {
            tokio::spawn(async move {
                let mut reader = BufReader::new(err_stream).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let mut guard = stderr_clone.lock().await;
                    if guard.len() < 4096 {
                        guard.push_str(&line);
                        guard.push('\n');
                    }
                }
            });
        }

        let mut paused_mid_run = false;
        if let Some(mut out_stream) = stdout {
            let mut line_buf = Vec::with_capacity(512);
            let mut byte_buf = [0u8; 512];
            let mut tick = tokio::time::interval(Duration::from_millis(250));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    _ = tick.tick() => {
                        if control.is_cancelled() {
                            let _ = child.kill().await;
                            return Err(DownloadError::Cancelled);
                        }
                        if control.is_paused() {
                            paused_mid_run = true;
                            let _ = child.kill().await;
                            on_progress(0, None, 0.0, 0.0, None, true);
                            break;
                        }
                    }
                    read_res = out_stream.read(&mut byte_buf) => {
                        match read_res {
                            Ok(0) => break,
                            Ok(n) => {
                                for &b in &byte_buf[..n] {
                                    if b == b'\r' || b == b'\n' {
                                        if !line_buf.is_empty() {
                                            let line = String::from_utf8_lossy(&line_buf);
                                            if let Some(parsed) = parse_aria2_progress_line(&line) {
                                                on_progress(
                                                    parsed.downloaded,
                                                    parsed.total,
                                                    parsed.speed_mb_s,
                                                    parsed.speed_mbps,
                                                    parsed.eta_seconds,
                                                    false,
                                                );
                                            }
                                            line_buf.clear();
                                        }
                                    } else if line_buf.len() < 1024 {
                                        line_buf.push(b);
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
        }

        let status = child
            .wait()
            .await
            .map_err(|err| DownloadError::Failed(format!("aria2c wait error: {err}")))?;

        if control.is_cancelled() {
            return Err(DownloadError::Cancelled);
        }
        if paused_mid_run || control.is_paused() {
            continue;
        }

        if status.success() {
            let final_size = fs::metadata(dest_file).map(|m| m.len()).ok();
            if let Some(sz) = final_size {
                on_progress(sz, Some(sz), 0.0, 0.0, Some(0), false);
            }
            return Ok(());
        }

        let stderr_text = stderr_buf.lock().await.clone();
        return Err(DownloadError::Failed(format!(
            "aria2c exited with code {}: {}",
            status.code().unwrap_or(-1),
            stderr_text.trim()
        )));
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedAria2Progress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed_mb_s: f64,
    pub speed_mbps: f64,
    pub eta_seconds: Option<u64>,
}

/// Parses aria2c inline progress lines such as:
/// `[#2089b0 400MiB/640MiB(62%) CN:8 DL:45.2MiB ETA:5s]`
pub fn parse_aria2_progress_line(line: &str) -> Option<ParsedAria2Progress> {
    let trimmed = line.trim();
    if !trimmed.contains('[') || !trimmed.contains('/') {
        return None;
    }

    let mut downloaded = None;
    let mut total = None;
    let mut speed_mb_s = 0.0;
    let mut speed_mbps = 0.0;
    let mut eta_seconds = None;

    for token in trimmed
        .trim_matches(|c| c == '[' || c == ']')
        .split_whitespace()
    {
        if token.contains('/') && !token.starts_with("http") {
            let clean = token.split('(').next().unwrap_or(token);
            let mut parts = clean.split('/');
            if let (Some(dl_s), Some(tot_s)) = (parts.next(), parts.next()) {
                downloaded = parse_human_bytes(dl_s);
                total = parse_human_bytes(tot_s);
            }
        } else if let Some(dl_rate) = token.strip_prefix("DL:") {
            if let Some(bytes_per_sec) = parse_human_bytes(dl_rate) {
                let bps = bytes_per_sec as f64;
                speed_mb_s = bps / (1024.0 * 1024.0);
                speed_mbps = (bps * 8.0) / 1_000_000.0;
            }
        } else if let Some(eta_tok) = token.strip_prefix("ETA:") {
            eta_seconds = parse_eta_token(eta_tok);
        }
    }

    downloaded.map(|dl| ParsedAria2Progress {
        downloaded: dl,
        total,
        speed_mb_s,
        speed_mbps,
        eta_seconds,
    })
}

fn parse_human_bytes(tok: &str) -> Option<u64> {
    let clean = tok.trim().trim_end_matches("/s");
    let split_at = clean
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(clean.len());
    if split_at == 0 {
        return None;
    }
    let val: f64 = clean[..split_at].parse().ok()?;
    let unit = clean[split_at..].to_ascii_lowercase();
    let mult = match unit.as_str() {
        "" | "b" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((val * mult).round() as u64)
}

fn parse_eta_token(tok: &str) -> Option<u64> {
    let mut total_secs = 0u64;
    let mut num_buf = String::new();
    for ch in tok.chars() {
        if ch.is_ascii_digit() {
            num_buf.push(ch);
        } else if !num_buf.is_empty() {
            let val: u64 = num_buf.parse().ok()?;
            num_buf.clear();
            match ch {
                'h' | 'H' => total_secs += val * 3600,
                'm' | 'M' => total_secs += val * 60,
                's' | 'S' => total_secs += val,
                _ => {}
            }
        }
    }
    if total_secs > 0 {
        Some(total_secs)
    } else {
        None
    }
}

/// Downloads all selected Catalog update bundles (including multi-file Checkpoint updates into
/// `<cache_dir>\<KB_ID>\`), honoring disk pre-flight checks against real Catalog/probed sizes
/// (never WUA's inflated `MaxDownloadSize`), SHA-1 cache reuse, sleep guard, and Download Only verification.
pub async fn download_update_bundles<F>(
    items: &[UpdateItem],
    cfg: &DownloadJobConfig,
    control: &Arc<DownloadControl>,
    mut on_progress: F,
) -> Result<(PathBuf, Vec<DownloadedPackage>), DownloadError>
where
    F: FnMut(DownloadProgressSample) + Send,
{
    if items.is_empty() {
        return Err(DownloadError::Failed(
            "No Catalog items selected to download.".to_string(),
        ));
    }

    let _sleep_guard = system::SleepGuard::acquire();
    // Compute pre-flight total strictly from real Catalog/Content-Length sizes (NEVER WUA MaxDownloadSize).
    let expected_total: u64 = items
        .iter()
        .map(|u| {
            let file_sum: u64 = u.catalog_files.iter().filter_map(|f| f.size_bytes).sum();
            if file_sum > 0 {
                file_sum
            } else {
                u.catalog_size_bytes.unwrap_or(0)
            }
        })
        .sum();

    system::check_preflight_disk_space(&cfg.cache_dir, expected_total, false)
        .map_err(|e| DownloadError::FailedStatus(e.to_status_message()))?;

    fs::create_dir_all(&cfg.cache_dir).map_err(|err| {
        DownloadError::Failed(format!(
            "Failed to create cache directory '{}': {err}",
            cfg.cache_dir.display()
        ))
    })?;

    let use_aria2 = cfg.engine == DownloadEngine::Aria2 && is_aria2_installed(&cfg.data_dir);
    if cfg.engine == DownloadEngine::Aria2 && !use_aria2 {
        logger::warn("aria2c engine selected but aria2c.exe is not installed; falling back to native Rust engine.");
    }

    let client = build_download_client(&cfg.proxy_url).map_err(DownloadError::Failed)?;
    let aria2_path = aria2_exe_path(&cfg.data_dir);

    let mut completed_bytes_so_far = 0u64;
    let mut downloaded_packages = Vec::new();
    let mut last_output_dir = cfg.cache_dir.clone();
    let total_files_overall: usize = items.iter().map(|i| i.catalog_files.len()).sum();

    for item in items {
        let (headline, kb_tag) = format_update_headline(item);
        let kb_folder_name = item
            .kb_ids
            .first()
            .cloned()
            .unwrap_or_else(|| "Update".to_string());
        let item_dir = cfg.cache_dir.join(sanitize_folder_name(&kb_folder_name));
        fs::create_dir_all(&item_dir).map_err(|err| {
            DownloadError::Failed(format!(
                "Failed creating KB folder '{}': {err}",
                item_dir.display()
            ))
        })?;
        last_output_dir = item_dir.clone();

        let item_file_count = item.catalog_files.len().max(1);
        let bundle_id = (item_file_count > 1).then(|| item.update_id.clone());
        let mut sorted_files = item.catalog_files.clone();
        catalog::sort_checkpoint_files(&mut sorted_files, &kb_tag);
        for (item_file_idx, file_ref) in sorted_files.iter().enumerate() {
            let file_step = item_file_idx + 1;
            let file_role = determine_package_file_role(
                item_file_idx,
                item_file_count,
                &kb_tag,
                &file_ref.filename,
            );
            let dest_file = item_dir.join(sanitize_folder_name(&file_ref.filename));

            let headline_msg = StatusMessage::PackageHeadline {
                headline: headline.clone(),
            };
            let detail_msg = StatusMessage::PackageDownloadDetail {
                index: file_step,
                total: item_file_count,
                role: file_role,
            };
            let compact_msg = StatusMessage::CompactPackageStep {
                label: kb_tag.clone(),
                index: file_step,
                total: item_file_count,
            };

            let mut reuse_cached = false;
            let has_sha1_suffix =
                system::extract_catalog_sha1_suffix(&file_ref.filename).is_some();
            if dest_file.is_file() && has_sha1_suffix {
                let check_path = dest_file.clone();
                if let Ok(Ok(res)) =
                    tokio::task::spawn_blocking(move || system::verify_catalog_sha1(&check_path))
                        .await
                {
                    match res {
                        system::CatalogHashCheck::Matched(sha1) => {
                            logger::info(&format!(
                                "Reusing cached package '{}' (Catalog SHA-1 verified: {sha1}).",
                                dest_file.display()
                            ));
                            reuse_cached = true;
                        }
                        system::CatalogHashCheck::Mismatch { expected, actual } => {
                            logger::warn(&format!(
                                "Cached package '{}' failed SHA-1 check (expected={expected}, actual={actual}); deleting corrupted file.",
                                dest_file.display()
                            ));
                            let _ = fs::remove_file(&dest_file);
                        }
                        system::CatalogHashCheck::NoSuffix => {}
                    }
                }
            }

            let mut file_total_seen = file_ref.size_bytes;
            let mut progress_cb =
                |dl: u64, tot: Option<u64>, mb_s: f64, mbps: f64, eta: Option<u64>, paused: bool| {
                    file_total_seen = tot.or(file_total_seen);
                    let agg_dl = completed_bytes_so_far.saturating_add(dl);
                    let agg_tot = if total_files_overall == 1 {
                        tot.or(file_ref.size_bytes)
                    } else if expected_total > 0 {
                        Some(expected_total.max(agg_dl))
                    } else {
                        tot.map(|t| completed_bytes_so_far.saturating_add(t))
                    };
                    let fraction = agg_tot
                        .filter(|&t| t > 0)
                        .map(|t| (agg_dl as f32 / t as f32).clamp(0.0, 1.0));

                    on_progress(DownloadProgressSample {
                        message: headline_msg.clone(),
                        detail: Some(detail_msg.clone()),
                        technical_filename: Some(file_ref.filename.clone()),
                        compact_label: Some(compact_msg.clone()),
                        downloaded_bytes: agg_dl,
                        total_bytes: agg_tot,
                        fraction,
                        speed_mb_s: mb_s,
                        speed_mbps: mbps,
                        eta_seconds: eta,
                        is_paused: paused,
                    });
                };

            if reuse_cached {
                let cached_len = fs::metadata(&dest_file)
                    .map(|m| m.len())
                    .ok()
                    .or(file_ref.size_bytes)
                    .unwrap_or(0);
                progress_cb(cached_len, Some(cached_len), 0.0, 0.0, Some(0), false);
            } else {
                if use_aria2 {
                    download_file_aria2(
                        &aria2_path,
                        &file_ref.url,
                        &dest_file,
                        cfg.threads,
                        cfg.speed_limit_mb_s,
                        &cfg.proxy_url,
                        control,
                        &mut progress_cb,
                    )
                    .await?;
                } else {
                    download_file_native(
                        &client,
                        &file_ref.url,
                        &dest_file,
                        cfg.threads,
                        cfg.speed_limit_mb_s,
                        control,
                        None,
                        &mut progress_cb,
                    )
                    .await?;
                }

                if has_sha1_suffix {
                    let verify_path = dest_file.clone();
                    match tokio::task::spawn_blocking(move || {
                        system::verify_catalog_sha1(&verify_path)
                    })
                    .await
                    .map_err(|err| {
                        DownloadError::Failed(format!("SHA-1 verification task failed: {err}"))
                    })?
                    .map_err(DownloadError::Failed)?
                    {
                        system::CatalogHashCheck::Matched(sha1) => {
                            logger::info(&format!(
                                "Catalog SHA-1 verified for '{}' (sha1={sha1}).",
                                file_ref.filename
                            ));
                        }
                        system::CatalogHashCheck::Mismatch { expected, actual } => {
                            let _ = fs::remove_file(&dest_file);
                            return Err(DownloadError::Failed(format!(
                                "Downloaded file '{}' failed SHA-1 verification (expected {expected}, got {actual}). Corrupted file was removed.",
                                file_ref.filename
                            )));
                        }
                        system::CatalogHashCheck::NoSuffix => {}
                    }
                }
            }

            let actual_len = fs::metadata(&dest_file)
                .map(|m| m.len())
                .ok()
                .or(file_total_seen)
                .unwrap_or(0);
            completed_bytes_so_far = completed_bytes_so_far.saturating_add(actual_len);
            downloaded_packages.push(DownloadedPackage {
                path: dest_file,
                update_headline: headline.clone(),
                kb_tag: kb_tag.clone(),
                file_index: file_step,
                file_total: item_file_count,
                file_role,
                raw_filename: file_ref.filename.clone(),
                bundle_id: bundle_id.clone(),
            });
        }
    }

    if cfg.download_only {
        for pkg in &downloaded_packages {
            on_progress(DownloadProgressSample {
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
                downloaded_bytes: completed_bytes_so_far,
                total_bytes: Some(completed_bytes_so_far),
                fraction: Some(1.0),
                speed_mb_s: 0.0,
                speed_mbps: 0.0,
                eta_seconds: Some(0),
                is_paused: false,
            });

            let path_clone = pkg.path.clone();
            tokio::task::spawn_blocking(move || system::verify_microsoft_signature(&path_clone))
                .await
                .map_err(|err| {
                    DownloadError::Failed(format!("Authenticode verification task failed: {err}"))
                })?
                .map_err(DownloadError::Failed)?;
        }
    }

    let output_dir = if items.len() == 1 {
        last_output_dir
    } else {
        cfg.cache_dir.clone()
    };

    Ok((output_dir, downloaded_packages))
}

fn sanitize_folder_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// Removes downloaded `.msu`/`.cab` files after installation when enabled,
/// strictly ignoring cleanup when `download_only` is active.
#[allow(dead_code)]
pub fn cleanup_cached_files(paths: &[PathBuf], auto_delete: bool, download_only: bool) {
    if !auto_delete || download_only {
        return;
    }
    for path in paths {
        if let Err(err) = fs::remove_file(path) {
            logger::warn(&format!(
                "Could not remove cached package '{}': {err}",
                path.display()
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_chunk_ranges_covers_exact_file_size() {
        let chunks = build_chunk_ranges(10 * 1024 * 1024 + 13, 8);
        assert_eq!(chunks.len(), 8);
        assert_eq!(chunks[0].start, 0);
        let total: u64 = chunks.iter().map(ChunkRange::total_len).sum();
        assert_eq!(total, 10 * 1024 * 1024 + 13);
        for pair in chunks.windows(2) {
            assert_eq!(pair[0].end + 1, pair[1].start);
        }
    }

    #[test]
    fn parse_aria2_progress_extracts_bytes_speed_and_eta() {
        let line = "[#2089b0 320MiB/640MiB(50%) CN:8 DL:40MiB ETA:8s]";
        let parsed = parse_aria2_progress_line(line).unwrap();
        assert_eq!(parsed.downloaded, 320 * 1024 * 1024);
        assert_eq!(parsed.total, Some(640 * 1024 * 1024));
        assert!((parsed.speed_mb_s - 40.0).abs() < 0.01);
        assert_eq!(parsed.eta_seconds, Some(8));
    }

    #[test]
    fn cleanup_never_deletes_in_download_only_mode() {
        let tmp = std::env::temp_dir().join(format!("fastwu_keep_test_{}.tmp", std::process::id()));
        fs::write(&tmp, b"keep").unwrap();
        cleanup_cached_files(std::slice::from_ref(&tmp), true, true);
        assert!(tmp.exists());
        cleanup_cached_files(std::slice::from_ref(&tmp), true, false);
        assert!(!tmp.exists());
    }

    #[test]
    fn format_update_headline_and_package_roles_match_checkpoint_rules() {
        let mut item = UpdateItem {
            update_id: "u1".to_string(),
            revision_number: None,
            title: "2026-11 Cumulative Update Preview for Windows 11 Version 24H2 (KB5132057)"
                .to_string(),
            kb_ids: vec!["KB5132057".to_string()],
            category: crate::backend::UpdateCategory::Preview,
            min_download_size: 0,
            max_download_size: 0,
            catalog_size_bytes: None,
            is_mandatory: false,
            is_hidden: false,
            is_downloaded: false,
            support_url: None,
            delivery_method: crate::backend::DeliveryMethod::CatalogDism,
            catalog_id: None,
            catalog_files: Vec::new(),
            catalog_enrich_state: crate::backend::CatalogEnrichState::Idle,
            selected: false,
        };
        let (headline, tag) = format_update_headline(&item);
        assert_eq!(
            headline,
            "KB5132057 — 2026-11 Cumulative Update Preview for Windows 11 Version 24H2"
        );
        assert_eq!(tag, "KB5132057");

        assert_eq!(
            determine_package_file_role(0, 1, "KB5132057", "windows11.0-kb5132057-x64.msu"),
            PackageFileRole::Single
        );
        assert_eq!(
            determine_package_file_role(0, 2, "KB5132057", "windows11.0-kb5043080-x64_abc.msu"),
            PackageFileRole::CheckpointPrerequisite
        );
        assert_eq!(
            determine_package_file_role(1, 2, "KB5132057", "windows11.0-kb5132057-x64_def.msu"),
            PackageFileRole::MainUpdate
        );

        item.kb_ids.clear();
        let (fallback_headline, fallback_tag) = format_update_headline(&item);
        assert_eq!(fallback_tag, "KB5132057");
        assert!(fallback_headline.starts_with("KB5132057 — "));
    }
}
