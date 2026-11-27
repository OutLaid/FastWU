use eframe::egui::{self, RichText};

use crate::app::{FastWuApp, NavTab, StatusBanner};
use crate::backend::{
    wua, BackendCommand, CatalogEnrichState, DeliveryMethod, UpdateCategory, UpdateItem,
};
use crate::i18n::{self, StatusMessage};
use crate::logger;
use crate::ui::{self, theme};

pub fn show(ui: &mut egui::Ui, app: &mut FastWuApp) {
    let ctx = ui.ctx().clone();
    let p = theme::palette(&ctx);
    let lang = app.config.language;
    let s = i18n::tr(lang);
    let is_busy = app.operation.is_busy();

    theme::section_header(ui, s.updates_title, Some(s.updates_subtitle));

    let visible_indices: Vec<usize> = app
        .updates
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            wua::is_visible_for_settings(
                item,
                app.config.include_defender,
                app.config.include_drivers,
                app.config.include_optional_preview,
            )
        })
        .map(|(idx, _)| idx)
        .collect();

    let selected_count = visible_indices
        .iter()
        .filter(|&&idx| app.updates[idx].selected)
        .count();

    // Primary Action Toolbar Card
    theme::full_width_card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if theme::add_primary_button(ui, !is_busy, s.btn_check_updates).clicked() {
                app.clear_tab_banner(NavTab::Updates);
                let _ = app.backend_tx.send(BackendCommand::ScanUpdates {
                    include_drivers: app.config.include_drivers,
                    include_optional_preview: app.config.include_optional_preview,
                    os_info: app.os_info.clone(),
                    proxy_url: app.config.proxy_url.clone(),
                });
            }

            let action_base = if app.download_only {
                s.btn_download_only_action
            } else {
                s.btn_download_install_selected
            };
            let action_label = format!("{action_base} ({selected_count})");
            let mut install_resp =
                theme::add_secondary_button(ui, !is_busy && selected_count > 0, &action_label);
            if selected_count == 0 {
                install_resp = install_resp.on_disabled_hover_text(s.tooltip_select_updates_first);
            }
            if install_resp.clicked() {
                let selected_items: Vec<UpdateItem> = visible_indices
                    .iter()
                    .map(|&idx| app.updates[idx].clone())
                    .filter(|u| u.selected)
                    .collect();
                start_updates_action(app, selected_items);
            }

            if theme::add_secondary_button(ui, !is_busy, s.btn_install_local).clicked() {
                if let Some(files) = rfd::FileDialog::new()
                    .add_filter(s.filter_wu_packages, &["msu", "cab"])
                    .pick_files()
                {
                    if !files.is_empty() {
                        app.clear_tab_banner(NavTab::Updates);
                        let _ = app.backend_tx.send(BackendCommand::InstallLocalPackages {
                            paths: files,
                            cache_dir: app.config.effective_cache_dir(&app.data_dir),
                            create_restore_point: app.config.create_restore_point,
                        });
                    }
                }
            }

            if !is_busy {
                if let Some(dir) = app.last_download_dir.clone() {
                    if ui.add(theme::secondary_button(&ctx, s.btn_open_folder)).clicked() {
                        if let Err(err) = open::that_detached(&dir) {
                            logger::warn(&format!(
                                "Failed to open download folder '{}': {err}",
                                dir.display()
                            ));
                        }
                    }
                }
            }
        });

        ui.add_space(theme::SPACE_SM);
        ui.checkbox(&mut app.download_only, s.chk_download_only);

        if !app.config.include_optional_preview {
            let hidden_preview_count = app
                .updates
                .iter()
                .filter(|u| !u.is_hidden && u.category == UpdateCategory::Preview)
                .count();
            ui.add_space(theme::SPACE_XS);
            ui.horizontal_wrapped(|ui| {
                let hint_text = if hidden_preview_count > 0 {
                    format!("{} ({hidden_preview_count})", s.preview_excluded_found_prefix)
                } else {
                    s.preview_excluded_hint.to_string()
                };
                ui.label(
                    RichText::new(hint_text)
                        .size(theme::FONT_CAPTION)
                        .color(p.text_secondary),
                );
                if ui
                    .add(theme::secondary_button(&ctx, s.btn_include_preview))
                    .clicked()
                {
                    app.config.include_optional_preview = true;
                    app.config_dirty = true;
                    if !is_busy && hidden_preview_count == 0 {
                        app.clear_tab_banner(NavTab::Updates);
                        let _ = app.backend_tx.send(BackendCommand::ScanUpdates {
                            include_drivers: app.config.include_drivers,
                            include_optional_preview: true,
                            os_info: app.os_info.clone(),
                            proxy_url: app.config.proxy_url.clone(),
                        });
                    } else {
                        app.trigger_catalog_enrichment_for_visible();
                    }
                }
            });
        }
    });

    ui.add_space(theme::SPACE_MD);

    // Manual KB Catalog Search Card
    theme::full_width_card(ui, |ui| {
        ui.label(theme::bold_text(
            s.kb_search_title,
            theme::FONT_SUBTITLE,
            p.text_primary,
        ));
        ui.add_space(theme::SPACE_SM);

        let mut btn_clicked = false;
        let mut enter_submitted = false;
        theme::single_line_sides(
            ui,
            |ui| {
                let edit_w = ui.available_width().clamp(160.0, 420.0);
                let edit = egui::TextEdit::singleline(&mut app.kb_search_query)
                    .hint_text(s.kb_search_hint)
                    .desired_width(edit_w);
                let edit_resp = ui.add(edit);
                if edit_resp.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !is_busy
                {
                    enter_submitted = true;
                }
            },
            |ui| {
                if theme::add_secondary_button(ui, !is_busy, s.btn_search_catalog).clicked() {
                    btn_clicked = true;
                }
            },
        );
        if btn_clicked || enter_submitted {
            app.clear_tab_banner(NavTab::Updates);
            let _ = app.backend_tx.send(BackendCommand::ManualKbSearch {
                kb_query: app.kb_search_query.clone(),
                os_info: app.os_info.clone(),
                proxy_url: app.config.proxy_url.clone(),
            });
        }
    });

    ui.add_space(theme::SPACE_MD);

    // Expanded Operation / Download Telemetry Card (only when detailed download/install telemetry is active)
    if app.should_show_expanded_operation_card(NavTab::Updates) {
        ui::render_active_operation_card(ui, app);
        ui.add_space(theme::SPACE_MD);
    }

    // Optional Status / Error Decoder Banner
    ui::render_status_banner(ui, app);

    // WUA Fallback Offer Card for KBs absent from Microsoft Update Catalog
    if !app.catalog_fallback_items.is_empty() {
        theme::full_width_subtle_card(ui, |ui| {
            ui.label(theme::bold_text(
                s.catalog_fallback_title,
                theme::FONT_BODY,
                p.warning_fg,
            ));
            ui.add_space(theme::SPACE_XS);
            ui.label(
                RichText::new(s.catalog_fallback_desc)
                    .size(theme::FONT_CAPTION)
                    .color(p.text_secondary),
            );
            ui.add_space(theme::SPACE_XS);
            for item in &app.catalog_fallback_items {
                ui.label(
                    RichText::new(format!("• {}", item.title))
                        .size(theme::FONT_CAPTION)
                        .color(p.text_primary),
                );
            }
            ui.add_space(theme::SPACE_SM);
            ui.horizontal_wrapped(|ui| {
                if theme::add_primary_button(ui, !is_busy, s.btn_install_via_wua).clicked() {
                    let targets: Vec<wua::WuaUpdateTarget> = app
                        .catalog_fallback_items
                        .iter()
                        .map(wua::WuaUpdateTarget::from_item)
                        .collect();
                    app.catalog_fallback_items.clear();
                    let _ = app.backend_tx.send(BackendCommand::InstallWuaUpdates {
                        targets,
                        cache_dir: app.config.effective_cache_dir(&app.data_dir),
                    });
                }
                if ui
                    .add(theme::secondary_button(&ctx, s.btn_cancel))
                    .clicked()
                {
                    app.catalog_fallback_items.clear();
                }
            });
        });
        ui.add_space(theme::SPACE_MD);
    }

    // Updates List or Empty State
    if visible_indices.is_empty() {
        theme::full_width_card(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(theme::SPACE_LG);
                ui.label(theme::bold_text(
                    s.updates_empty_title,
                    theme::FONT_SUBTITLE,
                    p.text_primary,
                ));
                ui.add_space(theme::SPACE_XS);
                ui.label(
                    RichText::new(s.updates_empty_desc)
                        .size(theme::FONT_BODY)
                        .color(p.text_secondary),
                );
                ui.add_space(theme::SPACE_LG);
            });
        });
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::bold_text(
                &format!("{} ({})", s.updates_found_header, visible_indices.len()),
                theme::FONT_SUBTITLE,
                p.text_primary,
            ));
            ui.add_space(theme::SPACE_MD);
            if ui
                .add(theme::secondary_button(&ctx, s.btn_select_all))
                .clicked()
            {
                for &idx in &visible_indices {
                    app.updates[idx].selected = true;
                }
            }
            if ui
                .add(theme::secondary_button(&ctx, s.btn_deselect_all))
                .clicked()
            {
                for &idx in &visible_indices {
                    app.updates[idx].selected = false;
                }
            }
        });
        ui.add_space(theme::SPACE_SM);

        let mut hide_update_id: Option<String> = None;
        let mut single_action_idx: Option<usize> = None;

        for idx in visible_indices {
            let item = &mut app.updates[idx];
            let update_id_for_card = item.update_id.clone();
            let support_url = item.support_link();
            let is_manual_catalog = item.is_manual_catalog_only();
            let is_catalog_sourced = item.is_catalog_sourced();
            let is_preview_catalog = item.update_id.starts_with("preview-catalog:");
            let card_dl_blocked =
                app.download_only && item.delivery_method == DeliveryMethod::Wua;
            let card_enabled = !is_busy && !card_dl_blocked;
            let card_action_label = if app.download_only {
                s.btn_card_download
            } else {
                s.btn_card_download_install
            };
            let cat_label = match item.category {
                UpdateCategory::Security => s.cat_security,
                UpdateCategory::Cumulative => s.cat_cumulative,
                UpdateCategory::Preview => s.cat_preview,
                UpdateCategory::Driver => s.cat_driver,
                UpdateCategory::Defender => s.cat_defender,
                UpdateCategory::Other => s.cat_other,
            };
            let method_label = match item.delivery_method {
                DeliveryMethod::CatalogDism => s.method_catalog_dism,
                DeliveryMethod::Wua => s.method_wua,
            };
            let size_label = match item.display_size_bytes() {
                Some(bytes) => ui::format_bytes(bytes, s.size_unknown, lang),
                None => match item.delivery_method {
                    DeliveryMethod::CatalogDism => match item.catalog_enrich_state {
                        CatalogEnrichState::Checking | CatalogEnrichState::Idle => {
                            s.size_checking.to_string()
                        }
                        CatalogEnrichState::Resolved | CatalogEnrichState::Unavailable => {
                            s.size_via_catalog.to_string()
                        }
                    },
                    DeliveryMethod::Wua => s.size_unknown.to_string(),
                },
            };
            let file_count = item.catalog_files.len();

            theme::full_width_subtle_card(ui, |ui| {
                theme::multiline_action_row(
                    ui,
                    |ui| {
                        ui.horizontal_top(|ui| {
                            ui.checkbox(&mut item.selected, "");
                            ui.vertical(|ui| {
                                ui.add(
                                    egui::Label::new(theme::bold_text(
                                        &item.title,
                                        theme::FONT_BODY,
                                        p.text_primary,
                                    ))
                                    .wrap(),
                                );
                                ui.add_space(2.0);
                                ui.horizontal_wrapped(|ui| {
                                    theme::pill_badge(ui, cat_label, p.info_bg, p.info_fg);
                                    theme::pill_badge(
                                        ui,
                                        method_label,
                                        p.bg_control,
                                        p.text_secondary,
                                    );
                                    theme::pill_badge(
                                        ui,
                                        &size_label,
                                        p.bg_control,
                                        p.text_secondary,
                                    );

                                    if is_manual_catalog {
                                        theme::pill_badge(
                                            ui,
                                            s.manual_catalog_badge,
                                            p.success_bg,
                                            p.success_fg,
                                        );
                                    } else if is_preview_catalog {
                                        theme::pill_badge(
                                            ui,
                                            s.catalog_preview_badge,
                                            p.success_bg,
                                            p.success_fg,
                                        );
                                    }
                                    if file_count > 1 {
                                        theme::pill_badge(
                                            ui,
                                            &format!(
                                                "{}: {file_count} {}",
                                                s.checkpoint_files_prefix,
                                                s.checkpoint_files_suffix
                                            ),
                                            p.info_bg,
                                            p.info_fg,
                                        );
                                    }
                                    if !item.kb_ids.is_empty() {
                                        ui.label(
                                            RichText::new(item.kb_ids.join(", "))
                                                .size(theme::FONT_CAPTION)
                                                .color(p.text_secondary),
                                        );
                                    }
                                });
                            });
                        });
                    },
                    |ui| {
                        let mut card_resp =
                            theme::add_primary_button(ui, card_enabled, card_action_label);
                        if card_dl_blocked {
                            card_resp =
                                card_resp.on_disabled_hover_text(s.tooltip_download_only_catalog);
                        }
                        if card_resp.clicked() {
                            single_action_idx = Some(idx);
                        }
                        if !is_catalog_sourced
                            && theme::add_secondary_button(ui, !is_busy, s.btn_hide_update)
                                .clicked()
                        {
                            hide_update_id = Some(update_id_for_card);
                        }
                        if let Some(url) = support_url {
                            if ui
                                .add(theme::secondary_button(&ctx, s.btn_kb_info))
                                .clicked()
                            {
                                if let Err(err) = open::that_detached(&url) {
                                    logger::warn(&format!("Failed to open KB link '{url}': {err}"));
                                }
                            }
                        }
                    },
                );
            });
            ui.add_space(theme::SPACE_SM);
        }

        if let Some(target_idx) = single_action_idx {
            let item = app.updates[target_idx].clone();
            start_updates_action(app, vec![item]);
        } else if let Some(update_id) = hide_update_id {
            let _ = app.backend_tx.send(BackendCommand::SetUpdateHidden {
                update_id,
                hide: true,
            });
        }
    }
}

fn start_updates_action(app: &mut FastWuApp, items: Vec<UpdateItem>) {
    let mut catalog_items = Vec::new();
    let mut wua_targets = Vec::new();

    for item in items {
        match item.delivery_method {
            DeliveryMethod::CatalogDism => catalog_items.push(item),
            DeliveryMethod::Wua => wua_targets.push(wua::WuaUpdateTarget::from_item(&item)),
        }
    }

    app.clear_tab_banner(NavTab::Updates);
    app.catalog_fallback_items.clear();
    app.last_download_dir = None;

    if app.download_only {
        if catalog_items.is_empty() {
            app.status_banner = Some(StatusBanner::info_for(
                Some(NavTab::Updates),
                StatusMessage::DownloadOnlyCatalogOnly,
            ));
            return;
        }
        let cfg = app.download_job_config(true, false);
        let _ = app.backend_tx.send(BackendCommand::StartCatalogDownload {
            items: catalog_items,
            os_info: app.os_info.clone(),
            config: cfg,
            create_restore_point: app.config.create_restore_point,
            auto_delete_cache: app.config.auto_delete_cache_after_install,
        });
        return;
    }

    if !wua_targets.is_empty() {
        let _ = app.backend_tx.send(BackendCommand::InstallWuaUpdates {
            targets: wua_targets,
            cache_dir: app.config.effective_cache_dir(&app.data_dir),
        });
    }

    if !catalog_items.is_empty() {
        let cfg = app.download_job_config(false, false);
        let _ = app.backend_tx.send(BackendCommand::StartCatalogDownload {
            items: catalog_items,
            os_info: app.os_info.clone(),
            config: cfg,
            create_restore_point: app.config.create_restore_point,
            auto_delete_cache: app.config.auto_delete_cache_after_install,
        });
    }
}
