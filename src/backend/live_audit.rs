use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use chrono::Utc;
use serde::Serialize;

use crate::backend::catalog::{self, CatalogDownloadFile};
use crate::backend::downloader::{self, DownloadedPackage};
use crate::backend::installer;
use crate::backend::iso::{self, IsoResolveError, IsoSystemProfile};
use crate::backend::maintenance;
use crate::backend::system::{self, SystemDiagnostics};
use crate::backend::wua::{self, WuaUpdateTarget};
use crate::backend::{
    CatalogEnrichState, DeliveryMethod, InstalledPackage, OsMetadata, UpdateCategory, UpdateItem,
    CREATE_NO_WINDOW,
};
use crate::i18n::{PackageFileRole, StatusMessage};
use crate::logger;

#[derive(Debug, Clone, Serialize)]
pub struct LiveOsSummary {
    pub product_name: String,
    pub edition_id: String,
    pub display_version: String,
    pub current_build: String,
    pub ubr: u32,
    pub arch: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveDiagnosticsSummary {
    pub pending_reboot: bool,
    pub pending_reboot_reasons: Vec<String>,
    pub system_drive_free_bytes: Option<u64>,
    pub cache_drive_free_bytes: Option<u64>,
    pub metered: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveCbsSummary {
    pub installed_kbs_count: usize,
    pub servicing_build: Option<u32>,
    pub servicing_ubr: Option<u32>,
    pub latest_rollup_kb: Option<String>,
    pub latest_rollup_ymd: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveWuaItemSummary {
    pub update_id: String,
    pub revision_number: Option<u32>,
    pub title: String,
    pub kb_ids: Vec<String>,
    pub category: String,
    pub delivery_method: String,
    pub is_hidden: bool,
    pub display_size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveWuaScanReport {
    pub stage1_ms: u128,
    pub stage1_count: usize,
    pub stage2_ms: u128,
    pub stage2_active_count: usize,
    pub stage2_hidden_count: usize,
    pub error: Option<String>,
    pub items: Vec<LiveWuaItemSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveWuaMatchReport {
    pub wua_targets_checked: usize,
    pub matched_readonly: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveCatalogEnrichReport {
    pub kb_id: String,
    pub title: String,
    pub duration_ms: u128,
    pub catalog_id: Option<String>,
    pub total_size_bytes: Option<u64>,
    pub file_count: usize,
    pub filenames: Vec<String>,
    pub checkpoint_main_msu: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LivePreviewReport {
    pub duration_ms: u128,
    pub queries_run: Vec<String>,
    pub raw_candidates: usize,
    pub installed_rollup_kb: Option<String>,
    pub discovered_kbs: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveDismOemReport {
    pub duration_ms: u128,
    pub exit_code: i32,
    pub oem_code_page: u32,
    pub contains_replacement_char: bool,
    pub contains_cyrillic: bool,
    pub sample_lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveIsoDryRunReport {
    pub duration_ms: u128,
    pub ui_language: String,
    pub os_family: String,
    pub arch: String,
    pub status: String,
    pub error_code: Option<String>,
    pub detail: Option<String>,
    pub edition_id: Option<String>,
    pub sku_id: Option<String>,
    pub matched_language: Option<String>,
    pub filename: Option<String>,
    pub redacted_url: Option<String>,
    pub head_content_length_bytes: Option<u64>,
    pub accept_ranges: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveAuditReport {
    pub fastwu_version: String,
    pub timestamp_utc: String,
    pub os_info: LiveOsSummary,
    pub diagnostics: LiveDiagnosticsSummary,
    pub cbs_installed_state: LiveCbsSummary,
    pub wua_scan: LiveWuaScanReport,
    pub wua_readonly_match_check: LiveWuaMatchReport,
    pub catalog_enrichment: Vec<LiveCatalogEnrichReport>,
    pub preview_discovery: LivePreviewReport,
    pub dism_oem_decoding: LiveDismOemReport,
    pub installed_packages_count: usize,
    pub iso_fido_dry_run: LiveIsoDryRunReport,
    pub screenshots_captured: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LiveAuditPayload {
    pub os_info: OsMetadata,
    pub diagnostics: SystemDiagnostics,
    pub iso_profile: IsoSystemProfile,
    pub wu_pause_expiry: Option<String>,
    pub updates: Vec<UpdateItem>,
    pub installed_packages: Vec<InstalledPackage>,
    pub iso_blocked_code: Option<String>,
    pub report: LiveAuditReport,
}

fn format_category(cat: UpdateCategory) -> &'static str {
    match cat {
        UpdateCategory::Security => "Security",
        UpdateCategory::Cumulative => "Cumulative",
        UpdateCategory::Preview => "Preview",
        UpdateCategory::Driver => "Driver",
        UpdateCategory::Defender => "Defender",
        UpdateCategory::Other => "Other",
    }
}

fn summarize_wua_item(item: &UpdateItem) -> LiveWuaItemSummary {
    LiveWuaItemSummary {
        update_id: item.update_id.clone(),
        revision_number: item.revision_number,
        title: item.title.clone(),
        kb_ids: item.kb_ids.clone(),
        category: format_category(item.category).to_string(),
        delivery_method: match item.delivery_method {
            DeliveryMethod::CatalogDism => "CatalogDism".to_string(),
            DeliveryMethod::Wua => "Wua".to_string(),
        },
        is_hidden: item.is_hidden,
        display_size_bytes: item.display_size_bytes(),
    }
}

/// Executes non-destructive, strictly read-only end-to-end checks on the live host OS.
pub async fn run_live_audit_checks<F>(
    cache_dir: &Path,
    proxy_url: &str,
    mut on_step: F,
) -> LiveAuditPayload
where
    F: FnMut(StatusMessage) + Send,
{
    let total_steps = 5usize;
    logger::info("Starting non-destructive --live-audit verification pass...");

    on_step(StatusMessage::LiveAuditProgress {
        step: 1,
        total: total_steps,
        label_en: "Collecting OS, CBS, and disk diagnostics...".to_string(),
        label_ru: "Сбор сведений об ОС, CBS и состоянии дисков...".to_string(),
    });

    let cache_c = cache_dir.to_path_buf();
    let (os_info, diagnostics, iso_profile, wu_pause_expiry, cbs_state) =
        tokio::task::spawn_blocking(move || {
            let (os_i, diag) = system::collect_system_diagnostics(&cache_c);
            let iso_p = iso::detect_iso_system_profile(&os_i);
            let pause = maintenance::read_wu_pause_expiry();
            let cbs = system::read_installed_cbs_state();
            (os_i, diag, iso_p, pause, cbs)
        })
        .await
        .unwrap_or_else(|_| {
            let os_i = OsMetadata::placeholder();
            let iso_p = iso::detect_iso_system_profile(&os_i);
            (
                os_i,
                SystemDiagnostics::default(),
                iso_p,
                None,
                system::InstalledUpdateState::default(),
            )
        });

    on_step(StatusMessage::LiveAuditProgress {
        step: 2,
        total: total_steps,
        label_en: "Running WUA scan + async Catalog size/Checkpoint enrichment...".to_string(),
        label_ru: "Проверка WUA и асинхронное уточнение размеров каталога...".to_string(),
    });

    let t_s1 = Instant::now();
    let s1_res = tokio::task::spawn_blocking(|| wua::scan_updates_with_options(false, true, None))
        .await
        .ok();
    let stage1_ms = t_s1.elapsed().as_millis();
    let stage1_count = match &s1_res {
        Some(Ok(list)) => list.len(),
        _ => 0,
    };

    let t_s2 = Instant::now();
    let s2_res = tokio::task::spawn_blocking(|| wua::scan_updates_with_options(true, true, None))
        .await
        .ok();
    let stage2_ms = t_s2.elapsed().as_millis();

    let mut wua_error = None;
    let mut updates = match s2_res {
        Some(Ok(list)) => list,
        Some(Err(wua::WuaScanError::Failed(err))) => {
            wua_error = Some(err);
            match s1_res {
                Some(Ok(list)) => list,
                _ => Vec::new(),
            }
        }
        Some(Err(wua::WuaScanError::Cancelled)) => Vec::new(),
        None => {
            wua_error = Some("WUA scan task panicked".to_string());
            Vec::new()
        }
    };

    let stage2_hidden_count = updates.iter().filter(|u| u.is_hidden).count();
    let stage2_active_count = updates.len().saturating_sub(stage2_hidden_count);

    // Read-only WUA matching dry-run for WUA-delivered updates.
    let wua_targets: Vec<WuaUpdateTarget> = updates
        .iter()
        .filter(|u| !u.is_hidden && u.delivery_method == DeliveryMethod::Wua)
        .map(WuaUpdateTarget::from_item)
        .collect();
    let wua_readonly_match_check = if wua_targets.is_empty() {
        LiveWuaMatchReport {
            wua_targets_checked: 0,
            matched_readonly: 0,
            error: None,
        }
    } else {
        match tokio::task::spawn_blocking(move || wua::verify_wua_targets_readonly(&wua_targets))
            .await
        {
            Ok(Ok((matched, total))) => LiveWuaMatchReport {
                wua_targets_checked: total,
                matched_readonly: matched,
                error: None,
            },
            Ok(Err(err)) => LiveWuaMatchReport {
                wua_targets_checked: 0,
                matched_readonly: 0,
                error: Some(err),
            },
            Err(err) => LiveWuaMatchReport {
                wua_targets_checked: 0,
                matched_readonly: 0,
                error: Some(format!("Task error: {err}")),
            },
        }
    };

    // Enrich visible Catalog + DISM updates and verify Checkpoint main-KB selection.
    let probe_client = downloader::build_download_client(proxy_url).ok();
    let mut catalog_enrichment = Vec::new();
    for item in &mut updates {
        if item.is_hidden || item.delivery_method != DeliveryMethod::CatalogDism {
            continue;
        }
        let Some(kb) = item.kb_ids.first().cloned() else {
            continue;
        };
        let t_enr = Instant::now();
        match catalog::resolve_kb_for_update(&kb, &os_info, proxy_url).await {
            Ok(Some(mut bundle)) => {
                catalog::sort_checkpoint_files(&mut bundle.files, &kb);
                let mut probed_sum = 0u64;
                if let Some(pc) = &probe_client {
                    for f in &mut bundle.files {
                        if let Ok(meta) = downloader::probe_remote_file(pc, &f.url).await {
                            f.size_bytes = meta.content_length;
                            if let Some(sz) = meta.content_length {
                                probed_sum = probed_sum.saturating_add(sz);
                            }
                        }
                    }
                }
                let total_sz = if probed_sum > 0 {
                    Some(probed_sum)
                } else {
                    (bundle.entry.size_bytes > 0).then_some(bundle.entry.size_bytes)
                };
                let filenames: Vec<String> =
                    bundle.files.iter().map(|f| f.filename.clone()).collect();
                let checkpoint_main_msu = verify_checkpoint_selection(&kb, &bundle.files, &item.update_id);

                item.catalog_id = Some(bundle.entry.catalog_id.clone());
                item.catalog_files = bundle.files.clone();
                if total_sz.is_some() {
                    item.catalog_size_bytes = total_sz;
                }
                item.catalog_enrich_state = CatalogEnrichState::Resolved;

                catalog_enrichment.push(LiveCatalogEnrichReport {
                    kb_id: kb,
                    title: item.title.clone(),
                    duration_ms: t_enr.elapsed().as_millis(),
                    catalog_id: Some(bundle.entry.catalog_id),
                    total_size_bytes: total_sz,
                    file_count: filenames.len(),
                    filenames,
                    checkpoint_main_msu,
                    error: None,
                });
            }
            Ok(None) => {
                item.catalog_enrich_state = CatalogEnrichState::Unavailable;
                catalog_enrichment.push(LiveCatalogEnrichReport {
                    kb_id: kb,
                    title: item.title.clone(),
                    duration_ms: t_enr.elapsed().as_millis(),
                    catalog_id: None,
                    total_size_bytes: item.display_size_bytes(),
                    file_count: 0,
                    filenames: Vec::new(),
                    checkpoint_main_msu: None,
                    error: Some("No matching Catalog entry".to_string()),
                });
            }
            Err(err) => {
                item.catalog_enrich_state = CatalogEnrichState::Unavailable;
                catalog_enrichment.push(LiveCatalogEnrichReport {
                    kb_id: kb,
                    title: item.title.clone(),
                    duration_ms: t_enr.elapsed().as_millis(),
                    catalog_id: None,
                    total_size_bytes: item.display_size_bytes(),
                    file_count: 0,
                    filenames: Vec::new(),
                    checkpoint_main_msu: None,
                    error: Some(err),
                });
            }
        }
    }

    on_step(StatusMessage::LiveAuditProgress {
        step: 3,
        total: total_steps,
        label_en: "Checking automatic Preview update discovery in Catalog...".to_string(),
        label_ru: "Проверка автоматического поиска обновлений Preview в каталоге...".to_string(),
    });

    let existing_kbs: HashSet<String> = updates
        .iter()
        .flat_map(|u| u.kb_ids.iter().map(|k| wua::normalize_kb_id(k)))
        .collect();
    let t_prev = Instant::now();
    let preview_discovery = match catalog::discover_preview_updates(&os_info, &existing_kbs, proxy_url).await {
        Ok(outcome) => {
            let discovered_kbs: Vec<String> = outcome
                .items
                .iter()
                .flat_map(|i| i.kb_ids.iter().cloned())
                .collect();
            for item in outcome.items {
                if !updates.iter().any(|u| {
                    u.kb_ids
                        .iter()
                        .any(|k| item.kb_ids.iter().any(|ik| k.eq_ignore_ascii_case(ik)))
                }) {
                    updates.push(item);
                }
            }
            LivePreviewReport {
                duration_ms: t_prev.elapsed().as_millis(),
                queries_run: outcome.queries_run,
                raw_candidates: outcome.raw_candidates,
                installed_rollup_kb: outcome.installed_rollup_kb,
                discovered_kbs,
                error: None,
            }
        }
        Err(err) => LivePreviewReport {
            duration_ms: t_prev.elapsed().as_millis(),
            queries_run: catalog::build_preview_search_queries(&os_info),
            raw_candidates: 0,
            installed_rollup_kb: cbs_state.latest_rollup_kb.clone(),
            discovered_kbs: Vec::new(),
            error: Some(err),
        },
    };

    on_step(StatusMessage::LiveAuditProgress {
        step: 4,
        total: total_steps,
        label_en: "Testing read-only DISM OEM codepage decoding...".to_string(),
        label_ru: "Проверка декодирования OEM-кодировки DISM (только чтение)...".to_string(),
    });

    let (dism_oem_decoding, installed_packages) = tokio::task::spawn_blocking(|| {
        let t_dism = Instant::now();
        let out = Command::new("dism.exe")
            .args(["/Online", "/Get-Packages"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        let dism_rep = match out {
            Ok(o) => {
                let mut decoded = system::decode_oem_bytes(&o.stdout);
                if decoded.trim().is_empty() {
                    decoded = system::decode_oem_bytes(&o.stderr);
                }
                let contains_replacement_char = decoded.contains('\u{FFFD}');
                let contains_cyrillic = decoded
                    .chars()
                    .any(|c| ('\u{0400}'..='\u{04FF}').contains(&c));
                let sample_lines: Vec<String> = decoded
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .take(10)
                    .map(str::to_string)
                    .collect();
                LiveDismOemReport {
                    duration_ms: t_dism.elapsed().as_millis(),
                    exit_code: o.status.code().unwrap_or(-1),
                    oem_code_page: system::get_oem_codepage(),
                    contains_replacement_char,
                    contains_cyrillic,
                    sample_lines,
                }
            }
            Err(err) => LiveDismOemReport {
                duration_ms: t_dism.elapsed().as_millis(),
                exit_code: -1,
                oem_code_page: system::get_oem_codepage(),
                contains_replacement_char: false,
                contains_cyrillic: false,
                sample_lines: vec![format!("Failed spawning dism.exe: {err}")],
            },
        };

        let pkgs = installer::list_installed_packages().unwrap_or_default();
        (dism_rep, pkgs)
    })
    .await
    .unwrap_or_else(|_| {
        (
            LiveDismOemReport {
                duration_ms: 0,
                exit_code: -1,
                oem_code_page: system::get_oem_codepage(),
                contains_replacement_char: false,
                contains_cyrillic: false,
                sample_lines: Vec::new(),
            },
            Vec::new(),
        )
    });

    on_step(StatusMessage::LiveAuditProgress {
        step: 5,
        total: total_steps,
        label_en: "Running Fido official ISO link dry-run (no download)...".to_string(),
        label_ru: "Пробное получение ссылки официального ISO (без скачивания)...".to_string(),
    });

    let t_iso = Instant::now();
    let mut iso_blocked_code = None;
    let iso_fido_dry_run = match iso::resolve_official_iso_download_url(
        &os_info,
        &iso_profile.ui_language,
        proxy_url,
    )
    .await
    {
        Ok(link) => {
            let head_meta = if let Some(pc) = &probe_client {
                downloader::probe_remote_file(pc, &link.url).await.ok()
            } else {
                None
            };
            let redacted = link
                .url
                .split('?')
                .next()
                .unwrap_or(&link.url)
                .to_string();
            LiveIsoDryRunReport {
                duration_ms: t_iso.elapsed().as_millis(),
                ui_language: iso_profile.ui_language.clone(),
                os_family: iso_profile.os_family.clone(),
                arch: iso_profile.arch.clone(),
                status: "resolved".to_string(),
                error_code: None,
                detail: None,
                edition_id: Some(link.edition_id),
                sku_id: Some(link.sku_id),
                matched_language: Some(link.matched_language),
                filename: Some(link.filename),
                redacted_url: Some(redacted),
                head_content_length_bytes: head_meta.as_ref().and_then(|m| m.content_length),
                accept_ranges: head_meta.map(|m| m.accept_ranges),
            }
        }
        Err(IsoResolveError::SessionBlocked { code }) => {
            iso_blocked_code = Some(code.clone());
            LiveIsoDryRunReport {
                duration_ms: t_iso.elapsed().as_millis(),
                ui_language: iso_profile.ui_language.clone(),
                os_family: iso_profile.os_family.clone(),
                arch: iso_profile.arch.clone(),
                status: "blocked_by_sentinel".to_string(),
                error_code: Some(code),
                detail: Some("Microsoft blocked automated session; browser fallback active.".to_string()),
                edition_id: None,
                sku_id: None,
                matched_language: None,
                filename: None,
                redacted_url: None,
                head_content_length_bytes: None,
                accept_ranges: None,
            }
        }
        Err(IsoResolveError::Failed(detail)) => LiveIsoDryRunReport {
            duration_ms: t_iso.elapsed().as_millis(),
            ui_language: iso_profile.ui_language.clone(),
            os_family: iso_profile.os_family.clone(),
            arch: iso_profile.arch.clone(),
            status: "failed".to_string(),
            error_code: None,
            detail: Some(detail),
            edition_id: None,
            sku_id: None,
            matched_language: None,
            filename: None,
            redacted_url: None,
            head_content_length_bytes: None,
            accept_ranges: None,
        },
    };

    let wua_items_summary: Vec<LiveWuaItemSummary> =
        updates.iter().map(summarize_wua_item).collect();

    let report = LiveAuditReport {
        fastwu_version: env!("CARGO_PKG_VERSION").to_string(),
        timestamp_utc: Utc::now().to_rfc3339(),
        os_info: LiveOsSummary {
            product_name: os_info.product_name.clone(),
            edition_id: os_info.edition_id.clone(),
            display_version: os_info.display_version.clone(),
            current_build: os_info.current_build.clone(),
            ubr: os_info.ubr,
            arch: os_info.arch.clone(),
        },
        diagnostics: LiveDiagnosticsSummary {
            pending_reboot: diagnostics.pending_reboot.any(),
            pending_reboot_reasons: diagnostics
                .pending_reboot
                .reasons()
                .into_iter()
                .map(str::to_string)
                .collect(),
            system_drive_free_bytes: diagnostics.system_drive_free_bytes,
            cache_drive_free_bytes: diagnostics.cache_drive_free_bytes,
            metered: format!("{:?}", diagnostics.metered),
        },
        cbs_installed_state: LiveCbsSummary {
            installed_kbs_count: cbs_state.installed_kbs.len(),
            servicing_build: cbs_state.servicing_build,
            servicing_ubr: cbs_state.servicing_ubr,
            latest_rollup_kb: cbs_state.latest_rollup_kb,
            latest_rollup_ymd: cbs_state
                .latest_rollup_ymd
                .map(|(y, m, d)| format!("{y:04}-{m:02}-{d:02}")),
        },
        wua_scan: LiveWuaScanReport {
            stage1_ms,
            stage1_count,
            stage2_ms,
            stage2_active_count,
            stage2_hidden_count,
            error: wua_error,
            items: wua_items_summary,
        },
        wua_readonly_match_check,
        catalog_enrichment,
        preview_discovery,
        dism_oem_decoding,
        installed_packages_count: installed_packages.len(),
        iso_fido_dry_run,
        screenshots_captured: Vec::new(),
    };

    logger::info(&format!(
        "Live audit checks finished (WUA={}, enriched={}, preview_new={}, dism_cp={}, dism_repl_char={}).",
        updates.len(),
        report.catalog_enrichment.len(),
        report.preview_discovery.discovered_kbs.len(),
        report.dism_oem_decoding.oem_code_page,
        report.dism_oem_decoding.contains_replacement_char
    ));

    LiveAuditPayload {
        os_info,
        diagnostics,
        iso_profile,
        wu_pause_expiry,
        updates,
        installed_packages,
        iso_blocked_code,
        report,
    }
}

fn verify_checkpoint_selection(
    kb: &str,
    files: &[CatalogDownloadFile],
    update_id: &str,
) -> Option<String> {
    if files.len() <= 1 {
        return None;
    }
    let total = files.len();
    let pkgs: Vec<DownloadedPackage> = files
        .iter()
        .enumerate()
        .map(|(idx, f)| DownloadedPackage {
            path: std::path::PathBuf::from(&f.filename),
            update_headline: kb.to_string(),
            kb_tag: kb.to_string(),
            file_index: idx + 1,
            file_total: total,
            file_role: if idx + 1 == total {
                PackageFileRole::MainUpdate
            } else {
                PackageFileRole::CheckpointPrerequisite
            },
            raw_filename: f.filename.clone(),
            bundle_id: Some(update_id.to_string()),
        })
        .collect();
    installer::select_checkpoint_main_msu(&pkgs, kb).map(|p| p.raw_filename.clone())
}
