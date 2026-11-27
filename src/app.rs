use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc as std_mpsc, Arc};
use std::time::{Duration, Instant};

use eframe::egui::{self, Margin, RichText, Stroke, ViewportCommand};
use tokio::sync::mpsc;
use tray_icon::menu::MenuItem;
use tray_icon::TrayIcon;

use crate::backend::downloader::{self, DownloadJobConfig, PendingDownloadPrompt};
use crate::backend::errors::{self, DecodedError, SuggestedAction};
use crate::backend::iso::IsoSystemProfile;
use crate::backend::live_audit::LiveAuditReport;
use crate::backend::scheduler;
use crate::backend::system::SystemDiagnostics;
use crate::backend::updater::ReleaseInfo;
use crate::backend::{
    wua, BackendCommand, BackendEvent, CatalogEnrichState, DeliveryMethod, InstalledPackage,
    OperationKind, OperationProgress, OsMetadata, UpdateItem,
};
use crate::config::{AppConfig, Language};
use crate::i18n::{self, StatusMessage};
use crate::logger;
use crate::ui::{
    history_view, iso_view, maintenance_view, settings_view, theme, updates_view,
};

const SIDEBAR_ICON_PNG: &[u8] = include_bytes!("../assets/icon_32.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Updates,
    IsoRecovery,
    History,
    Maintenance,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistorySubTab {
    Installed,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    CheckForUpdates,
    Exit,
}

pub struct TrayState {
    _tray_icon: TrayIcon,
    show_item: MenuItem,
    check_item: MenuItem,
    exit_item: MenuItem,
}

impl TrayState {
    pub fn new(
        tray_icon: TrayIcon,
        show_item: MenuItem,
        check_item: MenuItem,
        exit_item: MenuItem,
    ) -> Self {
        Self {
            _tray_icon: tray_icon,
            show_item,
            check_item,
            exit_item,
        }
    }

    pub fn update_labels(&self, lang: Language) {
        let s = i18n::tr(lang);
        self.show_item.set_text(s.tray_show);
        self.check_item.set_text(s.tray_check_updates);
        self.exit_item.set_text(s.tray_exit);
    }
}

#[derive(Debug, Clone)]
pub struct StatusBanner {
    pub tab: Option<NavTab>,
    pub is_error: bool,
    pub message: StatusMessage,
    pub decoded: Option<&'static DecodedError>,
}

impl StatusBanner {
    pub fn info_for(tab: Option<NavTab>, message: StatusMessage) -> Self {
        Self {
            tab,
            is_error: false,
            message,
            decoded: None,
        }
    }

    pub fn error_for(tab: Option<NavTab>, message: StatusMessage) -> Self {
        let decoded = errors::extract_and_decode(&message.format(Language::En));
        Self {
            tab,
            is_error: true,
            message,
            decoded,
        }
    }

    pub fn from_outcome(tab: Option<NavTab>, is_error: bool, message: StatusMessage) -> Self {
        if is_error {
            Self::error_for(tab, message)
        } else {
            Self::info_for(tab, message)
        }
    }
}

pub struct FastWuApp {
    pub config: AppConfig,
    pub data_dir: PathBuf,
    pub config_dirty: bool,
    pub active_tab: NavTab,
    pub history_sub_tab: HistorySubTab,
    pub os_info: OsMetadata,
    pub diagnostics: SystemDiagnostics,
    pub reboot_banner_dismissed: bool,
    pub show_reboot_confirm: bool,
    pub pending_metered_prompt: Option<PendingDownloadPrompt>,
    pub pending_uninstall_pkg: Option<InstalledPackage>,
    pub pending_iso_launch: Option<PathBuf>,
    pub last_download_dir: Option<PathBuf>,
    pub aria2_installed: bool,
    pub iso_profile: Option<IsoSystemProfile>,
    pub iso_session_blocked_code: Option<String>,
    pub iso_auto_upgrade: bool,
    pub mounted_iso_path: Option<PathBuf>,
    pub wu_pause_expiry: Option<String>,
    pub auto_reboot_deadline: Option<Instant>,
    last_bg_check: Instant,
    pub operation: OperationProgress,
    pub status_banner: Option<StatusBanner>,
    pub updates: Vec<UpdateItem>,
    pub catalog_fallback_items: Vec<UpdateItem>,
    pub installed_packages: Vec<InstalledPackage>,
    pub kb_search_query: String,
    pub download_only: bool,
    pub iso_url_input: String,
    pub iso_local_path: Option<PathBuf>,
    pub history_search: String,
    pub pause_weeks: u8,
    pub debug_copied_feedback: bool,
    pub available_app_update: Option<ReleaseInfo>,
    app_icon_texture: Option<egui::TextureHandle>,
    #[cfg(debug_assertions)]
    ui_audit: Option<UiAuditState>,
    live_audit: Option<LiveAuditState>,
    pub backend_tx: mpsc::UnboundedSender<BackendCommand>,
    backend_rx: mpsc::UnboundedReceiver<BackendEvent>,
    _runtime: tokio::runtime::Runtime,
    pub tray: Option<TrayState>,
    tray_rx: std_mpsc::Receiver<TrayAction>,
    pub window_visible: bool,
    pub force_exit: Arc<AtomicBool>,
}

fn load_sidebar_icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(SIDEBAR_ICON_PNG).ok()?;
    let rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    let color_img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    Some(ctx.load_texture("fastwu_sidebar_icon", color_img, egui::TextureOptions::LINEAR))
}

impl FastWuApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ctx: &egui::Context,
        config: AppConfig,
        data_dir: PathBuf,
        runtime: tokio::runtime::Runtime,
        backend_tx: mpsc::UnboundedSender<BackendCommand>,
        backend_rx: mpsc::UnboundedReceiver<BackendEvent>,
        tray: Option<TrayState>,
        tray_rx: std_mpsc::Receiver<TrayAction>,
        start_visible: bool,
        force_exit: Arc<AtomicBool>,
    ) -> Self {
        let aria2_installed = downloader::is_aria2_installed(&data_dir);
        let app_icon_texture = load_sidebar_icon(ctx);
        Self {
            config,
            data_dir,
            config_dirty: false,
            active_tab: NavTab::Updates,
            history_sub_tab: HistorySubTab::Installed,
            os_info: OsMetadata::placeholder(),
            diagnostics: SystemDiagnostics::default(),
            reboot_banner_dismissed: false,
            show_reboot_confirm: false,
            pending_metered_prompt: None,
            pending_uninstall_pkg: None,
            pending_iso_launch: None,
            last_download_dir: None,
            aria2_installed,
            iso_profile: None,
            iso_session_blocked_code: None,
            iso_auto_upgrade: true,
            mounted_iso_path: None,
            wu_pause_expiry: None,
            auto_reboot_deadline: None,
            last_bg_check: Instant::now(),
            operation: OperationProgress::idle(),
            status_banner: None,
            updates: Vec::new(),
            catalog_fallback_items: Vec::new(),
            installed_packages: Vec::new(),
            kb_search_query: String::new(),
            download_only: false,
            iso_url_input: String::new(),
            iso_local_path: None,
            history_search: String::new(),
            pause_weeks: 1,
            debug_copied_feedback: false,
            available_app_update: None,
            app_icon_texture,
            #[cfg(debug_assertions)]
            ui_audit: None,
            live_audit: None,
            backend_tx,
            backend_rx,
            _runtime: runtime,
            tray,
            tray_rx,
            window_visible: start_visible,
            force_exit,
        }
    }

    fn process_tray_events(&mut self, ctx: &egui::Context) {
        while let Ok(action) = self.tray_rx.try_recv() {
            match action {
                TrayAction::Show => {
                    self.reveal_window(ctx);
                }
                TrayAction::CheckForUpdates => {
                    self.reveal_window(ctx);
                    self.active_tab = NavTab::Updates;
                    self.clear_tab_banner(NavTab::Updates);
                    let _ = self.backend_tx.send(BackendCommand::ScanUpdates {
                        include_drivers: self.config.include_drivers,
                        include_optional_preview: self.config.include_optional_preview,
                        os_info: self.os_info.clone(),
                        proxy_url: self.config.proxy_url.clone(),
                    });
                }
                TrayAction::Exit => {
                    self.force_exit.store(true, Ordering::SeqCst);
                    let _ = self.backend_tx.send(BackendCommand::Shutdown);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }

    fn reveal_window(&mut self, ctx: &egui::Context) {
        self.window_visible = true;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    pub fn clear_tab_banner(&mut self, tab: NavTab) {
        if self
            .status_banner
            .as_ref()
            .is_some_and(|b| b.tab.is_none() || b.tab == Some(tab))
        {
            self.status_banner = None;
        }
    }

    pub fn trigger_catalog_enrichment_for_visible(&mut self) {
        let mut to_enrich = Vec::new();
        for item in &mut self.updates {
            let visible = wua::is_visible_for_settings(
                item,
                self.config.include_defender,
                self.config.include_drivers,
                self.config.include_optional_preview,
            );
            if visible
                && item.delivery_method == DeliveryMethod::CatalogDism
                && item.display_size_bytes().is_none()
                && item.catalog_enrich_state == CatalogEnrichState::Idle
                && !item.kb_ids.is_empty()
            {
                item.catalog_enrich_state = CatalogEnrichState::Checking;
                to_enrich.push(item.clone());
            }
        }
        if !to_enrich.is_empty() {
            let _ = self.backend_tx.send(BackendCommand::EnrichCatalogUpdates {
                items: to_enrich,
                os_info: self.os_info.clone(),
                proxy_url: self.config.proxy_url.clone(),
            });
        }
    }

    pub fn trigger_preview_discovery_if_enabled(&mut self) {
        if !self.config.include_optional_preview || self.updates.is_empty() {
            return;
        }
        let existing_kbs: Vec<String> = self
            .updates
            .iter()
            .flat_map(|u| u.kb_ids.iter().cloned())
            .collect();
        let _ = self.backend_tx.send(BackendCommand::DiscoverPreviewUpdates {
            os_info: self.os_info.clone(),
            existing_kbs,
            proxy_url: self.config.proxy_url.clone(),
        });
    }

    pub fn is_pending_reboot(&self) -> bool {
        self.diagnostics.pending_reboot.any()
    }

    pub fn should_show_expanded_operation_card(&self, tab: NavTab) -> bool {
        if !self.operation.is_busy() || !self.operation.has_detailed_telemetry() {
            return false;
        }
        matches!(
            (tab, self.operation.kind),
            (
                NavTab::Updates,
                OperationKind::Downloading | OperationKind::Installing
            ) | (NavTab::IsoRecovery, OperationKind::IsoRecovery)
        )
    }

    pub fn download_job_config(
        &self,
        download_only: bool,
        metered_confirmed: bool,
    ) -> DownloadJobConfig {
        DownloadJobConfig {
            cache_dir: self.config.effective_cache_dir(&self.data_dir),
            data_dir: self.data_dir.clone(),
            engine: self.config.download_engine,
            threads: self.config.download_threads,
            speed_limit_mb_s: self.config.speed_limit_mb_s,
            proxy_url: self.config.proxy_url.clone(),
            warn_on_metered: self.config.warn_on_metered_connection,
            metered_confirmed,
            download_only,
        }
    }

    pub fn trigger_suggested_action(&mut self, action: SuggestedAction) {
        match action {
            SuggestedAction::ResetWuCache
            | SuggestedAction::RunDismRestoreHealth
            | SuggestedAction::RunSfcScan
            | SuggestedAction::RunWinSxSCleanup => {
                self.active_tab = NavTab::Maintenance;
            }
            SuggestedAction::OpenSettings => {
                self.active_tab = NavTab::Settings;
            }
            SuggestedAction::RebootSystem => {
                self.show_reboot_confirm = true;
            }
        }
    }

    fn process_backend_events(&mut self) {
        while let Ok(event) = self.backend_rx.try_recv() {
            match event {
                BackendEvent::SystemStatusUpdated {
                    os_info,
                    diagnostics,
                } => {
                    let was_pending = self.diagnostics.pending_reboot.any();
                    let now_pending = diagnostics.pending_reboot.any();
                    if !was_pending && now_pending {
                        self.reboot_banner_dismissed = false;
                    }
                    self.os_info = os_info;
                    self.diagnostics = diagnostics;
                }
                BackendEvent::OperationUpdated(progress) => {
                    self.operation = progress;
                }
                BackendEvent::OperationFinished { tab, ok, message } => {
                    self.operation = OperationProgress::idle();
                    if !message.is_empty() {
                        if !self.window_visible {
                            let lang = self.config.language;
                            let s = i18n::tr(lang);
                            let title = if ok {
                                s.toast_task_done_title
                            } else {
                                s.toast_task_failed_title
                            };
                            scheduler::send_toast_notification(title, &message.format(lang));
                        }
                        self.status_banner = Some(StatusBanner::from_outcome(tab, !ok, message));
                    }
                }
                BackendEvent::UpdatesScanned(items) => {
                    let mut cached_by_id: std::collections::HashMap<String, UpdateItem> =
                        std::collections::HashMap::new();
                    for prev in &self.updates {
                        cached_by_id.insert(prev.update_id.clone(), prev.clone());
                    }

                    let scanned_kbs: std::collections::HashSet<String> = items
                        .iter()
                        .flat_map(|u| u.kb_ids.iter().map(|k| wua::normalize_kb_id(k)))
                        .collect();

                    self.updates.retain(|u| {
                        u.is_manual_catalog_only()
                            || (self.config.include_optional_preview
                                && u.update_id.starts_with("preview-catalog:")
                                && !u
                                    .kb_ids
                                    .iter()
                                    .any(|k| scanned_kbs.contains(&wua::normalize_kb_id(k))))
                    });

                    for mut item in items {
                        if let Some(prev) = cached_by_id.get(&item.update_id) {
                            item.selected = prev.selected;
                            if !prev.catalog_files.is_empty() {
                                item.catalog_id = prev.catalog_id.clone();
                                item.catalog_files = prev.catalog_files.clone();
                                item.catalog_size_bytes = prev.catalog_size_bytes;
                                item.catalog_enrich_state = prev.catalog_enrich_state;
                            }
                        }
                        self.updates.push(item);
                    }
                    self.catalog_fallback_items.clear();
                    self.trigger_catalog_enrichment_for_visible();
                }
                BackendEvent::PreviewUpdatesDiscovered(preview_items) => {
                    if self.config.include_optional_preview {
                        for item in preview_items {
                            let dup = self.updates.iter().any(|existing| {
                                existing.update_id == item.update_id
                                    || (!item.kb_ids.is_empty()
                                        && existing.kb_ids.iter().any(|ek| {
                                            item.kb_ids.iter().any(|ik| ek.eq_ignore_ascii_case(ik))
                                        }))
                            });
                            if !dup {
                                self.updates.push(item);
                            }
                        }
                    }
                }
                BackendEvent::UpdateCatalogEnriched {
                    update_id,
                    catalog_id,
                    catalog_files,
                    catalog_size_bytes,
                    found,
                } => {
                    if let Some(existing) =
                        self.updates.iter_mut().find(|u| u.update_id == update_id)
                    {
                        if found {
                            existing.catalog_id = catalog_id;
                            existing.catalog_files = catalog_files;
                            if catalog_size_bytes.is_some() {
                                existing.catalog_size_bytes = catalog_size_bytes;
                            }
                            existing.catalog_enrich_state = CatalogEnrichState::Resolved;
                        } else {
                            existing.catalog_enrich_state = CatalogEnrichState::Unavailable;
                        }
                    }
                }
                BackendEvent::CatalogSearchResults { query: _, items } => {
                    self.updates.retain(|u| !u.is_manual_catalog_only());
                    for item in items.into_iter().rev() {
                        self.updates.insert(0, item);
                    }
                }
                BackendEvent::UpdateHiddenChanged {
                    update_id,
                    is_hidden,
                } => {
                    for item in &mut self.updates {
                        if item.update_id == update_id {
                            item.is_hidden = is_hidden;
                            if is_hidden {
                                item.selected = false;
                            }
                        }
                    }
                }
                BackendEvent::CatalogResolved {
                    resolved,
                    missing_from_catalog,
                    download_only: _,
                } => {
                    for res in resolved {
                        if let Some(existing) =
                            self.updates.iter_mut().find(|u| u.update_id == res.update_id)
                        {
                            existing.catalog_id = res.catalog_id;
                            existing.catalog_files = res.catalog_files;
                            if res.catalog_size_bytes.is_some() {
                                existing.catalog_size_bytes = res.catalog_size_bytes;
                            }
                        }
                    }
                    self.catalog_fallback_items = missing_from_catalog;
                }
                BackendEvent::MeteredConfirmationRequired(prompt) => {
                    self.pending_metered_prompt = Some(prompt);
                }
                BackendEvent::DownloadCompleted {
                    download_only: _,
                    output_dir,
                    downloaded_files: _,
                    missing_from_catalog,
                } => {
                    self.last_download_dir = Some(output_dir);
                    self.catalog_fallback_items = missing_from_catalog;
                }
                BackendEvent::Aria2InstallFinished {
                    ok: _,
                    message: _,
                    installed,
                } => {
                    self.aria2_installed = installed;
                }
                BackendEvent::InstalledPackagesLoaded(list) => {
                    self.installed_packages = list;
                }
                BackendEvent::RebootRequiredAfterInstall { summary: _ } => {
                    self.reboot_banner_dismissed = false;
                    if self.config.auto_reboot_after_install {
                        self.auto_reboot_deadline =
                            Some(Instant::now() + Duration::from_secs(30));
                    }
                }
                BackendEvent::IsoProfileLoaded(profile) => {
                    self.iso_profile = Some(profile);
                }
                BackendEvent::IsoAutoResolveBlocked { code } => {
                    self.iso_session_blocked_code = Some(code);
                }
                BackendEvent::IsoDownloaded(path) => {
                    self.iso_session_blocked_code = None;
                    self.iso_local_path = Some(path);
                }
                BackendEvent::IsoMounted(path) => {
                    self.mounted_iso_path = Some(path);
                }
                BackendEvent::IsoDismounted => {
                    self.mounted_iso_path = None;
                }
                BackendEvent::WuPauseStateUpdated(expiry) => {
                    self.wu_pause_expiry = expiry;
                }
                BackendEvent::BackgroundUpdatesFound { count } => {
                    if count > 0 {
                        let lang = self.config.language;
                        let s = i18n::tr(lang);
                        let body = StatusMessage::BackgroundUpdatesAvailable { count }.format(lang);
                        scheduler::send_toast_notification(s.toast_bg_updates_title, &body);
                    }
                }
                BackendEvent::SelfUpdateChecked {
                    release,
                    message,
                    is_error,
                    silent,
                } => {
                    if let Some(info) = release {
                        if info.is_newer {
                            let tag = info.tag_name.clone();
                            self.available_app_update = Some(info);
                            if !silent {
                                self.status_banner = Some(StatusBanner::info_for(
                                    Some(NavTab::Settings),
                                    StatusMessage::SelfUpdateAvailable { tag },
                                ));
                            }
                        } else if !silent {
                            self.status_banner = Some(StatusBanner::info_for(
                                Some(NavTab::Settings),
                                StatusMessage::SelfUpdateUpToDate,
                            ));
                        }
                    } else if !silent {
                        if let Some(msg) = message {
                            self.status_banner = Some(StatusBanner::from_outcome(
                                Some(NavTab::Settings),
                                is_error,
                                msg,
                            ));
                        }
                    }
                }
                BackendEvent::StatusNotice {
                    tab,
                    is_error,
                    message,
                } => {
                    self.status_banner = Some(StatusBanner::from_outcome(tab, is_error, message));
                }
                BackendEvent::LiveAuditCompleted(payload) => {
                    self.os_info = payload.os_info;
                    self.diagnostics = payload.diagnostics;
                    self.iso_profile = Some(payload.iso_profile);
                    self.wu_pause_expiry = payload.wu_pause_expiry;
                    self.updates = payload.updates;
                    self.installed_packages = payload.installed_packages;
                    self.iso_session_blocked_code = payload.iso_blocked_code;
                    if let Some(live) = self.live_audit.as_mut() {
                        live.report = Some(payload.report);
                        live.ready_for_shots = true;
                        live.settle_frames = 0;
                        live.requested = false;
                    }
                }
            }
        }
    }

    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            if !self.force_exit.load(Ordering::SeqCst)
                && self.config.minimize_to_tray
                && self.tray.is_some()
            {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                self.window_visible = false;
                logger::info("Window minimized to system tray.");
            } else {
                let _ = self.backend_tx.send(BackendCommand::Shutdown);
            }
        }
    }

    fn persist_dirty_config(&mut self) {
        if self.config_dirty {
            self.config.clamp();
            if let Err(err) = self.config.save(&self.data_dir) {
                logger::error(&err);
                self.status_banner = Some(StatusBanner::error_for(
                    Some(NavTab::Settings),
                    StatusMessage::Raw(err),
                ));
            }
            self.config_dirty = false;
        }
    }

    fn render_nav_rail(&mut self, ctx: &egui::Context) {
        let p = theme::palette(ctx);
        let s = i18n::tr(self.config.language);

        let frame = egui::Frame::new()
            .fill(p.bg_rail)
            .stroke(Stroke::new(1.0_f32, p.divider))
            .inner_margin(Margin::same(theme::SPACE_MD as i8));

        egui::SidePanel::left("fastwu_nav_rail")
            .resizable(false)
            .exact_width(theme::NAV_RAIL_WIDTH)
            .frame(frame)
            .show(ctx, |ui| {
                ui.add_space(theme::SPACE_XS);
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.app_icon_texture {
                        ui.add(
                            egui::Image::from_texture(tex)
                                .fit_to_exact_size(egui::vec2(24.0, 24.0)),
                        );
                        ui.add_space(2.0);
                    }
                    ui.label(theme::bold_text(s.app_title, 20.0, p.text_primary));
                    theme::subtle_version_badge(
                        ui,
                        concat!("v", env!("CARGO_PKG_VERSION")),
                    );
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new(s.manual_control_badge)
                        .size(theme::FONT_CAPTION)
                        .color(p.text_muted),
                );
                ui.add_space(theme::SPACE_LG);

                let nav_items = [
                    (NavTab::Updates, theme::NavIcon::Updates, s.nav_updates),
                    (NavTab::IsoRecovery, theme::NavIcon::IsoRecovery, s.nav_iso),
                    (NavTab::History, theme::NavIcon::History, s.nav_history),
                    (NavTab::Maintenance, theme::NavIcon::Maintenance, s.nav_maintenance),
                    (NavTab::Settings, theme::NavIcon::Settings, s.nav_settings),
                ];

                for (tab, icon, label) in nav_items {
                    if theme::nav_rail_item(ui, icon, label, self.active_tab == tab).clicked() {
                        self.active_tab = tab;
                        self.debug_copied_feedback = false;
                    }
                    ui.add_space(2.0);
                }
            });
    }

    fn render_header(&self, ctx: &egui::Context) {
        let p = theme::palette(ctx);
        let lang = self.config.language;
        let s = i18n::tr(lang);

        let frame = egui::Frame::new()
            .fill(p.bg_header)
            .stroke(Stroke::new(1.0_f32, p.divider))
            .inner_margin(Margin::symmetric(theme::SPACE_LG as i8, 8));

        egui::TopBottomPanel::top("fastwu_header")
            .exact_height(theme::HEADER_HEIGHT)
            .frame(frame)
            .show(ctx, |ui| {
                theme::single_line_sides_height(
                    ui,
                    32.0,
                    |ui| {
                        if self.operation.is_busy() {
                            if !self.operation.is_paused {
                                ui.add(egui::Spinner::new().size(14.0));
                            } else {
                                theme::pill_badge(
                                    ui,
                                    s.status_paused,
                                    p.warning_bg,
                                    p.warning_fg,
                                );
                            }

                            let headline_msg = self.operation.message.format(lang);
                            let raw_compact = self
                                .operation
                                .compact_label
                                .as_ref()
                                .map(|m| m.format(lang))
                                .unwrap_or_else(|| headline_msg.clone());
                            let base_label = if raw_compact.trim().is_empty() {
                                s.status_working.to_string()
                            } else {
                                raw_compact
                            };
                            let status_text = if let Some(frac) = self.operation.fraction {
                                format!("{base_label} • {:.0}%", frac.clamp(0.0, 1.0) * 100.0)
                            } else {
                                base_label
                            };
                            let hover_text = match &self.operation.detail {
                                Some(d) => format!("{headline_msg}\n{}", d.format(lang)),
                                None => headline_msg,
                            };

                            let reserve = if self.operation.can_cancel
                                || self.operation.can_pause_cancel
                            {
                                190.0
                            } else {
                                120.0
                            };
                            let max_label_w = (ui.available_width() - reserve).max(80.0);
                            ui.scope(|ui| {
                                ui.set_max_width(max_label_w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&status_text)
                                            .size(theme::FONT_CAPTION)
                                            .color(p.text_primary),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&hover_text);
                            });

                            theme::progress_bar_compact(ui, 100.0, self.operation.fraction);

                            if self.operation.can_cancel || self.operation.can_pause_cancel {
                                let cancel_btn = egui::Button::new(
                                    RichText::new(s.btn_cancel_task)
                                        .size(theme::FONT_CAPTION)
                                        .color(p.text_primary),
                                )
                                .min_size(egui::vec2(0.0, 24.0))
                                .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL));
                                if ui.add(cancel_btn).clicked() {
                                    let _ =
                                        self.backend_tx.send(BackendCommand::CancelOperation);
                                }
                            }
                        } else {
                            ui.add_space(1.0);
                        }
                    },
                    |ui| {
                        theme::pill_badge(
                            ui,
                            &self.os_info.badge_label(),
                            p.bg_control,
                            p.text_secondary,
                        );

                        if let Some(rel) = self
                            .available_app_update
                            .as_ref()
                            .filter(|r| r.is_newer)
                        {
                            ui.add_space(theme::SPACE_SM);
                            let label = format!(
                                "{}: {}",
                                s.self_update_available_prefix, rel.tag_name
                            );
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .size(theme::FONT_CAPTION)
                                    .color(p.info_fg),
                            )
                            .fill(p.info_bg)
                            .stroke(Stroke::new(1.0_f32, p.info_border))
                            .corner_radius(egui::CornerRadius::same(theme::RADIUS_PILL));
                            if ui.add(btn).on_hover_text(&rel.html_url).clicked() {
                                let _ = open::that_detached(&rel.html_url);
                            }
                        }
                    },
                );
            });
    }

    fn render_pending_reboot_banner(&mut self, ctx: &egui::Context) {
        if !self.is_pending_reboot() || self.reboot_banner_dismissed {
            return;
        }
        let p = theme::palette(ctx);
        let lang = self.config.language;
        let s = i18n::tr(lang);
        let reasons = self.diagnostics.pending_reboot.reasons_localized(lang);

        let frame = egui::Frame::new()
            .fill(p.warning_bg)
            .stroke(Stroke::new(1.0_f32, p.warning_border))
            .inner_margin(Margin::symmetric(theme::SPACE_LG as i8, theme::SPACE_SM as i8));

        egui::TopBottomPanel::top("fastwu_pending_reboot")
            .frame(frame)
            .show(ctx, |ui| {
                theme::multiline_action_row(
                    ui,
                    |ui| {
                        ui.horizontal_top(|ui| {
                            theme::caution_icon(ui, p.warning_icon);
                            ui.add_space(theme::SPACE_XS);
                            ui.vertical(|ui| {
                                ui.add(
                                    egui::Label::new(theme::bold_text(
                                        s.reboot_banner_title,
                                        theme::FONT_BODY,
                                        p.warning_fg,
                                    ))
                                    .wrap(),
                                );
                                let desc = if reasons.is_empty() {
                                    s.reboot_banner_desc.to_string()
                                } else {
                                    format!("{} ({})", s.reboot_banner_desc, reasons.join(", "))
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(desc)
                                            .size(theme::FONT_CAPTION)
                                            .color(p.text_secondary),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                    },
                    |ui| {
                        if theme::close_icon_button(ui, s.btn_dismiss).clicked() {
                            self.reboot_banner_dismissed = true;
                        }
                        ui.add_space(theme::SPACE_XS);
                        if theme::add_primary_button(ui, true, s.reboot_now_btn).clicked() {
                            self.show_reboot_confirm = true;
                        }
                    },
                );
            });
    }

    fn render_reboot_confirm_modal(&mut self, ctx: &egui::Context) {
        if !self.show_reboot_confirm {
            return;
        }
        let p = theme::palette(ctx);
        let s = i18n::tr(self.config.language);

        let frame = theme::card_frame(ctx);
        egui::Window::new(s.reboot_confirm_title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(s.reboot_confirm_body)
                            .size(theme::FONT_BODY)
                            .color(p.text_primary),
                    )
                    .wrap(),
                );
                ui.add_space(theme::SPACE_MD);
                ui.horizontal(|ui| {
                    if theme::add_primary_button(ui, true, s.btn_confirm_reboot).clicked() {
                        self.show_reboot_confirm = false;
                        let _ = self.backend_tx.send(BackendCommand::RebootNow);
                    }
                    if ui
                        .add(theme::secondary_button(ctx, s.btn_cancel))
                        .clicked()
                    {
                        self.show_reboot_confirm = false;
                    }
                });
            });
    }

    fn render_metered_confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(prompt) = self.pending_metered_prompt.clone() else {
            return;
        };
        let p = theme::palette(ctx);
        let lang = self.config.language;
        let s = i18n::tr(lang);

        let size_text = if prompt.total_bytes > 0 {
            crate::ui::format_bytes(prompt.total_bytes, s.size_unknown, lang)
        } else {
            s.size_unknown.to_string()
        };

        let frame = theme::card_frame(ctx);
        egui::Window::new(s.metered_modal_title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{} (~{})", s.metered_modal_body, size_text))
                            .size(theme::FONT_BODY)
                            .color(p.text_primary),
                    )
                    .wrap(),
                );
                ui.add_space(theme::SPACE_MD);
                ui.horizontal(|ui| {
                    if theme::add_primary_button(ui, true, s.btn_continue_download).clicked() {
                        self.pending_metered_prompt = None;
                        let cfg = self.download_job_config(prompt.download_only, true);
                        if prompt.is_iso {
                            if let Some(url) = prompt.iso_url {
                                let _ = self.backend_tx.send(BackendCommand::DownloadIsoFromUrl {
                                    url,
                                    config: cfg,
                                });
                            }
                        } else {
                            let _ = self.backend_tx.send(BackendCommand::StartCatalogDownload {
                                items: prompt.items,
                                os_info: self.os_info.clone(),
                                config: cfg,
                                create_restore_point: prompt.create_restore_point,
                                auto_delete_cache: prompt.auto_delete_cache,
                            });
                        }
                    }
                    if ui
                        .add(theme::secondary_button(ctx, s.btn_cancel))
                        .clicked()
                    {
                        self.catalog_fallback_items = prompt.missing_from_catalog;
                        self.pending_metered_prompt = None;
                    }
                });
            });
    }

    fn render_uninstall_confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(pkg) = self.pending_uninstall_pkg.clone() else {
            return;
        };
        let p = theme::palette(ctx);
        let s = i18n::tr(self.config.language);

        egui::Window::new(s.uninstall_confirm_title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(theme::card_frame(ctx))
            .show(ctx, |ui| {
                ui.set_max_width(450.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(s.uninstall_confirm_body)
                            .size(theme::FONT_BODY)
                            .color(p.text_primary),
                    )
                    .wrap(),
                );
                ui.add_space(theme::SPACE_XS);
                ui.add(
                    egui::Label::new(theme::bold_text(
                        &pkg.title,
                        theme::FONT_CAPTION,
                        p.text_secondary,
                    ))
                    .wrap(),
                );
                ui.add_space(theme::SPACE_MD);
                ui.horizontal(|ui| {
                    if theme::add_primary_button(ui, true, s.btn_uninstall).clicked() {
                        self.pending_uninstall_pkg = None;
                        let _ = self.backend_tx.send(BackendCommand::UninstallPackage {
                            package_identity: pkg.package_identity,
                            cache_dir: self.config.effective_cache_dir(&self.data_dir),
                            create_restore_point: self.config.create_restore_point,
                        });
                    }
                    if ui.add(theme::secondary_button(ctx, s.btn_cancel)).clicked() {
                        self.pending_uninstall_pkg = None;
                    }
                });
            });
    }

    fn render_iso_confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(iso_path) = self.pending_iso_launch.clone() else {
            return;
        };
        let p = theme::palette(ctx);
        let s = i18n::tr(self.config.language);

        egui::Window::new(s.iso_confirm_title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(theme::card_frame(ctx))
            .show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(s.iso_confirm_body)
                            .size(theme::FONT_BODY)
                            .color(p.text_primary),
                    )
                    .wrap(),
                );
                ui.add_space(theme::SPACE_XS);
                ui.add(
                    egui::Label::new(
                        RichText::new(iso_path.display().to_string())
                            .size(theme::FONT_CAPTION)
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
                ui.add_space(theme::SPACE_SM);
                ui.checkbox(&mut self.iso_auto_upgrade, s.iso_confirm_auto_upgrade);
                ui.add_space(theme::SPACE_MD);
                ui.horizontal(|ui| {
                    if theme::add_primary_button(ui, true, s.btn_launch_iso_repair).clicked() {
                        self.pending_iso_launch = None;
                        let _ = self.backend_tx.send(BackendCommand::LaunchIsoRepair {
                            iso_path,
                            auto_upgrade: self.iso_auto_upgrade,
                        });
                    }
                    if ui.add(theme::secondary_button(ctx, s.btn_cancel)).clicked() {
                        self.pending_iso_launch = None;
                    }
                });
            });
    }

    fn render_auto_reboot_overlay(&mut self, ctx: &egui::Context) {
        let Some(deadline) = self.auto_reboot_deadline else {
            return;
        };
        let now = Instant::now();
        if now >= deadline {
            self.auto_reboot_deadline = None;
            let _ = self.backend_tx.send(BackendCommand::RebootNow);
            return;
        }

        let remaining = deadline.duration_since(now).as_secs_f32();
        let secs = remaining.ceil() as u64;
        let frac = (remaining / 30.0).clamp(0.0, 1.0);
        ctx.request_repaint_after(Duration::from_millis(200));

        let p = theme::palette(ctx);
        let s = i18n::tr(self.config.language);

        egui::Window::new(s.auto_reboot_title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(theme::card_frame(ctx))
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{} {secs}{}", s.auto_reboot_body, s.unit_sec))
                            .size(theme::FONT_BODY)
                            .color(p.warning_icon),
                    )
                    .wrap(),
                );
                ui.add_space(theme::SPACE_SM);
                theme::progress_bar(ui, Some(frac), false);
                ui.add_space(theme::SPACE_MD);
                ui.horizontal(|ui| {
                    if theme::add_primary_button(ui, true, s.btn_cancel_reboot).clicked() {
                        self.auto_reboot_deadline = None;
                    }
                    if ui
                        .add(theme::secondary_button(ctx, s.reboot_now_btn))
                        .clicked()
                    {
                        self.auto_reboot_deadline = None;
                        let _ = self.backend_tx.send(BackendCommand::RebootNow);
                    }
                });
            });
    }

    fn maybe_trigger_background_check(&mut self, ctx: &egui::Context) {
        if !self.config.background_check_enabled {
            return;
        }
        let interval = scheduler::interval_duration(self.config.background_check_interval);
        if self.last_bg_check.elapsed() >= interval && !self.operation.is_busy() {
            self.last_bg_check = Instant::now();
            let _ = self.backend_tx.send(BackendCommand::BackgroundSilentCheck {
                include_defender: self.config.include_defender,
                include_drivers: self.config.include_drivers,
                include_optional_preview: self.config.include_optional_preview,
            });
        }
        ctx.request_repaint_after(Duration::from_secs(300));
    }

    fn render_central_content(&mut self, ctx: &egui::Context) {
        let p = theme::palette(ctx);
        #[cfg(debug_assertions)]
        let ui_scroll_bottom = self
            .ui_audit
            .as_ref()
            .and_then(|a| a.shots.get(a.index))
            .is_some_and(|s| s.scroll_to_bottom);
        #[cfg(not(debug_assertions))]
        let ui_scroll_bottom = false;
        let live_scroll_bottom = self
            .live_audit
            .as_ref()
            .filter(|l| l.ready_for_shots)
            .and_then(|l| l.shots.get(l.index))
            .is_some_and(|s| s.scroll_to_bottom);
        let force_scroll_bottom = ui_scroll_bottom || live_scroll_bottom;

        let frame = egui::Frame::new()
            .fill(p.bg_canvas)
            .inner_margin(Margin::same(theme::SPACE_XL as i8));

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            let output = egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| match self.active_tab {
                    NavTab::Updates => updates_view::show(ui, self),
                    NavTab::IsoRecovery => iso_view::show(ui, self),
                    NavTab::History => history_view::show(ui, self),
                    NavTab::Maintenance => maintenance_view::show(ui, self),
                    NavTab::Settings => settings_view::show(ui, self),
                });
            if force_scroll_bottom {
                let max_offset = (output.content_size.y - output.inner_rect.height()).max(0.0);
                if (output.state.offset.y - max_offset).abs() > 1.0 {
                    let mut state = output.state;
                    state.offset.y = max_offset;
                    state.store(ui.ctx(), output.id);
                    ui.ctx().request_repaint();
                }
            }
        });
    }
}

struct LiveAuditShot {
    filename: &'static str,
    tab: NavTab,
    history_sub_tab: HistorySubTab,
    theme_mode: crate::config::ThemeMode,
    language: Language,
    scroll_to_bottom: bool,
}

struct LiveAuditState {
    output_dir: PathBuf,
    shots: Vec<LiveAuditShot>,
    index: usize,
    settle_frames: u8,
    requested: bool,
    ready_for_shots: bool,
    report: Option<LiveAuditReport>,
}

impl FastWuApp {
    pub fn enable_live_audit(&mut self, ctx: &egui::Context, output_dir: PathBuf) {
        use crate::config::ThemeMode;

        let _ = std::fs::create_dir_all(&output_dir);
        self.config.include_defender = true;
        self.config.include_drivers = true;
        self.config.include_optional_preview = true;

        let shots = vec![
            LiveAuditShot {
                filename: "live_01_updates_dark_ru.png",
                tab: NavTab::Updates,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Dark,
                language: Language::Ru,
                scroll_to_bottom: false,
            },
            LiveAuditShot {
                filename: "live_02_updates_light_en.png",
                tab: NavTab::Updates,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Light,
                language: Language::En,
                scroll_to_bottom: false,
            },
            LiveAuditShot {
                filename: "live_03_iso_dark_ru.png",
                tab: NavTab::IsoRecovery,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Dark,
                language: Language::Ru,
                scroll_to_bottom: false,
            },
            LiveAuditShot {
                filename: "live_04_history_dark_ru.png",
                tab: NavTab::History,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Dark,
                language: Language::Ru,
                scroll_to_bottom: false,
            },
            LiveAuditShot {
                filename: "live_05_maintenance_dark_ru.png",
                tab: NavTab::Maintenance,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Dark,
                language: Language::Ru,
                scroll_to_bottom: false,
            },
            LiveAuditShot {
                filename: "live_06_settings_light_ru.png",
                tab: NavTab::Settings,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Light,
                language: Language::Ru,
                scroll_to_bottom: true,
            },
        ];

        self.live_audit = Some(LiveAuditState {
            output_dir,
            shots,
            index: 0,
            settle_frames: 0,
            requested: false,
            ready_for_shots: false,
            report: None,
        });
        ctx.request_repaint();
    }

    fn apply_current_live_shot(&mut self, ctx: &egui::Context) {
        let Some(live) = self.live_audit.as_ref() else {
            return;
        };
        let Some(shot) = live.shots.get(live.index) else {
            return;
        };
        self.active_tab = shot.tab;
        self.history_sub_tab = shot.history_sub_tab;
        self.config.theme = shot.theme_mode;
        self.config.language = shot.language;
        self.reboot_banner_dismissed = false;
        theme::apply_theme(ctx, shot.theme_mode);
        ctx.request_repaint();
    }

    fn step_live_audit(&mut self, ctx: &egui::Context) {
        let Some(ready) = self.live_audit.as_ref().map(|l| l.ready_for_shots) else {
            return;
        };
        if !ready {
            return;
        }

        let screenshots: Vec<Arc<egui::ColorImage>> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(Arc::clone(image)),
                    _ => None,
                })
                .collect()
        });

        let mut apply_first_or_next = false;
        let mut request_shot = false;
        let mut finalize_report = false;

        if let Some(live) = self.live_audit.as_mut() {
            if live.index == 0 && live.settle_frames == 0 && !live.requested {
                apply_first_or_next = true;
            }
            if live.index >= live.shots.len() {
                finalize_report = true;
            } else if live.requested {
                if let Some(img) = screenshots.last() {
                    let shot = &live.shots[live.index];
                    let out_path = live.output_dir.join(shot.filename);
                    let rgba: Vec<u8> = img
                        .pixels
                        .iter()
                        .flat_map(|c| c.to_srgba_unmultiplied())
                        .collect();
                    if let Err(err) = image::save_buffer_with_format(
                        &out_path,
                        &rgba,
                        img.width() as u32,
                        img.height() as u32,
                        image::ColorType::Rgba8,
                        image::ImageFormat::Png,
                    ) {
                        logger::error(&format!(
                            "Live audit failed writing '{}': {err}",
                            out_path.display()
                        ));
                    } else {
                        logger::info(&format!("Live audit captured '{}'.", out_path.display()));
                        if let Some(rep) = live.report.as_mut() {
                            rep.screenshots_captured.push(shot.filename.to_string());
                        }
                    }
                    live.index += 1;
                    live.settle_frames = 0;
                    live.requested = false;
                    if live.index >= live.shots.len() {
                        finalize_report = true;
                    } else {
                        apply_first_or_next = true;
                    }
                } else {
                    ctx.request_repaint();
                }
            } else if live.settle_frames < 6 {
                live.settle_frames += 1;
                ctx.request_repaint();
            } else {
                live.requested = true;
                request_shot = true;
            }
        }

        if apply_first_or_next {
            self.apply_current_live_shot(ctx);
        }
        if request_shot {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
            ctx.request_repaint();
        }
        if finalize_report {
            if let Some(live) = self.live_audit.as_ref() {
                if let Some(rep) = &live.report {
                    let report_path = live.output_dir.join("audit_report.json");
                    match serde_json::to_string_pretty(rep) {
                        Ok(json) => match File::create(&report_path) {
                            Ok(mut f) => {
                                let _ = f.write_all(json.as_bytes());
                                let _ = f.sync_all();
                                logger::info(&format!(
                                    "Live audit report written to '{}'.",
                                    report_path.display()
                                ));
                            }
                            Err(err) => {
                                logger::error(&format!(
                                    "Failed creating '{}': {err}",
                                    report_path.display()
                                ));
                            }
                        },
                        Err(err) => {
                            logger::error(&format!("Failed serializing live audit JSON: {err}"));
                        }
                    }
                }
            }
            self.config_dirty = false;
            let _ = self.backend_tx.send(BackendCommand::Shutdown);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

#[cfg(debug_assertions)]
struct UiAuditShot {
    filename: &'static str,
    tab: NavTab,
    history_sub_tab: HistorySubTab,
    theme_mode: crate::config::ThemeMode,
    language: Language,
    pending_reboot: bool,
    scroll_to_bottom: bool,
    operation: OperationProgress,
}

#[cfg(debug_assertions)]
struct UiAuditState {
    output_dir: PathBuf,
    shots: Vec<UiAuditShot>,
    index: usize,
    settle_frames: u8,
    requested: bool,
}

#[cfg(debug_assertions)]
impl FastWuApp {
    pub fn enable_ui_audit(&mut self, ctx: &egui::Context, output_dir: PathBuf) {
        use crate::backend::{DeliveryMethod, UpdateCategory};
        use crate::config::ThemeMode;
        use crate::i18n::PackageFileRole;

        let _ = std::fs::create_dir_all(&output_dir);
        self.config.include_optional_preview = false;

        self.os_info = OsMetadata {
            product_name: "Windows 11 Pro".to_string(),
            edition_id: "Professional".to_string(),
            display_version: "24H2".to_string(),
            current_build: "26100".to_string(),
            ubr: 2314,
            arch: "x64".to_string(),
        };
        self.iso_profile = Some(IsoSystemProfile {
            ui_language: "en-US".to_string(),
            os_family: "Windows 11".to_string(),
            edition_id: "Professional".to_string(),
            arch: "x64".to_string(),
            official_page_url: "https://www.microsoft.com/software-download/windows11".to_string(),
        });
        self.updates = vec![
            UpdateItem {
                update_id: "audit-cu-1".to_string(),
                revision_number: Some(1),
                title: "2026-11 Cumulative Update for Windows 11 Version 24H2 for x64-based Systems (KB5046617)".to_string(),
                kb_ids: vec!["KB5046617".to_string()],
                category: UpdateCategory::Cumulative,
                min_download_size: 0,
                max_download_size: 97_216_585_728,
                catalog_size_bytes: None,
                is_mandatory: false,
                is_hidden: false,
                is_downloaded: false,
                support_url: Some("https://support.microsoft.com/help/5046617".to_string()),
                delivery_method: DeliveryMethod::CatalogDism,
                catalog_id: None,
                catalog_files: Vec::new(),
                catalog_enrich_state: CatalogEnrichState::Checking,
                selected: true,
            },
            UpdateItem {
                update_id: "audit-sec-2".to_string(),
                revision_number: Some(1),
                title: "2026-11 Cumulative Update for .NET Framework 3.5 and 4.8.1 for Windows 11, version 24H2 for x64 (KB5045934)".to_string(),
                kb_ids: vec!["KB5045934".to_string()],
                category: UpdateCategory::Security,
                min_download_size: 75_916_902,
                max_download_size: 75_916_902,
                catalog_size_bytes: None,
                is_mandatory: false,
                is_hidden: false,
                is_downloaded: false,
                support_url: Some("https://support.microsoft.com/help/5045934".to_string()),
                delivery_method: DeliveryMethod::CatalogDism,
                catalog_id: None,
                catalog_files: Vec::new(),
                catalog_enrich_state: CatalogEnrichState::Idle,
                selected: false,
            },
            UpdateItem {
                update_id: "audit-drv-3".to_string(),
                revision_number: Some(1),
                title: "Intel Corporation - Net - 23.80.1.3".to_string(),
                kb_ids: Vec::new(),
                category: UpdateCategory::Driver,
                min_download_size: 18_400_000,
                max_download_size: 18_400_000,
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
            },
            UpdateItem {
                update_id: "audit-hid-4".to_string(),
                revision_number: Some(1),
                title: "Windows Malicious Software Removal Tool x64 - v5.130 (KB890830)".to_string(),
                kb_ids: vec!["KB890830".to_string()],
                category: UpdateCategory::Other,
                min_download_size: 42_000_000,
                max_download_size: 42_000_000,
                catalog_size_bytes: None,
                is_mandatory: false,
                is_hidden: true,
                is_downloaded: false,
                support_url: Some("https://support.microsoft.com/help/890830".to_string()),
                delivery_method: DeliveryMethod::CatalogDism,
                catalog_id: None,
                catalog_files: Vec::new(),
                catalog_enrich_state: CatalogEnrichState::Idle,
                selected: false,
            },
            UpdateItem {
                update_id: "audit-prev-5".to_string(),
                revision_number: Some(1),
                title: "2026-11 Cumulative Update Preview for Windows 11 Version 24H2 for x64-based Systems (KB5132057)".to_string(),
                kb_ids: vec!["KB5132057".to_string()],
                category: UpdateCategory::Preview,
                min_download_size: 620_000_000,
                max_download_size: 910_000_000,
                catalog_size_bytes: None,
                is_mandatory: false,
                is_hidden: false,
                is_downloaded: false,
                support_url: Some("https://support.microsoft.com/help/5132057".to_string()),
                delivery_method: DeliveryMethod::CatalogDism,
                catalog_id: None,
                catalog_files: Vec::new(),
                catalog_enrich_state: CatalogEnrichState::Idle,
                selected: false,
            },
        ];
        self.installed_packages = vec![
            InstalledPackage {
                package_identity: "Package_for_RollupFix~31bf3856ad364e35~amd64~~26100.2314.1.11".to_string(),
                kb_id: "KB5044284".to_string(),
                title: "KB5044284 - Security Update for Windows 11 24H2".to_string(),
                installed_on: "2026-10-14".to_string(),
                state: "Installed".to_string(),
            },
            InstalledPackage {
                package_identity: "Package_for_DotNetRollup~31bf3856ad364e35~amd64~~10.0.9275.3".to_string(),
                kb_id: "KB5044030".to_string(),
                title: "KB5044030 - .NET Framework Security Update".to_string(),
                installed_on: "2026-10-14".to_string(),
                state: "Installed".to_string(),
            },
        ];

        let dl_op = OperationProgress {
            kind: OperationKind::Downloading,
            message: StatusMessage::PackageHeadline {
                headline: "KB5046617 — 2026-11 Cumulative Update for Windows 11 Version 24H2 for x64-based Systems".to_string(),
            },
            detail: Some(StatusMessage::PackageDownloadDetail {
                index: 1,
                total: 2,
                role: PackageFileRole::CheckpointPrerequisite,
            }),
            technical_filename: Some(
                "windows11.0-kb5043080-x64_953449672073f8fb99badb4cc6d5d7849b9c83e8.msu".to_string(),
            ),
            compact_label: Some(StatusMessage::CompactPackageStep {
                label: "KB5046617".to_string(),
                index: 1,
                total: 2,
            }),
            fraction: Some(0.44),
            downloaded_bytes: Some(308_000_000),
            total_bytes: Some(700_000_000),
            speed_mb_s: Some(38.4),
            speed_mbps: Some(322.1),
            eta_seconds: Some(11),
            is_paused: false,
            can_pause_cancel: true,
            can_cancel: true,
        };
        let wua_scan_op = OperationProgress::cancellable(
            OperationKind::ScanningUpdates,
            StatusMessage::ScanningWuaOnline,
        );
        let sfc_op = OperationProgress {
            kind: OperationKind::Maintenance,
            message: StatusMessage::MaintRunningSfc,
            fraction: Some(0.63),
            can_cancel: true,
            ..OperationProgress::idle()
        };

        let shots = vec![
            UiAuditShot {
                filename: "01_updates_dark_en.png",
                tab: NavTab::Updates,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Dark,
                language: Language::En,
                pending_reboot: true,
                scroll_to_bottom: false,
                operation: dl_op,
            },
            UiAuditShot {
                filename: "02_updates_light_ru.png",
                tab: NavTab::Updates,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Light,
                language: Language::Ru,
                pending_reboot: true,
                scroll_to_bottom: false,
                operation: wua_scan_op.clone(),
            },
            UiAuditShot {
                filename: "03_iso_dark_en.png",
                tab: NavTab::IsoRecovery,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Dark,
                language: Language::En,
                pending_reboot: false,
                scroll_to_bottom: false,
                operation: wua_scan_op.clone(),
            },
            UiAuditShot {
                filename: "03b_iso_light_ru.png",
                tab: NavTab::IsoRecovery,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Light,
                language: Language::Ru,
                pending_reboot: false,
                scroll_to_bottom: false,
                operation: OperationProgress::idle(),
            },
            UiAuditShot {
                filename: "04_history_dark_ru.png",
                tab: NavTab::History,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Dark,
                language: Language::Ru,
                pending_reboot: false,
                scroll_to_bottom: false,
                operation: OperationProgress::idle(),
            },
            UiAuditShot {
                filename: "04b_updates_idle_dark_en.png",
                tab: NavTab::Updates,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Dark,
                language: Language::En,
                pending_reboot: false,
                scroll_to_bottom: false,
                operation: OperationProgress::idle(),
            },
            UiAuditShot {
                filename: "05_maintenance_dark_ru.png",
                tab: NavTab::Maintenance,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Dark,
                language: Language::Ru,
                pending_reboot: false,
                scroll_to_bottom: false,
                operation: wua_scan_op,
            },
            UiAuditShot {
                filename: "06_maintenance_light_en.png",
                tab: NavTab::Maintenance,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Light,
                language: Language::En,
                pending_reboot: false,
                scroll_to_bottom: false,
                operation: sfc_op,
            },
            UiAuditShot {
                filename: "07_settings_dark_en.png",
                tab: NavTab::Settings,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Dark,
                language: Language::En,
                pending_reboot: false,
                scroll_to_bottom: false,
                operation: OperationProgress::idle(),
            },
            UiAuditShot {
                filename: "08_settings_light_ru.png",
                tab: NavTab::Settings,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Light,
                language: Language::Ru,
                pending_reboot: false,
                scroll_to_bottom: false,
                operation: OperationProgress::idle(),
            },
            UiAuditShot {
                filename: "09_settings_about_dark_en.png",
                tab: NavTab::Settings,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Dark,
                language: Language::En,
                pending_reboot: false,
                scroll_to_bottom: true,
                operation: OperationProgress::idle(),
            },
            UiAuditShot {
                filename: "10_settings_about_light_ru.png",
                tab: NavTab::Settings,
                history_sub_tab: HistorySubTab::Installed,
                theme_mode: ThemeMode::Light,
                language: Language::Ru,
                pending_reboot: false,
                scroll_to_bottom: true,
                operation: OperationProgress::idle(),
            },
        ];

        self.ui_audit = Some(UiAuditState {
            output_dir,
            shots,
            index: 0,
            settle_frames: 0,
            requested: false,
        });
        self.apply_current_audit_shot(ctx);
    }

    fn apply_current_audit_shot(&mut self, ctx: &egui::Context) {
        let Some(audit) = self.ui_audit.as_ref() else {
            return;
        };
        let Some(shot) = audit.shots.get(audit.index) else {
            return;
        };
        self.active_tab = shot.tab;
        self.history_sub_tab = shot.history_sub_tab;
        self.config.theme = shot.theme_mode;
        self.config.language = shot.language;
        self.diagnostics.pending_reboot.cbs_reboot_pending = shot.pending_reboot;
        self.diagnostics.pending_reboot.wu_reboot_required = false;
        self.reboot_banner_dismissed = false;
        self.operation = shot.operation.clone();
        theme::apply_theme(ctx, shot.theme_mode);
        ctx.request_repaint();
    }

    fn step_ui_audit(&mut self, ctx: &egui::Context) {
        let screenshots: Vec<Arc<egui::ColorImage>> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(Arc::clone(image)),
                    _ => None,
                })
                .collect()
        });

        let mut advance_to_next = false;
        let mut request_shot = false;
        let mut close_app = false;

        if let Some(audit) = self.ui_audit.as_mut() {
            if audit.index >= audit.shots.len() {
                close_app = true;
            } else if audit.requested {
                if let Some(img) = screenshots.last() {
                    let shot = &audit.shots[audit.index];
                    let out_path = audit.output_dir.join(shot.filename);
                    let rgba: Vec<u8> = img
                        .pixels
                        .iter()
                        .flat_map(|c| c.to_srgba_unmultiplied())
                        .collect();
                    if let Err(err) = image::save_buffer_with_format(
                        &out_path,
                        &rgba,
                        img.width() as u32,
                        img.height() as u32,
                        image::ColorType::Rgba8,
                        image::ImageFormat::Png,
                    ) {
                        logger::error(&format!(
                            "UI audit failed writing '{}': {err}",
                            out_path.display()
                        ));
                    } else {
                        logger::info(&format!("UI audit captured '{}'.", out_path.display()));
                    }
                    audit.index += 1;
                    audit.settle_frames = 0;
                    audit.requested = false;
                    if audit.index >= audit.shots.len() {
                        close_app = true;
                    } else {
                        advance_to_next = true;
                    }
                } else {
                    ctx.request_repaint();
                }
            } else if audit.settle_frames < 5 {
                audit.settle_frames += 1;
                ctx.request_repaint();
            } else {
                audit.requested = true;
                request_shot = true;
            }
        }

        if advance_to_next {
            self.apply_current_audit_shot(ctx);
        }
        if request_shot {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
            ctx.request_repaint();
        }
        if close_app {
            self.config_dirty = false;
            let _ = self.backend_tx.send(BackendCommand::Shutdown);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for FastWuApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        let ui_audit_active = self.ui_audit.is_some();
        #[cfg(not(debug_assertions))]
        let ui_audit_active = false;
        let live_audit_active = self.live_audit.is_some();

        if !ui_audit_active {
            if !live_audit_active {
                self.process_tray_events(ctx);
            }
            self.process_backend_events();
            self.handle_close_request(ctx);
            if !live_audit_active {
                self.maybe_trigger_background_check(ctx);
            }
        }

        self.render_nav_rail(ctx);
        self.render_header(ctx);
        self.render_pending_reboot_banner(ctx);
        self.render_central_content(ctx);
        self.render_reboot_confirm_modal(ctx);
        self.render_metered_confirm_modal(ctx);
        self.render_uninstall_confirm_modal(ctx);
        self.render_iso_confirm_modal(ctx);
        self.render_auto_reboot_overlay(ctx);

        #[cfg(debug_assertions)]
        if ui_audit_active {
            self.step_ui_audit(ctx);
        }
        if live_audit_active {
            self.step_live_audit(ctx);
        }

        if !ui_audit_active && !live_audit_active {
            self.persist_dirty_config();
        }
    }
}

impl Drop for FastWuApp {
    fn drop(&mut self) {
        let _ = self.backend_tx.send(BackendCommand::Shutdown);
    }
}
