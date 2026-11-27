use eframe::egui::{self, RichText};

use crate::app::{FastWuApp, NavTab};
use crate::backend::system::{self, MeteredStatus};
use crate::backend::{updater, BackendCommand};
use crate::config::{CheckInterval, DownloadEngine, Language, ThemeMode, MAX_THREADS, MIN_THREADS};
use crate::i18n;
use crate::ui::{self, theme};

pub fn show(ui: &mut egui::Ui, app: &mut FastWuApp) {
    let ctx = ui.ctx().clone();
    let p = theme::palette(&ctx);
    let lang = app.config.language;
    let s = i18n::tr(lang);

    theme::section_header(ui, s.settings_title, Some(s.settings_subtitle));
    ui::render_status_banner(ui, app);

    // Appearance & Language
    theme::full_width_card(ui, |ui| {
        ui.label(theme::bold_text(
            s.settings_appearance_title,
            theme::FONT_SUBTITLE,
            p.text_primary,
        ));
        ui.add_space(theme::SPACE_SM);

        egui::Grid::new("settings_appearance_grid")
            .num_columns(2)
            .spacing([theme::SPACE_LG, theme::SPACE_SM])
            .show(ui, |ui| {
                ui.label(s.settings_theme_label);
                let prev_theme = app.config.theme;
                let theme_label = match app.config.theme {
                    ThemeMode::System => s.theme_system,
                    ThemeMode::Light => s.theme_light,
                    ThemeMode::Dark => s.theme_dark,
                };
                egui::ComboBox::from_id_salt("theme_mode_combo")
                    .selected_text(theme_label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut app.config.theme, ThemeMode::System, s.theme_system);
                        ui.selectable_value(&mut app.config.theme, ThemeMode::Light, s.theme_light);
                        ui.selectable_value(&mut app.config.theme, ThemeMode::Dark, s.theme_dark);
                    });
                if app.config.theme != prev_theme {
                    theme::apply_theme(&ctx, app.config.theme);
                    app.config_dirty = true;
                }
                ui.end_row();

                ui.label(s.settings_language_label);
                let prev_lang = app.config.language;
                let lang_label = match app.config.language {
                    Language::En => "English",
                    Language::Ru => "Русский",
                };
                egui::ComboBox::from_id_salt("language_combo")
                    .selected_text(lang_label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut app.config.language, Language::En, "English");
                        ui.selectable_value(&mut app.config.language, Language::Ru, "Русский");
                    });
                if app.config.language != prev_lang {
                    if let Some(tray) = &app.tray {
                        tray.update_labels(app.config.language);
                    }
                    app.config_dirty = true;
                }
                ui.end_row();
            });
    });

    ui.add_space(theme::SPACE_MD);

    // Update Categories
    theme::full_width_card(ui, |ui| {
        ui.label(theme::bold_text(
            s.settings_categories_title,
            theme::FONT_SUBTITLE,
            p.text_primary,
        ));
        ui.add_space(theme::SPACE_SM);

        if theme::setting_toggle_row(
            ui,
            &mut app.config.include_defender,
            s.settings_cat_defender,
            s.toggle_on,
            s.toggle_off,
        )
        .changed()
        {
            app.config_dirty = true;
            if app.config.include_defender {
                app.trigger_catalog_enrichment_for_visible();
            }
        }
        ui.add_space(theme::SPACE_XS);
        if theme::setting_toggle_row(
            ui,
            &mut app.config.include_drivers,
            s.settings_cat_drivers,
            s.toggle_on,
            s.toggle_off,
        )
        .changed()
        {
            app.config_dirty = true;
            if app.config.include_drivers {
                app.trigger_catalog_enrichment_for_visible();
            }
        }
        ui.add_space(theme::SPACE_XS);
        if theme::setting_toggle_row(
            ui,
            &mut app.config.include_optional_preview,
            s.settings_cat_preview,
            s.toggle_on,
            s.toggle_off,
        )
        .changed()
        {
            app.config_dirty = true;
            if app.config.include_optional_preview {
                app.trigger_catalog_enrichment_for_visible();
                app.trigger_preview_discovery_if_enabled();
            }
        }
    });

    ui.add_space(theme::SPACE_MD);

    // Download Engine & Network
    theme::full_width_card(ui, |ui| {
        ui.label(theme::bold_text(
            s.settings_download_title,
            theme::FONT_SUBTITLE,
            p.text_primary,
        ));
        ui.add_space(theme::SPACE_SM);

        egui::Grid::new("settings_download_grid")
            .num_columns(2)
            .spacing([theme::SPACE_LG, theme::SPACE_SM])
            .show(ui, |ui| {
                ui.label(s.settings_engine_label);
                let prev_engine = app.config.download_engine;
                let engine_label = match app.config.download_engine {
                    DownloadEngine::Native => s.engine_native,
                    DownloadEngine::Aria2 => s.engine_aria2,
                };
                egui::ComboBox::from_id_salt("download_engine_combo")
                    .selected_text(engine_label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut app.config.download_engine,
                            DownloadEngine::Native,
                            s.engine_native,
                        );
                        ui.selectable_value(
                            &mut app.config.download_engine,
                            DownloadEngine::Aria2,
                            s.engine_aria2,
                        );
                    });
                if app.config.download_engine != prev_engine {
                    app.config_dirty = true;
                }
                ui.end_row();

                ui.label(s.settings_threads_label);
                let slider_changed = ui
                    .scope(|ui| {
                        ui.visuals_mut().widgets.inactive.bg_fill = p.progress_track;
                        ui.add(egui::Slider::new(
                            &mut app.config.download_threads,
                            MIN_THREADS..=MAX_THREADS,
                        ))
                        .changed()
                    })
                    .inner;
                if slider_changed {
                    app.config_dirty = true;
                }
                ui.end_row();

                ui.label(s.settings_speed_limit_label);
                if ui
                    .add(egui::DragValue::new(&mut app.config.speed_limit_mb_s).range(0..=1000))
                    .changed()
                {
                    app.config_dirty = true;
                }
                ui.end_row();

                ui.label(s.settings_proxy_label);
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut app.config.proxy_url)
                            .hint_text(s.settings_proxy_hint)
                            .desired_width(280.0),
                    )
                    .changed()
                {
                    app.config_dirty = true;
                }
                ui.end_row();

                ui.label(s.settings_cache_dir_label);
                let default_cache = app.data_dir.join("cache").display().to_string();
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut app.config.cache_dir)
                                .hint_text(default_cache)
                                .desired_width(210.0),
                        )
                        .changed()
                    {
                        app.config_dirty = true;
                    }
                    if ui
                        .add(theme::secondary_button(&ctx, s.btn_browse_folder))
                        .clicked()
                    {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            app.config.cache_dir = folder.display().to_string();
                            app.config_dirty = true;
                        }
                    }
                });
                ui.end_row();

                ui.label(s.aria2_status_label);
                ui.horizontal_wrapped(|ui| {
                    let (badge_text, bg, fg) = if app.aria2_installed {
                        (s.aria2_status_installed, p.success_bg, p.success_fg)
                    } else {
                        (s.aria2_status_missing, p.bg_control, p.text_secondary)
                    };
                    theme::pill_badge(ui, badge_text, bg, fg);
                    if theme::add_secondary_button(
                        ui,
                        !app.operation.is_busy(),
                        s.btn_download_aria2,
                    )
                    .clicked()
                    {
                        app.clear_tab_banner(NavTab::Settings);
                        let _ = app.backend_tx.send(BackendCommand::DownloadAria2 {
                            data_dir: app.data_dir.clone(),
                            proxy_url: app.config.proxy_url.clone(),
                        });
                    }
                });
                ui.end_row();
            });

        if app.config.download_engine == DownloadEngine::Aria2 && !app.aria2_installed {
            ui.add_space(theme::SPACE_XS);
            ui.label(
                RichText::new(s.aria2_missing_hint)
                    .size(theme::FONT_CAPTION)
                    .color(p.warning_fg),
            );
        }

        ui.add_space(theme::SPACE_SM);
        if theme::setting_toggle_row(
            ui,
            &mut app.config.auto_delete_cache_after_install,
            s.settings_auto_delete_cache,
            s.toggle_on,
            s.toggle_off,
        )
        .changed()
        {
            app.config_dirty = true;
        }
    });

    ui.add_space(theme::SPACE_MD);

    // Safety & Behavior
    theme::full_width_card(ui, |ui| {
        ui.label(theme::bold_text(
            s.settings_safety_title,
            theme::FONT_SUBTITLE,
            p.text_primary,
        ));
        ui.add_space(theme::SPACE_SM);

        if theme::setting_toggle_row(
            ui,
            &mut app.config.warn_on_metered_connection,
            s.settings_warn_metered,
            s.toggle_on,
            s.toggle_off,
        )
        .changed()
        {
            app.config_dirty = true;
        }
        ui.add_space(theme::SPACE_XS);
        if theme::setting_toggle_row(
            ui,
            &mut app.config.create_restore_point,
            s.settings_create_restore_point,
            s.toggle_on,
            s.toggle_off,
        )
        .changed()
        {
            app.config_dirty = true;
        }
        ui.add_space(theme::SPACE_XS);
        if theme::setting_toggle_row(
            ui,
            &mut app.config.auto_reboot_after_install,
            s.settings_auto_reboot,
            s.toggle_on,
            s.toggle_off,
        )
        .changed()
        {
            app.config_dirty = true;
        }
    });

    ui.add_space(theme::SPACE_MD);

    // System Tray & Background Schedule
    theme::full_width_card(ui, |ui| {
        ui.label(theme::bold_text(
            s.settings_tray_title,
            theme::FONT_SUBTITLE,
            p.text_primary,
        ));
        ui.add_space(theme::SPACE_SM);

        if theme::setting_toggle_row(
            ui,
            &mut app.config.minimize_to_tray,
            s.settings_minimize_to_tray,
            s.toggle_on,
            s.toggle_off,
        )
        .changed()
        {
            app.config_dirty = true;
        }
        ui.add_space(theme::SPACE_XS);
        if theme::setting_toggle_row(
            ui,
            &mut app.config.background_check_enabled,
            s.settings_background_check,
            s.toggle_on,
            s.toggle_off,
        )
        .changed()
        {
            app.config_dirty = true;
            let _ = app.backend_tx.send(BackendCommand::SyncBackgroundTask {
                enabled: app.config.background_check_enabled,
            });
        }

        ui.add_space(theme::SPACE_SM);
        ui.horizontal_wrapped(|ui| {
            ui.label(s.settings_background_interval);
            let prev_interval = app.config.background_check_interval;
            let interval_label = match app.config.background_check_interval {
                CheckInterval::Hours12 => s.interval_12h,
                CheckInterval::Hours24 => s.interval_24h,
                CheckInterval::Weekly => s.interval_weekly,
            };
            egui::ComboBox::from_id_salt("bg_interval_combo")
                .selected_text(interval_label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut app.config.background_check_interval,
                        CheckInterval::Hours12,
                        s.interval_12h,
                    );
                    ui.selectable_value(
                        &mut app.config.background_check_interval,
                        CheckInterval::Hours24,
                        s.interval_24h,
                    );
                    ui.selectable_value(
                        &mut app.config.background_check_interval,
                        CheckInterval::Weekly,
                        s.interval_weekly,
                    );
                });
            if app.config.background_check_interval != prev_interval {
                app.config_dirty = true;
            }
        });

        ui.add_space(theme::SPACE_XS);
        ui.add(
            egui::Label::new(
                RichText::new(s.settings_background_note)
                    .size(theme::FONT_CAPTION)
                    .color(p.text_muted),
            )
            .wrap(),
        );
    });

    ui.add_space(theme::SPACE_MD);

    // System Info & Diagnostics
    theme::full_width_card(ui, |ui| {
        ui.label(theme::bold_text(
            s.settings_about_title,
            theme::FONT_SUBTITLE,
            p.text_primary,
        ));
        ui.add_space(theme::SPACE_SM);

        ui.label(
            RichText::new(format!("FastWU v{}", env!("CARGO_PKG_VERSION")))
                .size(theme::FONT_BODY)
                .color(p.text_primary),
        );
        ui.label(
            RichText::new(format!(
                "{}: {}",
                s.settings_os_label,
                app.os_info.summary_line(s.os_detecting)
            ))
            .size(theme::FONT_CAPTION)
            .color(p.text_secondary),
        );

        let reboot_text = if app.is_pending_reboot() {
            format!(
                "{} ({})",
                s.reboot_status_pending,
                app.diagnostics
                    .pending_reboot
                    .reasons_localized(lang)
                    .join(", ")
            )
        } else {
            s.reboot_status_clear.to_string()
        };
        ui.label(
            RichText::new(format!("{}: {}", s.settings_pending_reboot_label, reboot_text))
                .size(theme::FONT_CAPTION)
                .color(if app.is_pending_reboot() {
                    p.warning_icon
                } else {
                    p.text_secondary
                }),
        );

        let disk_text = app
            .diagnostics
            .system_drive_free_bytes
            .map(|b| ui::format_bytes(b, s.metered_unknown, lang))
            .unwrap_or_else(|| s.metered_unknown.to_string());
        ui.label(
            RichText::new(format!("{}: {}", s.settings_disk_space_label, disk_text))
                .size(theme::FONT_CAPTION)
                .color(p.text_secondary),
        );

        let metered_text = match app.diagnostics.metered {
            MeteredStatus::Metered => s.metered_yes,
            MeteredStatus::Unrestricted => s.metered_no,
            MeteredStatus::Unknown => s.metered_unknown,
        };
        ui.label(
            RichText::new(format!("{}: {}", s.settings_metered_label, metered_text))
                .size(theme::FONT_CAPTION)
                .color(p.text_secondary),
        );

        ui.label(
            RichText::new(format!(
                "{}: {}",
                s.settings_data_dir_label,
                app.data_dir.display()
            ))
            .size(theme::FONT_CAPTION)
            .color(p.text_secondary),
        );

        ui.add_space(theme::SPACE_MD);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(theme::secondary_button(&ctx, s.btn_refresh_diagnostics))
                .clicked()
            {
                let _ = app.backend_tx.send(BackendCommand::RefreshSystemStatus {
                    cache_dir: app.config.effective_cache_dir(&app.data_dir),
                });
            }
            if ui
                .add(theme::secondary_button(&ctx, s.btn_copy_debug_report))
                .clicked()
            {
                let report = system::build_github_debug_report(
                    &app.os_info,
                    &app.diagnostics,
                    &app.data_dir,
                    &app.config,
                );
                ctx.copy_text(report);
                app.debug_copied_feedback = true;
            }
            let placeholder_repo = updater::is_placeholder_repo();
            let mut update_btn = theme::add_secondary_button(
                ui,
                !placeholder_repo && !app.operation.is_busy(),
                s.btn_check_self_update,
            );
            if placeholder_repo {
                update_btn = update_btn.on_disabled_hover_text(s.self_update_not_configured_note);
            }
            if update_btn.clicked() {
                app.clear_tab_banner(NavTab::Settings);
                let _ = app.backend_tx.send(BackendCommand::CheckSelfUpdate {
                    proxy_url: app.config.proxy_url.clone(),
                    silent: false,
                });
            }
            if app.debug_copied_feedback {
                ui.label(
                    RichText::new(s.debug_report_copied)
                        .size(theme::FONT_CAPTION)
                        .color(p.success_fg),
                );
            }
        });

        if updater::is_placeholder_repo() {
            ui.add_space(theme::SPACE_XS);
            ui.label(
                RichText::new(s.self_update_not_configured_note)
                    .size(theme::FONT_CAPTION)
                    .color(p.text_muted),
            );
        }

        if let Some(rel) = app
            .available_app_update
            .as_ref()
            .filter(|r| r.is_newer)
        {
            ui.add_space(theme::SPACE_SM);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        s.self_update_available_prefix, rel.tag_name
                    ))
                    .size(theme::FONT_CAPTION)
                    .color(p.info_fg),
                );
                if ui
                    .add(theme::secondary_button(&ctx, s.btn_open_release_page))
                    .on_hover_text(&rel.html_url)
                    .clicked()
                {
                    let _ = open::that_detached(&rel.html_url);
                }
            });
        }
    });
}
