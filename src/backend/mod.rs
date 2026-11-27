pub mod catalog;
pub mod downloader;
pub mod errors;
pub mod installer;
pub mod iso;
pub mod live_audit;
pub mod maintenance;
pub mod scheduler;
pub mod system;
pub mod updater;
pub mod wua;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui;
use tokio::sync::{mpsc, Notify};

use crate::app::NavTab;
use crate::i18n::{Language, StatusMessage};
use crate::logger;

/// Required `CreateProcess` creation flag so spawned CLI tools never flash a console window.
#[allow(dead_code)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Threshold above which WUA `MaxDownloadSize` / `MinDownloadSize` is clearly inflated (UUP multi-language payloads).
pub const MAX_SANE_WUA_SIZE_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// Cooperative cancellation token for long-running external processes (`dism.exe`, `sfc.exe`, `powershell.exe`).
pub struct TaskCancelToken {
    cancelled: AtomicBool,
    notify: Notify,
    active_pid: Mutex<Option<u32>>,
}

impl TaskCancelToken {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            cancelled: AtomicBool::new(false),
            notify: Notify::new(),
            active_pid: Mutex::new(None),
        })
    }

    pub fn register_pid(&self, pid: Option<u32>) {
        if let Ok(mut slot) = self.active_pid.lock() {
            *slot = pid;
        }
        if self.is_cancelled() {
            if let Some(p) = pid {
                system::kill_process_tree(p);
            }
        }
    }

    pub fn clear_pid(&self) {
        if let Ok(mut slot) = self.active_pid.lock() {
            *slot = None;
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
        if let Ok(mut slot) = self.active_pid.lock() {
            if let Some(pid) = slot.take() {
                system::kill_process_tree(pid);
            }
        }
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
}

#[derive(Debug, Clone)]
pub struct OsMetadata {
    pub product_name: String,
    pub edition_id: String,
    pub display_version: String,
    pub current_build: String,
    pub ubr: u32,
    pub arch: String,
}

impl OsMetadata {
    pub fn placeholder() -> Self {
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "ARM64",
            other => other,
        };
        Self {
            product_name: "Windows".to_string(),
            edition_id: String::new(),
            display_version: String::new(),
            current_build: String::new(),
            ubr: 0,
            arch: arch.to_string(),
        }
    }

    pub fn badge_label(&self) -> String {
        if self.display_version.is_empty() {
            format!("{} • {}", self.product_name, self.arch)
        } else {
            format!(
                "{} {} ({}.{}) • {}",
                self.product_name, self.display_version, self.current_build, self.ubr, self.arch
            )
        }
    }

    pub fn summary_line(&self, detecting_label: &str) -> String {
        if self.edition_id.is_empty() && self.display_version.is_empty() {
            format!("{} ({}) — {detecting_label}", self.product_name, self.arch)
        } else {
            format!(
                "{} [{}] {} ({}.{}) {}",
                self.product_name,
                self.edition_id,
                self.display_version,
                self.current_build,
                self.ubr,
                self.arch
            )
        }
    }

    #[allow(dead_code)]
    pub fn is_windows_11(&self) -> bool {
        self.current_build.trim().parse::<u32>().unwrap_or(0) >= 22000
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateCategory {
    Security,
    Cumulative,
    Preview,
    Driver,
    Defender,
    Other,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryMethod {
    CatalogDism,
    Wua,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CatalogEnrichState {
    #[default]
    Idle,
    Checking,
    Resolved,
    Unavailable,
}

#[derive(Debug, Clone)]
pub struct UpdateItem {
    pub update_id: String,
    pub revision_number: Option<u32>,
    pub title: String,
    pub kb_ids: Vec<String>,
    pub category: UpdateCategory,
    pub min_download_size: u64,
    pub max_download_size: u64,
    pub catalog_size_bytes: Option<u64>,
    #[allow(dead_code)]
    pub is_mandatory: bool,
    pub is_hidden: bool,
    #[allow(dead_code)]
    pub is_downloaded: bool,
    pub support_url: Option<String>,
    pub delivery_method: DeliveryMethod,
    pub catalog_id: Option<String>,
    pub catalog_files: Vec<catalog::CatalogDownloadFile>,
    pub catalog_enrich_state: CatalogEnrichState,
    pub selected: bool,
}

fn is_valid_kb_id(kb: &str) -> bool {
    let trimmed = kb.trim().to_ascii_uppercase();
    if let Some(digits) = trimmed.strip_prefix("KB") {
        digits.len() >= 6 && digits.chars().all(|c| c.is_ascii_digit())
    } else {
        false
    }
}

fn is_valid_support_url(url: &str) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return false;
    }
    if lower.contains("winqual.microsoft.com")
        || lower.contains("sysdev.microsoft.com")
        || lower.contains("support.microsoft.com/select/?target=hub")
        || lower.trim_end_matches('/') == "https://support.microsoft.com"
        || lower.trim_end_matches('/') == "http://support.microsoft.com"
    {
        return false;
    }
    true
}

impl UpdateItem {
    /// Returns a trustworthy byte count for display, avoiding WUA's notorious UUP `MaxDownloadSize`
    /// inflation (often 50-100+ GB). Returns `None` when no trustworthy size is available yet.
    pub fn display_size_bytes(&self) -> Option<u64> {
        if let Some(sz) = self.catalog_size_bytes.filter(|&s| s > 0) {
            return Some(sz);
        }
        if self.min_download_size > 0 && self.min_download_size <= MAX_SANE_WUA_SIZE_BYTES {
            return Some(self.min_download_size);
        }
        if self.max_download_size > 0 && self.max_download_size <= MAX_SANE_WUA_SIZE_BYTES {
            return Some(self.max_download_size);
        }
        None
    }

    pub fn support_link(&self) -> Option<String> {
        if let Some(url) = self
            .support_url
            .as_deref()
            .map(str::trim)
            .filter(|u| is_valid_support_url(u))
        {
            return Some(url.to_string());
        }
        self.kb_ids
            .iter()
            .find(|kb| is_valid_kb_id(kb))
            .map(|kb| catalog::kb_support_url(kb))
    }

    pub fn is_manual_catalog_only(&self) -> bool {
        self.update_id.starts_with("catalog:")
    }

    pub fn is_catalog_sourced(&self) -> bool {
        self.update_id.starts_with("catalog:") || self.update_id.starts_with("preview-catalog:")
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct InstalledPackage {
    pub package_identity: String,
    pub kb_id: String,
    pub title: String,
    pub installed_on: String,
    pub state: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    Idle,
    ScanningUpdates,
    CatalogSearch,
    Downloading,
    Installing,
    WuaAction,
    IsoRecovery,
    Maintenance,
    CheckingSelfUpdate,
}

#[derive(Debug, Clone)]
pub struct OperationProgress {
    pub kind: OperationKind,
    pub message: StatusMessage,
    pub detail: Option<StatusMessage>,
    pub technical_filename: Option<String>,
    pub compact_label: Option<StatusMessage>,
    pub fraction: Option<f32>,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed_mb_s: Option<f64>,
    pub speed_mbps: Option<f64>,
    pub eta_seconds: Option<u64>,
    pub is_paused: bool,
    pub can_pause_cancel: bool,
    pub can_cancel: bool,
}

impl OperationProgress {
    pub fn idle() -> Self {
        Self {
            kind: OperationKind::Idle,
            message: StatusMessage::Empty,
            detail: None,
            technical_filename: None,
            compact_label: None,
            fraction: None,
            downloaded_bytes: None,
            total_bytes: None,
            speed_mb_s: None,
            speed_mbps: None,
            eta_seconds: None,
            is_paused: false,
            can_pause_cancel: false,
            can_cancel: false,
        }
    }

    pub fn status(kind: OperationKind, message: StatusMessage) -> Self {
        Self {
            kind,
            message,
            ..Self::idle()
        }
    }

    pub fn cancellable(kind: OperationKind, message: StatusMessage) -> Self {
        Self {
            kind,
            message,
            can_cancel: true,
            ..Self::idle()
        }
    }

    pub fn is_busy(&self) -> bool {
        self.kind != OperationKind::Idle
    }

    pub fn has_detailed_telemetry(&self) -> bool {
        self.downloaded_bytes.is_some()
            || self.speed_mb_s.is_some()
            || self.eta_seconds.is_some()
            || self.detail.is_some()
            || self.can_pause_cancel
    }
}

#[derive(Debug, Clone)]
pub enum BackendCommand {
    RefreshSystemStatus {
        cache_dir: PathBuf,
    },
    RebootNow,
    ScanUpdates {
        include_drivers: bool,
        include_optional_preview: bool,
        os_info: OsMetadata,
        proxy_url: String,
    },
    DiscoverPreviewUpdates {
        os_info: OsMetadata,
        existing_kbs: Vec<String>,
        proxy_url: String,
    },
    EnrichCatalogUpdates {
        items: Vec<UpdateItem>,
        os_info: OsMetadata,
        proxy_url: String,
    },
    ManualKbSearch {
        kb_query: String,
        os_info: OsMetadata,
        proxy_url: String,
    },
    SetUpdateHidden {
        update_id: String,
        hide: bool,
    },
    InstallWuaUpdates {
        targets: Vec<wua::WuaUpdateTarget>,
        cache_dir: PathBuf,
    },
    StartCatalogDownload {
        items: Vec<UpdateItem>,
        os_info: OsMetadata,
        config: downloader::DownloadJobConfig,
        create_restore_point: bool,
        auto_delete_cache: bool,
    },
    PauseDownload,
    ResumeDownload,
    CancelDownload,
    CancelOperation,
    DownloadAria2 {
        data_dir: PathBuf,
        proxy_url: String,
    },
    InstallLocalPackages {
        paths: Vec<PathBuf>,
        cache_dir: PathBuf,
        create_restore_point: bool,
    },
    ListInstalledPackages,
    UninstallPackage {
        package_identity: String,
        cache_dir: PathBuf,
        create_restore_point: bool,
    },
    AutoDownloadOfficialIso {
        os_info: OsMetadata,
        ui_language: String,
        config: downloader::DownloadJobConfig,
    },
    DownloadIsoFromUrl {
        url: String,
        config: downloader::DownloadJobConfig,
    },
    LaunchIsoRepair {
        iso_path: PathBuf,
        auto_upgrade: bool,
    },
    DismountIso {
        iso_path: PathBuf,
    },
    RunMaintenanceTask(maintenance::MaintenanceTask),
    PauseWindowsUpdate {
        weeks: u8,
    },
    ResumeWindowsUpdate,
    QueryMaintenanceState,
    SyncBackgroundTask {
        enabled: bool,
    },
    BackgroundSilentCheck {
        include_defender: bool,
        include_drivers: bool,
        include_optional_preview: bool,
    },
    CheckSelfUpdate {
        proxy_url: String,
        silent: bool,
    },
    RunLiveAudit {
        cache_dir: PathBuf,
        proxy_url: String,
    },
    Shutdown,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum BackendEvent {
    SystemStatusUpdated {
        os_info: OsMetadata,
        diagnostics: system::SystemDiagnostics,
    },
    OperationUpdated(OperationProgress),
    OperationFinished {
        tab: Option<NavTab>,
        ok: bool,
        message: StatusMessage,
    },
    UpdatesScanned(Vec<UpdateItem>),
    PreviewUpdatesDiscovered(Vec<UpdateItem>),
    UpdateCatalogEnriched {
        update_id: String,
        catalog_id: Option<String>,
        catalog_files: Vec<catalog::CatalogDownloadFile>,
        catalog_size_bytes: Option<u64>,
        found: bool,
    },
    CatalogSearchResults {
        query: String,
        items: Vec<UpdateItem>,
    },
    UpdateHiddenChanged {
        update_id: String,
        is_hidden: bool,
    },
    CatalogResolved {
        resolved: Vec<UpdateItem>,
        missing_from_catalog: Vec<UpdateItem>,
        download_only: bool,
    },
    MeteredConfirmationRequired(downloader::PendingDownloadPrompt),
    DownloadCompleted {
        download_only: bool,
        output_dir: PathBuf,
        downloaded_files: Vec<PathBuf>,
        missing_from_catalog: Vec<UpdateItem>,
    },
    Aria2InstallFinished {
        ok: bool,
        message: StatusMessage,
        installed: bool,
    },
    InstalledPackagesLoaded(Vec<InstalledPackage>),
    RebootRequiredAfterInstall {
        summary: StatusMessage,
    },
    IsoProfileLoaded(iso::IsoSystemProfile),
    IsoAutoResolveBlocked {
        code: String,
    },
    IsoDownloaded(PathBuf),
    IsoMounted(PathBuf),
    IsoDismounted,
    WuPauseStateUpdated(Option<String>),
    BackgroundUpdatesFound {
        count: usize,
    },
    SelfUpdateChecked {
        release: Option<updater::ReleaseInfo>,
        message: Option<StatusMessage>,
        is_error: bool,
        silent: bool,
    },
    StatusNotice {
        tab: Option<NavTab>,
        is_error: bool,
        message: StatusMessage,
    },
    LiveAuditCompleted(Box<live_audit::LiveAuditPayload>),
}

/// Spawns the asynchronous backend worker loop on the shared Tokio multi-threaded runtime.
/// Every emitted event wakes the UI thread via `egui::Context::request_repaint()`.
pub fn spawn_backend_worker(
    rt: &tokio::runtime::Runtime,
    ctx: egui::Context,
) -> (
    mpsc::UnboundedSender<BackendCommand>,
    mpsc::UnboundedReceiver<BackendEvent>,
) {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCommand>();
    let (evt_tx, evt_rx) = mpsc::unbounded_channel::<BackendEvent>();

    rt.spawn(async move {
        logger::info("Backend worker initialized.");

        let mut active_download: Option<Arc<downloader::DownloadControl>> = None;
        let mut active_task: Option<Arc<TaskCancelToken>> = None;
        let mounted_iso: Arc<tokio::sync::Mutex<Option<PathBuf>>> =
            Arc::new(tokio::sync::Mutex::new(None));

        let emit = {
            let evt_tx = evt_tx.clone();
            let ctx = ctx.clone();
            move |evt: BackendEvent| {
                let _ = evt_tx.send(evt);
                ctx.request_repaint();
            }
        };

        while let Some(cmd) = cmd_rx.recv().await {
            match cmd {
                BackendCommand::RefreshSystemStatus { cache_dir } => {
                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };
                        match tokio::task::spawn_blocking(move || {
                            let (os_info, diagnostics) =
                                system::collect_system_diagnostics(&cache_dir);
                            let iso_profile = iso::detect_iso_system_profile(&os_info);
                            let pause_expiry = maintenance::read_wu_pause_expiry();
                            (os_info, diagnostics, iso_profile, pause_expiry)
                        })
                        .await
                        {
                            Ok((os_info, diagnostics, iso_profile, pause_expiry)) => {
                                logger::info(&format!(
                                    "System diagnostics: os='{}', pending_reboot={}, sys_free={:?}, metered={:?}",
                                    os_info.summary_line("Detecting..."),
                                    diagnostics.pending_reboot.any(),
                                    diagnostics.system_drive_free_bytes.map(system::format_gib),
                                    diagnostics.metered
                                ));
                                send_evt(BackendEvent::SystemStatusUpdated {
                                    os_info,
                                    diagnostics,
                                });
                                send_evt(BackendEvent::IsoProfileLoaded(iso_profile));
                                send_evt(BackendEvent::WuPauseStateUpdated(pause_expiry));
                            }
                            Err(err) => {
                                logger::error(&format!(
                                    "Failed to collect system diagnostics: {err}"
                                ));
                            }
                        }
                    });
                }
                BackendCommand::RebootNow => {
                    match tokio::task::spawn_blocking(system::initiate_reboot_now).await {
                        Ok(Ok(())) => {}
                        Ok(Err(err)) => {
                            logger::error(&err);
                            emit(BackendEvent::StatusNotice {
                                tab: None,
                                is_error: true,
                                message: StatusMessage::Raw(err),
                            });
                        }
                        Err(err) => {
                            let msg = format!("Reboot task failed: {err}");
                            logger::error(&msg);
                            emit(BackendEvent::StatusNotice {
                                tab: None,
                                is_error: true,
                                message: StatusMessage::Raw(msg),
                            });
                        }
                    }
                }
                BackendCommand::ScanUpdates {
                    include_drivers,
                    include_optional_preview,
                    os_info,
                    proxy_url,
                } => {
                    if let Some(prev) = active_task.take() {
                        prev.cancel();
                    }
                    let token = TaskCancelToken::new();
                    active_task = Some(Arc::clone(&token));

                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };

                        logger::info(&format!(
                            "Starting two-stage Windows Update Agent scan (include_drivers={include_drivers}, include_optional_preview={include_optional_preview})."
                        ));

                        // Stage 1: Fast offline WUA query against local cache (~1s)
                        send_evt(BackendEvent::OperationUpdated(OperationProgress::cancellable(
                            OperationKind::ScanningUpdates,
                            StatusMessage::ScanningWuaCached,
                        )));

                        let token_s1 = Arc::clone(&token);
                        match tokio::task::spawn_blocking(move || {
                            wua::scan_updates_with_options(false, include_drivers, Some(&token_s1))
                        })
                        .await
                        {
                            Ok(Ok(cached_items)) => {
                                logger::info(&format!(
                                    "WUA Stage 1 (offline cache) found {} item(s).",
                                    cached_items.len()
                                ));
                                send_evt(BackendEvent::UpdatesScanned(cached_items));
                            }
                            Ok(Err(wua::WuaScanError::Cancelled)) => {
                                logger::info("WUA scan cancelled by user during cached stage.");
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: true,
                                    message: StatusMessage::OperationCancelled,
                                });
                                return;
                            }
                            Ok(Err(wua::WuaScanError::Failed(err))) => {
                                logger::warn(&format!(
                                    "WUA offline cache pre-scan skipped ({err}); continuing to online sync."
                                ));
                            }
                            Err(err) => {
                                logger::warn(&format!("WUA offline cache pre-scan panicked: {err}"));
                            }
                        }

                        if token.is_cancelled() {
                            send_evt(BackendEvent::OperationFinished {
                                tab: Some(NavTab::Updates),
                                ok: true,
                                message: StatusMessage::OperationCancelled,
                            });
                            return;
                        }

                        // Stage 2: Online Microsoft Update sync
                        send_evt(BackendEvent::OperationUpdated(OperationProgress::cancellable(
                            OperationKind::ScanningUpdates,
                            StatusMessage::ScanningWuaOnline,
                        )));

                        match tokio::task::spawn_blocking(move || {
                            wua::scan_updates_with_options(true, include_drivers, Some(&token))
                        })
                        .await
                        {
                            Ok(Ok(items)) => {
                                let hidden_count = items.iter().filter(|u| u.is_hidden).count();
                                let visible_count = items.len().saturating_sub(hidden_count);
                                let existing_kbs: HashSet<String> = items
                                    .iter()
                                    .flat_map(|u| u.kb_ids.iter().map(|k| wua::normalize_kb_id(k)))
                                    .collect();
                                logger::info(&format!(
                                    "WUA Stage 2 (online) finished: {} active, {} hidden.",
                                    visible_count, hidden_count
                                ));
                                send_evt(BackendEvent::UpdatesScanned(items));
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: true,
                                    message: StatusMessage::WuaScanComplete {
                                        visible: visible_count,
                                        hidden: hidden_count,
                                    },
                                });

                                if include_optional_preview {
                                    let evt_tx_prev = evt_tx_c.clone();
                                    let ctx_prev = ctx_c.clone();
                                    tokio::spawn(async move {
                                        match catalog::discover_preview_updates(
                                            &os_info,
                                            &existing_kbs,
                                            &proxy_url,
                                        )
                                        .await
                                        {
                                            Ok(outcome) if !outcome.items.is_empty() => {
                                                logger::info(&format!(
                                                    "Catalog Preview auto-discovery found {} newer update(s).",
                                                    outcome.items.len()
                                                ));
                                                let _ = evt_tx_prev.send(
                                                    BackendEvent::PreviewUpdatesDiscovered(
                                                        outcome.items,
                                                    ),
                                                );
                                                ctx_prev.request_repaint();
                                            }
                                            Ok(_) => {
                                                logger::info("Catalog Preview auto-discovery found no newer Preview update.");
                                            }
                                            Err(err) => {
                                                logger::warn(&format!(
                                                    "Catalog Preview auto-discovery skipped: {err}"
                                                ));
                                            }
                                        }
                                    });
                                }
                            }
                            Ok(Err(wua::WuaScanError::Cancelled)) => {
                                logger::info("WUA scan cancelled by user.");
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: true,
                                    message: StatusMessage::OperationCancelled,
                                });
                            }
                            Ok(Err(wua::WuaScanError::Failed(err))) => {
                                logger::error(&err);
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: false,
                                    message: StatusMessage::Raw(err),
                                });
                            }
                            Err(err) => {
                                let msg = format!("WUA scan task panicked: {err}");
                                logger::error(&msg);
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: false,
                                    message: StatusMessage::Raw(msg),
                                });
                            }
                        }
                    });
                }
                BackendCommand::DiscoverPreviewUpdates {
                    os_info,
                    existing_kbs,
                    proxy_url,
                } => {
                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let kb_set: HashSet<String> = existing_kbs
                            .into_iter()
                            .map(|k| wua::normalize_kb_id(&k))
                            .filter(|k| !k.is_empty())
                            .collect();
                        match catalog::discover_preview_updates(&os_info, &kb_set, &proxy_url).await {
                            Ok(outcome) if !outcome.items.is_empty() => {
                                logger::info(&format!(
                                    "On-demand Preview discovery found {} newer update(s).",
                                    outcome.items.len()
                                ));
                                let _ = evt_tx_c.send(BackendEvent::PreviewUpdatesDiscovered(
                                    outcome.items,
                                ));
                                ctx_c.request_repaint();
                            }
                            Ok(_) => {}
                            Err(err) => {
                                logger::warn(&format!("On-demand Preview discovery failed: {err}"));
                            }
                        }
                    });
                }
                BackendCommand::EnrichCatalogUpdates {
                    items,
                    os_info,
                    proxy_url,
                } => {
                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let probe_client = downloader::build_download_client(&proxy_url).ok();
                        for item in items {
                            let Some(kb) = item.kb_ids.first().cloned() else {
                                let _ = evt_tx_c.send(BackendEvent::UpdateCatalogEnriched {
                                    update_id: item.update_id,
                                    catalog_id: None,
                                    catalog_files: Vec::new(),
                                    catalog_size_bytes: None,
                                    found: false,
                                });
                                ctx_c.request_repaint();
                                continue;
                            };

                            match catalog::resolve_kb_for_update(&kb, &os_info, &proxy_url).await {
                                Ok(Some(mut bundle)) => {
                                    catalog::sort_checkpoint_files(&mut bundle.files, &kb);
                                    let mut probed_sum = 0u64;
                                    let mut all_known = true;
                                    if let Some(pc) = &probe_client {
                                        for f in &mut bundle.files {
                                            if f.size_bytes.is_none() {
                                                if let Ok(meta) =
                                                    downloader::probe_remote_file(pc, &f.url).await
                                                {
                                                    f.size_bytes = meta.content_length;
                                                }
                                            }
                                            if let Some(sz) = f.size_bytes {
                                                probed_sum = probed_sum.saturating_add(sz);
                                            } else {
                                                all_known = false;
                                            }
                                        }
                                    } else {
                                        all_known = false;
                                    }
                                    let size_bytes = if probed_sum > 0
                                        && (all_known || bundle.entry.size_bytes == 0)
                                    {
                                        Some(probed_sum)
                                    } else {
                                        (bundle.entry.size_bytes > 0)
                                            .then_some(bundle.entry.size_bytes)
                                    };
                                    let _ = evt_tx_c.send(BackendEvent::UpdateCatalogEnriched {
                                        update_id: item.update_id,
                                        catalog_id: Some(bundle.entry.catalog_id),
                                        catalog_files: bundle.files,
                                        catalog_size_bytes: size_bytes,
                                        found: true,
                                    });
                                }
                                Ok(None) => {
                                    let _ = evt_tx_c.send(BackendEvent::UpdateCatalogEnriched {
                                        update_id: item.update_id,
                                        catalog_id: None,
                                        catalog_files: Vec::new(),
                                        catalog_size_bytes: None,
                                        found: false,
                                    });
                                }
                                Err(err) => {
                                    logger::warn(&format!(
                                        "Background Catalog enrichment failed for {kb}: {err}"
                                    ));
                                    let _ = evt_tx_c.send(BackendEvent::UpdateCatalogEnriched {
                                        update_id: item.update_id,
                                        catalog_id: None,
                                        catalog_files: Vec::new(),
                                        catalog_size_bytes: None,
                                        found: false,
                                    });
                                }
                            }
                            ctx_c.request_repaint();
                        }
                    });
                }
                BackendCommand::ManualKbSearch {
                    kb_query,
                    os_info,
                    proxy_url,
                } => {
                    let trimmed = kb_query.trim().to_string();
                    logger::info(&format!("Manual KB Catalog search requested: '{trimmed}'."));
                    if trimmed.is_empty() {
                        emit(BackendEvent::StatusNotice {
                            tab: Some(NavTab::Updates),
                            is_error: true,
                            message: StatusMessage::EnterKbQuery,
                        });
                    } else {
                        let evt_tx_c = evt_tx.clone();
                        let ctx_c = ctx.clone();
                        tokio::spawn(async move {
                            let send_evt = |evt: BackendEvent| {
                                let _ = evt_tx_c.send(evt);
                                ctx_c.request_repaint();
                            };

                            send_evt(BackendEvent::OperationUpdated(OperationProgress::status(
                                OperationKind::CatalogSearch,
                                StatusMessage::SearchingCatalog {
                                    query: trimmed.clone(),
                                },
                            )));

                            match catalog::search_and_resolve_kb(&trimmed, &os_info, &proxy_url)
                                .await
                            {
                                Ok(bundles) => {
                                    let count = bundles.len();
                                    let items: Vec<UpdateItem> =
                                        bundles.iter().map(catalog::bundle_to_update_item).collect();
                                    send_evt(BackendEvent::CatalogSearchResults {
                                        query: trimmed.clone(),
                                        items,
                                    });
                                    let msg = if count == 0 {
                                        StatusMessage::CatalogNotFound {
                                            query: trimmed,
                                            version: os_info.display_version,
                                            arch: os_info.arch,
                                        }
                                    } else {
                                        StatusMessage::CatalogFound {
                                            count,
                                            query: trimmed,
                                        }
                                    };
                                    send_evt(BackendEvent::OperationFinished {
                                        tab: Some(NavTab::Updates),
                                        ok: true,
                                        message: msg,
                                    });
                                }
                                Err(err) => {
                                    logger::error(&err);
                                    send_evt(BackendEvent::OperationFinished {
                                        tab: Some(NavTab::Updates),
                                        ok: false,
                                        message: StatusMessage::Raw(err),
                                    });
                                }
                            }
                        });
                    }
                }
                BackendCommand::SetUpdateHidden { update_id, hide } => {
                    emit(BackendEvent::OperationUpdated(OperationProgress::status(
                        OperationKind::WuaAction,
                        if hide {
                            StatusMessage::HidingUpdate
                        } else {
                            StatusMessage::UnhidingUpdate
                        },
                    )));

                    let id_clone = update_id.clone();
                    match tokio::task::spawn_blocking(move || wua::set_update_hidden(&id_clone, hide))
                        .await
                    {
                        Ok(Ok(())) => {
                            emit(BackendEvent::UpdateHiddenChanged {
                                update_id,
                                is_hidden: hide,
                            });
                            emit(BackendEvent::OperationFinished {
                                tab: Some(if hide {
                                    NavTab::Updates
                                } else {
                                    NavTab::History
                                }),
                                ok: true,
                                message: if hide {
                                    StatusMessage::UpdateHidden
                                } else {
                                    StatusMessage::UpdateUnhidden
                                },
                            });
                        }
                        Ok(Err(err)) => {
                            logger::error(&err);
                            emit(BackendEvent::OperationFinished {
                                tab: Some(if hide {
                                    NavTab::Updates
                                } else {
                                    NavTab::History
                                }),
                                ok: false,
                                message: StatusMessage::Raw(err),
                            });
                        }
                        Err(err) => {
                            let msg = format!("WUA hide/unhide task failed: {err}");
                            logger::error(&msg);
                            emit(BackendEvent::OperationFinished {
                                tab: Some(if hide {
                                    NavTab::Updates
                                } else {
                                    NavTab::History
                                }),
                                ok: false,
                                message: StatusMessage::Raw(msg),
                            });
                        }
                    }
                }
                BackendCommand::InstallWuaUpdates { targets, cache_dir } => {
                    if let Some(prev) = active_task.take() {
                        prev.cancel();
                    }
                    let token = TaskCancelToken::new();
                    active_task = Some(Arc::clone(&token));

                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };

                        send_evt(BackendEvent::OperationUpdated(OperationProgress::cancellable(
                            OperationKind::WuaAction,
                            StatusMessage::InstallingWua {
                                count: targets.len(),
                            },
                        )));

                        match wua::install_wua_updates_with_progress(
                            &targets,
                            Some(&token),
                            |frac, msg| {
                                send_evt(BackendEvent::OperationUpdated(OperationProgress {
                                    kind: OperationKind::WuaAction,
                                    message: msg,
                                    fraction: frac,
                                    can_cancel: true,
                                    ..OperationProgress::idle()
                                }));
                            },
                        )
                        .await
                        {
                            Ok(res) => {
                                let ok = res.failed == 0 && !res.not_found;
                                if res.reboot_required {
                                    if let Ok((os_info, diagnostics)) = tokio::task::spawn_blocking(
                                        move || system::collect_system_diagnostics(&cache_dir),
                                    )
                                    .await
                                    {
                                        send_evt(BackendEvent::SystemStatusUpdated {
                                            os_info,
                                            diagnostics,
                                        });
                                    }
                                    send_evt(BackendEvent::RebootRequiredAfterInstall {
                                        summary: res.summary.clone(),
                                    });
                                }
                                if res.succeeded > 0 || res.already_installed > 0 || res.not_found {
                                    if let Ok(Ok(fresh)) =
                                        tokio::task::spawn_blocking(wua::scan_updates).await
                                    {
                                        send_evt(BackendEvent::UpdatesScanned(fresh));
                                    }
                                }
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok,
                                    message: res.summary,
                                });
                            }
                            Err(wua::WuaInstallError::Cancelled) => {
                                logger::info("WUA installation cancelled by user.");
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: true,
                                    message: StatusMessage::OperationCancelled,
                                });
                            }
                            Err(err) => {
                                logger::error(&err.clone().into_english_string());
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: false,
                                    message: err.into_status_message(),
                                });
                            }
                        }
                    });
                }
                BackendCommand::StartCatalogDownload {
                    items,
                    os_info,
                    config,
                    create_restore_point,
                    auto_delete_cache,
                } => {
                    if let Some(prev) = active_download.take() {
                        prev.cancel();
                    }
                    if let Some(prev) = active_task.take() {
                        prev.cancel();
                    }
                    let control = downloader::DownloadControl::new();
                    let cancel_tok = TaskCancelToken::new();
                    active_download = Some(Arc::clone(&control));
                    active_task = Some(Arc::clone(&cancel_tok));

                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();

                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };

                        send_evt(BackendEvent::OperationUpdated(OperationProgress::cancellable(
                            OperationKind::CatalogSearch,
                            StatusMessage::ResolvingCatalog { count: items.len() },
                        )));

                        let mut resolved = Vec::new();
                        let mut missing_from_catalog = Vec::new();
                        let mut last_error: Option<String> = None;

                        for mut item in items {
                            if control.is_cancelled() || cancel_tok.is_cancelled() {
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: true,
                                    message: StatusMessage::DownloadCancelled,
                                });
                                return;
                            }

                            if !item.catalog_files.is_empty() {
                                if let Some(kb) = item.kb_ids.first() {
                                    catalog::sort_checkpoint_files(&mut item.catalog_files, kb);
                                }
                                resolved.push(item);
                                continue;
                            }
                            let Some(kb) = item.kb_ids.first().cloned() else {
                                missing_from_catalog.push(item);
                                continue;
                            };

                            match catalog::resolve_kb_for_update(&kb, &os_info, &config.proxy_url)
                                .await
                            {
                                Ok(Some(bundle)) => {
                                    item.catalog_id = Some(bundle.entry.catalog_id);
                                    item.catalog_files = bundle.files;
                                    // Always prefer Catalog table size over WUA's potentially inflated MaxDownloadSize.
                                    item.catalog_size_bytes =
                                        (bundle.entry.size_bytes > 0).then_some(bundle.entry.size_bytes);
                                    resolved.push(item);
                                }
                                Ok(None) => missing_from_catalog.push(item),
                                Err(err) => {
                                    logger::warn(&err);
                                    last_error = Some(err);
                                    missing_from_catalog.push(item);
                                }
                            }
                        }

                        if resolved.is_empty() {
                            send_evt(BackendEvent::CatalogResolved {
                                resolved,
                                missing_from_catalog,
                                download_only: config.download_only,
                            });
                            if let Some(err) = last_error {
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: false,
                                    message: StatusMessage::Raw(err),
                                });
                            } else {
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: true,
                                    message: StatusMessage::CatalogFallbackOffered,
                                });
                            }
                            return;
                        }

                        // Probe real Content-Length only if any file lacks a cached probed size.
                        let needs_size_probe = resolved.iter().any(|item| {
                            item.catalog_files.is_empty()
                                || item.catalog_files.iter().any(|f| f.size_bytes.is_none())
                        });
                        if needs_size_probe {
                            send_evt(BackendEvent::OperationUpdated(OperationProgress::cancellable(
                                OperationKind::CatalogSearch,
                                StatusMessage::ProbingCatalogSizes,
                            )));

                            if let Ok(probe_client) =
                                downloader::build_download_client(&config.proxy_url)
                            {
                                for item in &mut resolved {
                                    let mut probed_sum = 0u64;
                                    let mut all_known = true;
                                    for file in &mut item.catalog_files {
                                        if control.is_cancelled() || cancel_tok.is_cancelled() {
                                            send_evt(BackendEvent::OperationFinished {
                                                tab: Some(NavTab::Updates),
                                                ok: true,
                                                message: StatusMessage::DownloadCancelled,
                                            });
                                            return;
                                        }
                                        if file.size_bytes.is_none() {
                                            if let Ok(meta) =
                                                downloader::probe_remote_file(&probe_client, &file.url)
                                                    .await
                                            {
                                                file.size_bytes = meta.content_length;
                                            }
                                        }
                                        if let Some(sz) = file.size_bytes {
                                            probed_sum = probed_sum.saturating_add(sz);
                                        } else {
                                            all_known = false;
                                        }
                                    }
                                    if probed_sum > 0 && (all_known || item.catalog_size_bytes.is_none()) {
                                        item.catalog_size_bytes = Some(probed_sum);
                                    }
                                }
                            }
                        }

                        send_evt(BackendEvent::CatalogResolved {
                            resolved: resolved.clone(),
                            missing_from_catalog: missing_from_catalog.clone(),
                            download_only: config.download_only,
                        });

                        let total_bytes: u64 = resolved
                            .iter()
                            .map(|item| {
                                let file_sum: u64 =
                                    item.catalog_files.iter().filter_map(|f| f.size_bytes).sum();
                                if file_sum > 0 {
                                    file_sum
                                } else {
                                    item.catalog_size_bytes.unwrap_or(0)
                                }
                            })
                            .sum();

                        if config.warn_on_metered && !config.metered_confirmed {
                            let is_metered = tokio::task::spawn_blocking(move || {
                                system::should_warn_on_metered(true, total_bytes, false)
                            })
                            .await
                            .unwrap_or(false);

                            if is_metered {
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: true,
                                    message: StatusMessage::Empty,
                                });
                                send_evt(BackendEvent::MeteredConfirmationRequired(
                                    downloader::PendingDownloadPrompt {
                                        items: resolved,
                                        missing_from_catalog,
                                        total_bytes,
                                        is_iso: false,
                                        iso_url: None,
                                        download_only: config.download_only,
                                        create_restore_point,
                                        auto_delete_cache,
                                    },
                                ));
                                return;
                            }
                        }

                        let dl_res =
                            downloader::download_update_bundles(&resolved, &config, &control, |s| {
                                send_evt(BackendEvent::OperationUpdated(OperationProgress {
                                    kind: OperationKind::Downloading,
                                    message: s.message,
                                    detail: s.detail,
                                    technical_filename: s.technical_filename,
                                    compact_label: s.compact_label,
                                    fraction: s.fraction,
                                    downloaded_bytes: Some(s.downloaded_bytes),
                                    total_bytes: s.total_bytes,
                                    speed_mb_s: Some(s.speed_mb_s),
                                    speed_mbps: Some(s.speed_mbps),
                                    eta_seconds: s.eta_seconds,
                                    is_paused: s.is_paused,
                                    can_pause_cancel: true,
                                    can_cancel: false,
                                }));
                            })
                            .await;

                        match dl_res {
                            Ok((output_dir, downloaded_pkgs)) => {
                                let count = downloaded_pkgs.len();
                                let downloaded_paths: Vec<PathBuf> =
                                    downloaded_pkgs.iter().map(|p| p.path.clone()).collect();
                                send_evt(BackendEvent::DownloadCompleted {
                                    download_only: config.download_only,
                                    output_dir,
                                    downloaded_files: downloaded_paths,
                                    missing_from_catalog,
                                });
                                if config.download_only {
                                    send_evt(BackendEvent::OperationFinished {
                                        tab: Some(NavTab::Updates),
                                        ok: true,
                                        message: StatusMessage::DownloadOnlyComplete { count },
                                    });
                                } else {
                                    let inst_opts = installer::DismInstallOptions {
                                        create_restore_point,
                                        auto_delete_cache,
                                        download_only: false,
                                        is_local_files: false,
                                    };
                                    match installer::install_packages_via_dism(
                                        &downloaded_pkgs,
                                        inst_opts,
                                        Some(&cancel_tok),
                                        |s| {
                                            send_evt(BackendEvent::OperationUpdated(
                                                OperationProgress {
                                                    kind: OperationKind::Installing,
                                                    message: s.message,
                                                    detail: s.detail,
                                                    technical_filename: s.technical_filename,
                                                    compact_label: s.compact_label,
                                                    fraction: s.fraction,
                                                    can_cancel: true,
                                                    ..OperationProgress::idle()
                                                },
                                            ));
                                        },
                                    )
                                    .await
                                    {
                                        Ok(outcome) => {
                                            if let Ok(Ok(fresh)) =
                                                tokio::task::spawn_blocking(wua::scan_updates).await
                                            {
                                                send_evt(BackendEvent::UpdatesScanned(fresh));
                                            }
                                            if outcome.reboot_required {
                                                let cache_c = config.cache_dir.clone();
                                                if let Ok((os_i, diag)) =
                                                    tokio::task::spawn_blocking(move || {
                                                        system::collect_system_diagnostics(&cache_c)
                                                    })
                                                    .await
                                                {
                                                    send_evt(BackendEvent::SystemStatusUpdated {
                                                        os_info: os_i,
                                                        diagnostics: diag,
                                                    });
                                                }
                                                send_evt(BackendEvent::RebootRequiredAfterInstall {
                                                    summary: outcome.summary.clone(),
                                                });
                                            }
                                            send_evt(BackendEvent::OperationFinished {
                                                tab: Some(NavTab::Updates),
                                                ok: true,
                                                message: outcome.summary,
                                            });
                                        }
                                        Err(installer::DismError::Cancelled) => {
                                            send_evt(BackendEvent::OperationFinished {
                                                tab: Some(NavTab::Updates),
                                                ok: true,
                                                message: StatusMessage::OperationCancelled,
                                            });
                                        }
                                        Err(err) => {
                                            logger::error(&err.clone().into_english_string());
                                            send_evt(BackendEvent::OperationFinished {
                                                tab: Some(NavTab::Updates),
                                                ok: false,
                                                message: err.into_status_message(),
                                            });
                                        }
                                    }
                                }
                            }
                            Err(downloader::DownloadError::Cancelled) => {
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: true,
                                    message: StatusMessage::DownloadCancelledPartialSaved,
                                });
                            }
                            Err(err) => {
                                logger::error(&err.clone().into_english_string());
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: false,
                                    message: err.into_status_message(),
                                });
                            }
                        }
                    });
                }
                BackendCommand::PauseDownload => {
                    if let Some(ctrl) = &active_download {
                        ctrl.pause();
                        logger::info("User paused active download.");
                    }
                }
                BackendCommand::ResumeDownload => {
                    if let Some(ctrl) = &active_download {
                        ctrl.resume();
                        logger::info("User resumed active download.");
                    }
                }
                BackendCommand::CancelDownload | BackendCommand::CancelOperation => {
                    if let Some(ctrl) = &active_download {
                        ctrl.cancel();
                    }
                    if let Some(tok) = &active_task {
                        tok.cancel();
                    }
                    logger::info("User cancelled active operation.");
                }
                BackendCommand::DownloadAria2 {
                    data_dir,
                    proxy_url,
                } => {
                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };

                        let res = downloader::download_and_install_aria2(
                            &data_dir,
                            &proxy_url,
                            |frac, msg| {
                                send_evt(BackendEvent::OperationUpdated(OperationProgress {
                                    kind: OperationKind::Downloading,
                                    message: msg,
                                    fraction: frac,
                                    ..OperationProgress::idle()
                                }));
                            },
                        )
                        .await;

                        match res {
                            Ok(path) => {
                                let msg = StatusMessage::Aria2Installed {
                                    version: downloader::ARIA2_VERSION.to_string(),
                                    path: path.display().to_string(),
                                };
                                send_evt(BackendEvent::Aria2InstallFinished {
                                    ok: true,
                                    message: msg.clone(),
                                    installed: true,
                                });
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Settings),
                                    ok: true,
                                    message: msg,
                                });
                            }
                            Err(err) => {
                                logger::error(&err);
                                let msg = StatusMessage::Raw(err);
                                send_evt(BackendEvent::Aria2InstallFinished {
                                    ok: false,
                                    message: msg.clone(),
                                    installed: downloader::is_aria2_installed(&data_dir),
                                });
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Settings),
                                    ok: false,
                                    message: msg,
                                });
                            }
                        }
                    });
                }
                BackendCommand::InstallLocalPackages {
                    paths,
                    cache_dir,
                    create_restore_point,
                } => {
                    if let Some(prev) = active_task.take() {
                        prev.cancel();
                    }
                    let token = TaskCancelToken::new();
                    active_task = Some(Arc::clone(&token));

                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };

                        let local_pkgs = downloader::DownloadedPackage::from_local_paths(&paths);
                        let opts = installer::DismInstallOptions {
                            create_restore_point,
                            auto_delete_cache: false,
                            download_only: false,
                            is_local_files: true,
                        };
                        match installer::install_packages_via_dism(
                            &local_pkgs,
                            opts,
                            Some(&token),
                            |s| {
                                send_evt(BackendEvent::OperationUpdated(OperationProgress {
                                    kind: OperationKind::Installing,
                                    message: s.message,
                                    detail: s.detail,
                                    technical_filename: s.technical_filename,
                                    compact_label: s.compact_label,
                                    fraction: s.fraction,
                                    can_cancel: true,
                                    ..OperationProgress::idle()
                                }));
                            },
                        )
                        .await
                        {
                            Ok(outcome) => {
                                if outcome.reboot_required {
                                    if let Ok((os_i, diag)) = tokio::task::spawn_blocking(move || {
                                        system::collect_system_diagnostics(&cache_dir)
                                    })
                                    .await
                                    {
                                        send_evt(BackendEvent::SystemStatusUpdated {
                                            os_info: os_i,
                                            diagnostics: diag,
                                        });
                                    }
                                    send_evt(BackendEvent::RebootRequiredAfterInstall {
                                        summary: outcome.summary.clone(),
                                    });
                                }
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: true,
                                    message: outcome.summary,
                                });
                            }
                            Err(installer::DismError::Cancelled) => {
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: true,
                                    message: StatusMessage::OperationCancelled,
                                });
                            }
                            Err(err) => {
                                logger::error(&err.clone().into_english_string());
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Updates),
                                    ok: false,
                                    message: err.into_status_message(),
                                });
                            }
                        }
                    });
                }
                BackendCommand::ListInstalledPackages => {
                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };

                        send_evt(BackendEvent::OperationUpdated(OperationProgress::status(
                            OperationKind::Installing,
                            StatusMessage::ListingInstalledPackages,
                        )));
                        match tokio::task::spawn_blocking(installer::list_installed_packages).await {
                            Ok(Ok(list)) => {
                                let count = list.len();
                                send_evt(BackendEvent::InstalledPackagesLoaded(list));
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::History),
                                    ok: true,
                                    message: StatusMessage::InstalledPackagesLoaded { count },
                                });
                            }
                            Ok(Err(err)) => {
                                logger::error(&err);
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::History),
                                    ok: false,
                                    message: StatusMessage::Raw(err),
                                });
                            }
                            Err(err) => {
                                let msg = format!("Installed package enumeration panicked: {err}");
                                logger::error(&msg);
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::History),
                                    ok: false,
                                    message: StatusMessage::Raw(msg),
                                });
                            }
                        }
                    });
                }
                BackendCommand::UninstallPackage {
                    package_identity,
                    cache_dir,
                    create_restore_point,
                } => {
                    if let Some(prev) = active_task.take() {
                        prev.cancel();
                    }
                    let token = TaskCancelToken::new();
                    active_task = Some(Arc::clone(&token));

                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };

                        match installer::uninstall_package_via_dism(
                            &package_identity,
                            create_restore_point,
                            Some(&token),
                            |frac, msg| {
                                send_evt(BackendEvent::OperationUpdated(OperationProgress {
                                    kind: OperationKind::Installing,
                                    message: msg,
                                    fraction: frac,
                                    can_cancel: true,
                                    ..OperationProgress::idle()
                                }));
                            },
                        )
                        .await
                        {
                            Ok(outcome) => {
                                if let Ok(Ok(list)) =
                                    tokio::task::spawn_blocking(installer::list_installed_packages)
                                        .await
                                {
                                    send_evt(BackendEvent::InstalledPackagesLoaded(list));
                                }
                                if outcome.reboot_required {
                                    if let Ok((os_i, diag)) = tokio::task::spawn_blocking(move || {
                                        system::collect_system_diagnostics(&cache_dir)
                                    })
                                    .await
                                    {
                                        send_evt(BackendEvent::SystemStatusUpdated {
                                            os_info: os_i,
                                            diagnostics: diag,
                                        });
                                    }
                                    send_evt(BackendEvent::RebootRequiredAfterInstall {
                                        summary: outcome.summary.clone(),
                                    });
                                }
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::History),
                                    ok: true,
                                    message: outcome.summary,
                                });
                            }
                            Err(installer::DismError::Cancelled) => {
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::History),
                                    ok: true,
                                    message: StatusMessage::OperationCancelled,
                                });
                            }
                            Err(err) => {
                                logger::error(&err.clone().into_english_string());
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::History),
                                    ok: false,
                                    message: err.into_status_message(),
                                });
                            }
                        }
                    });
                }
                BackendCommand::AutoDownloadOfficialIso {
                    os_info,
                    ui_language,
                    config,
                } => {
                    if let Some(prev) = active_download.take() {
                        prev.cancel();
                    }
                    let control = downloader::DownloadControl::new();
                    active_download = Some(Arc::clone(&control));

                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };

                        let os_family = if os_info.is_windows_11() {
                            "Windows 11".to_string()
                        } else {
                            "Windows 10".to_string()
                        };
                        send_evt(BackendEvent::OperationUpdated(OperationProgress::status(
                            OperationKind::IsoRecovery,
                            StatusMessage::ResolvingOfficialIso {
                                os_family,
                                language: ui_language.clone(),
                            },
                        )));

                        let resolved = match iso::resolve_official_iso_download_url(
                            &os_info,
                            &ui_language,
                            &config.proxy_url,
                        )
                        .await
                        {
                            Ok(link) => link,
                            Err(iso::IsoResolveError::SessionBlocked { code }) => {
                                logger::warn(&format!(
                                    "Microsoft blocked automated ISO link resolution ({code})."
                                ));
                                send_evt(BackendEvent::IsoAutoResolveBlocked { code: code.clone() });
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::IsoRecovery),
                                    ok: false,
                                    message: StatusMessage::IsoSessionBlocked { code },
                                });
                                return;
                            }
                            Err(err) => {
                                let msg = err.to_status_message();
                                logger::error(&msg.format(Language::En));
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::IsoRecovery),
                                    ok: false,
                                    message: msg,
                                });
                                return;
                            }
                        };

                        if control.is_cancelled() {
                            send_evt(BackendEvent::OperationFinished {
                                tab: Some(NavTab::IsoRecovery),
                                ok: true,
                                message: StatusMessage::IsoDownloadCancelled,
                            });
                            return;
                        }

                        if config.warn_on_metered && !config.metered_confirmed {
                            let is_metered = tokio::task::spawn_blocking(|| {
                                system::should_warn_on_metered(true, 0, true)
                            })
                            .await
                            .unwrap_or(false);

                            if is_metered {
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::IsoRecovery),
                                    ok: true,
                                    message: StatusMessage::Empty,
                                });
                                send_evt(BackendEvent::MeteredConfirmationRequired(
                                    downloader::PendingDownloadPrompt {
                                        items: Vec::new(),
                                        missing_from_catalog: Vec::new(),
                                        total_bytes: 0,
                                        is_iso: true,
                                        iso_url: Some(resolved.url),
                                        download_only: true,
                                        create_restore_point: false,
                                        auto_delete_cache: false,
                                    },
                                ));
                                return;
                            }
                        }

                        match iso::download_iso_from_url(&resolved.url, &config, &control, |s| {
                            send_evt(BackendEvent::OperationUpdated(OperationProgress {
                                kind: OperationKind::IsoRecovery,
                                message: s.message,
                                detail: s.detail,
                                technical_filename: s.technical_filename,
                                compact_label: s.compact_label,
                                fraction: s.fraction,
                                downloaded_bytes: Some(s.downloaded_bytes),
                                total_bytes: s.total_bytes,
                                speed_mb_s: Some(s.speed_mb_s),
                                speed_mbps: Some(s.speed_mbps),
                                eta_seconds: s.eta_seconds,
                                is_paused: s.is_paused,
                                can_pause_cancel: true,
                                can_cancel: false,
                            }));
                        })
                        .await
                        {
                            Ok(path) => {
                                let msg = StatusMessage::IsoDownloaded {
                                    path: path.display().to_string(),
                                };
                                send_evt(BackendEvent::IsoDownloaded(path));
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::IsoRecovery),
                                    ok: true,
                                    message: msg,
                                });
                            }
                            Err(downloader::DownloadError::Cancelled) => {
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::IsoRecovery),
                                    ok: true,
                                    message: StatusMessage::IsoDownloadCancelled,
                                });
                            }
                            Err(err) => {
                                logger::error(&err.clone().into_english_string());
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::IsoRecovery),
                                    ok: false,
                                    message: err.into_status_message(),
                                });
                            }
                        }
                    });
                }
                BackendCommand::DownloadIsoFromUrl { url, config } => {
                    if let Some(prev) = active_download.take() {
                        prev.cancel();
                    }
                    let control = downloader::DownloadControl::new();
                    active_download = Some(Arc::clone(&control));

                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };

                        if config.warn_on_metered && !config.metered_confirmed {
                            let is_metered = tokio::task::spawn_blocking(|| {
                                system::should_warn_on_metered(true, 0, true)
                            })
                            .await
                            .unwrap_or(false);

                            if is_metered {
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::IsoRecovery),
                                    ok: true,
                                    message: StatusMessage::Empty,
                                });
                                send_evt(BackendEvent::MeteredConfirmationRequired(
                                    downloader::PendingDownloadPrompt {
                                        items: Vec::new(),
                                        missing_from_catalog: Vec::new(),
                                        total_bytes: 0,
                                        is_iso: true,
                                        iso_url: Some(url),
                                        download_only: true,
                                        create_restore_point: false,
                                        auto_delete_cache: false,
                                    },
                                ));
                                return;
                            }
                        }

                        match iso::download_iso_from_url(&url, &config, &control, |s| {
                            send_evt(BackendEvent::OperationUpdated(OperationProgress {
                                kind: OperationKind::IsoRecovery,
                                message: s.message,
                                detail: s.detail,
                                technical_filename: s.technical_filename,
                                compact_label: s.compact_label,
                                fraction: s.fraction,
                                downloaded_bytes: Some(s.downloaded_bytes),
                                total_bytes: s.total_bytes,
                                speed_mb_s: Some(s.speed_mb_s),
                                speed_mbps: Some(s.speed_mbps),
                                eta_seconds: s.eta_seconds,
                                is_paused: s.is_paused,
                                can_pause_cancel: true,
                                can_cancel: false,
                            }));
                        })
                        .await
                        {
                            Ok(path) => {
                                let msg = StatusMessage::IsoDownloaded {
                                    path: path.display().to_string(),
                                };
                                send_evt(BackendEvent::IsoDownloaded(path));
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::IsoRecovery),
                                    ok: true,
                                    message: msg,
                                });
                            }
                            Err(downloader::DownloadError::Cancelled) => {
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::IsoRecovery),
                                    ok: true,
                                    message: StatusMessage::IsoDownloadCancelled,
                                });
                            }
                            Err(err) => {
                                logger::error(&err.clone().into_english_string());
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::IsoRecovery),
                                    ok: false,
                                    message: err.into_status_message(),
                                });
                            }
                        }
                    });
                }
                BackendCommand::LaunchIsoRepair {
                    iso_path,
                    auto_upgrade,
                } => {
                    emit(BackendEvent::OperationUpdated(OperationProgress::status(
                        OperationKind::IsoRecovery,
                        StatusMessage::MountingIso,
                    )));
                    let mounted_slot = Arc::clone(&mounted_iso);
                    let iso_clone = iso_path.clone();
                    match tokio::task::spawn_blocking(move || {
                        iso::mount_verify_and_launch_iso(&iso_clone, auto_upgrade)
                    })
                    .await
                    {
                        Ok(Ok(drive)) => {
                            *mounted_slot.lock().await = Some(iso_path.clone());
                            emit(BackendEvent::IsoMounted(iso_path));
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::IsoRecovery),
                                ok: true,
                                message: StatusMessage::IsoLaunched { drive },
                            });
                        }
                        Ok(Err(err_msg)) => {
                            logger::error(&err_msg.format(Language::En));
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::IsoRecovery),
                                ok: false,
                                message: err_msg,
                            });
                        }
                        Err(err) => {
                            let msg = format!("ISO launch task panicked: {err}");
                            logger::error(&msg);
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::IsoRecovery),
                                ok: false,
                                message: StatusMessage::Raw(msg),
                            });
                        }
                    }
                }
                BackendCommand::DismountIso { iso_path } => {
                    let mounted_slot = Arc::clone(&mounted_iso);
                    match tokio::task::spawn_blocking(move || iso::dismount_iso(&iso_path)).await {
                        Ok(Ok(())) => {
                            *mounted_slot.lock().await = None;
                            emit(BackendEvent::IsoDismounted);
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::IsoRecovery),
                                ok: true,
                                message: StatusMessage::IsoDismounted,
                            });
                        }
                        Ok(Err(err)) => {
                            logger::error(&err);
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::IsoRecovery),
                                ok: false,
                                message: StatusMessage::Raw(err),
                            });
                        }
                        Err(err) => {
                            let msg = format!("ISO dismount task panicked: {err}");
                            logger::error(&msg);
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::IsoRecovery),
                                ok: false,
                                message: StatusMessage::Raw(msg),
                            });
                        }
                    }
                }
                BackendCommand::RunMaintenanceTask(task) => {
                    if let Some(prev) = active_task.take() {
                        prev.cancel();
                    }
                    let token = TaskCancelToken::new();
                    active_task = Some(Arc::clone(&token));

                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };

                        let mut progress_cb = |frac: Option<f32>, msg: StatusMessage| {
                            send_evt(BackendEvent::OperationUpdated(OperationProgress {
                                kind: OperationKind::Maintenance,
                                message: msg,
                                fraction: frac,
                                can_cancel: true,
                                ..OperationProgress::idle()
                            }));
                        };

                        let res = match task {
                            maintenance::MaintenanceTask::ResetWuCache => {
                                maintenance::reset_windows_update_cache(&token, &mut progress_cb)
                                    .await
                            }
                            maintenance::MaintenanceTask::DismRestoreHealth => {
                                maintenance::run_dism_restore_health(&token, &mut progress_cb).await
                            }
                            maintenance::MaintenanceTask::SfcScan => {
                                maintenance::run_sfc_scan(&token, &mut progress_cb).await
                            }
                            maintenance::MaintenanceTask::WinSxSCleanup => {
                                maintenance::run_winsxs_cleanup(&token, &mut progress_cb).await
                            }
                        };

                        match res {
                            Ok(msg) => send_evt(BackendEvent::OperationFinished {
                                tab: Some(NavTab::Maintenance),
                                ok: true,
                                message: msg,
                            }),
                            Err(maintenance::MaintenanceError::Cancelled) => {
                                logger::info("Maintenance operation cancelled by user.");
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Maintenance),
                                    ok: true,
                                    message: StatusMessage::OperationCancelled,
                                });
                            }
                            Err(err) => {
                                logger::error(&err.clone().into_english_string());
                                send_evt(BackendEvent::OperationFinished {
                                    tab: Some(NavTab::Maintenance),
                                    ok: false,
                                    message: err.into_status_message(),
                                });
                            }
                        }
                    });
                }
                BackendCommand::PauseWindowsUpdate { weeks } => {
                    match tokio::task::spawn_blocking(move || {
                        maintenance::pause_windows_update(weeks)
                    })
                    .await
                    {
                        Ok(Ok(until)) => {
                            emit(BackendEvent::WuPauseStateUpdated(Some(until.clone())));
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::Maintenance),
                                ok: true,
                                message: StatusMessage::WuPausedUntil { until },
                            });
                        }
                        Ok(Err(err)) => {
                            logger::error(&err);
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::Maintenance),
                                ok: false,
                                message: StatusMessage::Raw(err),
                            });
                        }
                        Err(err) => {
                            let msg = format!("Pause task panicked: {err}");
                            logger::error(&msg);
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::Maintenance),
                                ok: false,
                                message: StatusMessage::Raw(msg),
                            });
                        }
                    }
                }
                BackendCommand::ResumeWindowsUpdate => {
                    match tokio::task::spawn_blocking(maintenance::resume_windows_update).await {
                        Ok(Ok(())) => {
                            emit(BackendEvent::WuPauseStateUpdated(None));
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::Maintenance),
                                ok: true,
                                message: StatusMessage::WuResumed,
                            });
                        }
                        Ok(Err(err)) => {
                            logger::error(&err);
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::Maintenance),
                                ok: false,
                                message: StatusMessage::Raw(err),
                            });
                        }
                        Err(err) => {
                            let msg = format!("Resume task panicked: {err}");
                            logger::error(&msg);
                            emit(BackendEvent::OperationFinished {
                                tab: Some(NavTab::Maintenance),
                                ok: false,
                                message: StatusMessage::Raw(msg),
                            });
                        }
                    }
                }
                BackendCommand::QueryMaintenanceState => {
                    if let Ok(expiry) =
                        tokio::task::spawn_blocking(maintenance::read_wu_pause_expiry).await
                    {
                        emit(BackendEvent::WuPauseStateUpdated(expiry));
                    }
                }
                BackendCommand::SyncBackgroundTask { enabled } => {
                    match tokio::task::spawn_blocking(move || {
                        scheduler::sync_background_task(enabled)
                    })
                    .await
                    {
                        Ok(Ok(msg)) => emit(BackendEvent::StatusNotice {
                            tab: Some(NavTab::Settings),
                            is_error: false,
                            message: msg,
                        }),
                        Ok(Err(err)) => {
                            logger::error(&err);
                            emit(BackendEvent::StatusNotice {
                                tab: Some(NavTab::Settings),
                                is_error: true,
                                message: StatusMessage::Raw(err),
                            });
                        }
                        Err(err) => {
                            let msg = format!("Task Scheduler sync panicked: {err}");
                            logger::error(&msg);
                            emit(BackendEvent::StatusNotice {
                                tab: Some(NavTab::Settings),
                                is_error: true,
                                message: StatusMessage::Raw(msg),
                            });
                        }
                    }
                }
                BackendCommand::BackgroundSilentCheck {
                    include_defender,
                    include_drivers,
                    include_optional_preview,
                } => {
                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };
                        logger::info("Running silent background update check...");
                        if let Ok(Ok(items)) = tokio::task::spawn_blocking(move || {
                            wua::scan_updates_with_options(true, include_drivers, None)
                        })
                        .await
                        {
                            let count = items
                                .iter()
                                .filter(|u| {
                                    wua::is_visible_for_settings(
                                        u,
                                        include_defender,
                                        include_drivers,
                                        include_optional_preview,
                                    )
                                })
                                .count();
                            send_evt(BackendEvent::UpdatesScanned(items));
                            send_evt(BackendEvent::BackgroundUpdatesFound { count });
                        }
                    });
                }
                BackendCommand::CheckSelfUpdate { proxy_url, silent } => {
                    let evt_tx = evt_tx.clone();
                    let ctx = ctx.clone();
                    tokio::spawn(async move {
                        if !silent {
                            logger::info("Checking GitHub Releases for FastWU updates...");
                        }
                        let event = match updater::check_latest_release(&proxy_url).await {
                            Ok(info) => {
                                logger::info(&format!(
                                    "Latest FastWU release: {} (newer={})",
                                    info.tag_name, info.is_newer
                                ));
                                let message = if info.is_newer {
                                    Some(StatusMessage::SelfUpdateAvailable {
                                        tag: info.tag_name.clone(),
                                    })
                                } else {
                                    None
                                };
                                BackendEvent::SelfUpdateChecked {
                                    release: Some(info),
                                    message,
                                    is_error: false,
                                    silent,
                                }
                            }
                            Err(StatusMessage::SelfUpdateNotConfigured) => {
                                logger::info(
                                    "Self-update check skipped: GitHub repository placeholder (<OWNER>/FastWU) is not configured yet.",
                                );
                                BackendEvent::SelfUpdateChecked {
                                    release: None,
                                    message: if silent {
                                        None
                                    } else {
                                        Some(StatusMessage::SelfUpdateNotConfigured)
                                    },
                                    is_error: false,
                                    silent,
                                }
                            }
                            Err(err) => {
                                if silent {
                                    logger::info(&format!(
                                        "Startup self-update check skipped/failed: {}",
                                        err.format(Language::En)
                                    ));
                                    BackendEvent::SelfUpdateChecked {
                                        release: None,
                                        message: None,
                                        is_error: false,
                                        silent: true,
                                    }
                                } else {
                                    logger::warn(&format!(
                                        "Self-update check failed: {}",
                                        err.format(Language::En)
                                    ));
                                    BackendEvent::SelfUpdateChecked {
                                        release: None,
                                        message: Some(err),
                                        is_error: true,
                                        silent: false,
                                    }
                                }
                            }
                        };
                        let _ = evt_tx.send(event);
                        ctx.request_repaint();
                    });
                }
                BackendCommand::RunLiveAudit {
                    cache_dir,
                    proxy_url,
                } => {
                    let evt_tx_c = evt_tx.clone();
                    let ctx_c = ctx.clone();
                    tokio::spawn(async move {
                        let send_evt = |evt: BackendEvent| {
                            let _ = evt_tx_c.send(evt);
                            ctx_c.request_repaint();
                        };

                        let payload = live_audit::run_live_audit_checks(
                            &cache_dir,
                            &proxy_url,
                            |msg| {
                                send_evt(BackendEvent::OperationUpdated(OperationProgress::status(
                                    OperationKind::ScanningUpdates,
                                    msg,
                                )));
                            },
                        )
                        .await;
                        send_evt(BackendEvent::LiveAuditCompleted(Box::new(payload)));
                        send_evt(BackendEvent::OperationFinished {
                            tab: None,
                            ok: true,
                            message: StatusMessage::Empty,
                        });
                    });
                }
                BackendCommand::Shutdown => {
                    if let Some(ctrl) = active_download.take() {
                        ctrl.cancel();
                    }
                    if let Some(tok) = active_task.take() {
                        tok.cancel();
                    }
                    if let Some(iso_path) = mounted_iso.lock().await.take() {
                        let _ = tokio::task::spawn_blocking(move || iso::dismount_iso(&iso_path))
                            .await;
                    }
                    logger::info("Backend worker received Shutdown command.");
                    break;
                }
            }
        }
    });

    (cmd_tx, evt_rx)
}
