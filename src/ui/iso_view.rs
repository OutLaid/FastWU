use eframe::egui::{self, RichText};

use crate::app::{FastWuApp, NavTab};
use crate::backend::BackendCommand;
use crate::{i18n, logger};
use crate::ui::{self, theme};

pub fn show(ui: &mut egui::Ui, app: &mut FastWuApp) {
    let ctx = ui.ctx().clone();
    let p = theme::palette(&ctx);
    let s = i18n::tr(app.config.language);
    let is_busy = app.operation.is_busy();

    theme::section_header(ui, s.iso_title, Some(s.iso_subtitle));

    if app.should_show_expanded_operation_card(NavTab::IsoRecovery) {
        ui::render_active_operation_card(ui, app);
        ui.add_space(theme::SPACE_MD);
    }
    ui::render_status_banner(ui, app);

    // Automatic Language-Matched Official ISO Card
    theme::full_width_card(ui, |ui| {
        ui.label(theme::bold_text(
            s.iso_auto_title,
            theme::FONT_SUBTITLE,
            p.text_primary,
        ));
        ui.add_space(theme::SPACE_XS);
        ui.label(
            RichText::new(s.iso_auto_desc)
                .size(theme::FONT_BODY)
                .color(p.text_secondary),
        );
        ui.add_space(theme::SPACE_SM);

        if let Some(profile) = &app.iso_profile {
            ui.horizontal_wrapped(|ui| {
                theme::pill_badge(ui, &profile.os_family, p.info_bg, p.info_fg);
                if !profile.edition_id.trim().is_empty() {
                    theme::pill_badge(ui, &profile.edition_id, p.bg_control, p.text_secondary);
                }
                theme::pill_badge(ui, &profile.arch, p.bg_control, p.text_secondary);
                theme::pill_badge(ui, &profile.ui_language, p.bg_control, p.text_secondary);
            });
        } else {
            ui.label(
                RichText::new(app.os_info.summary_line(s.os_detecting))
                    .size(theme::FONT_CAPTION)
                    .color(p.text_muted),
            );
        }
        ui.add_space(theme::SPACE_MD);

        ui.horizontal_wrapped(|ui| {
            if theme::add_primary_button(ui, !is_busy, s.btn_auto_download_iso).clicked() {
                app.clear_tab_banner(NavTab::IsoRecovery);
                app.iso_session_blocked_code = None;
                let ui_language = app
                    .iso_profile
                    .as_ref()
                    .map(|pr| pr.ui_language.clone())
                    .unwrap_or_else(|| "en-US".to_string());
                let cfg = app.download_job_config(true, false);
                let _ = app.backend_tx.send(BackendCommand::AutoDownloadOfficialIso {
                    os_info: app.os_info.clone(),
                    ui_language,
                    config: cfg,
                });
            }

            if ui
                .add(theme::secondary_button(&ctx, s.btn_open_iso_page))
                .clicked()
            {
                let url = app
                    .iso_profile
                    .as_ref()
                    .map(|pr| pr.official_page_url.as_str())
                    .unwrap_or("https://www.microsoft.com/software-download/windows11");
                if let Err(err) = open::that_detached(url) {
                    logger::warn(&format!("Failed to open Microsoft ISO page '{url}': {err}"));
                }
            }
        });

        if let Some(code) = &app.iso_session_blocked_code {
            ui.add_space(theme::SPACE_SM);
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "{} ({code}). {}",
                        s.iso_blocked_prefix, s.iso_blocked_suffix
                    ))
                    .size(theme::FONT_CAPTION)
                    .color(p.warning_fg),
                )
                .wrap(),
            );
        }
    });

    ui.add_space(theme::SPACE_MD);

    // Manual ISO URL / Local File Fallback Card
    theme::full_width_card(ui, |ui| {
        ui.label(theme::bold_text(
            s.iso_manual_title,
            theme::FONT_SUBTITLE,
            p.text_primary,
        ));
        ui.add_space(theme::SPACE_SM);

        ui.label(
            RichText::new(s.iso_manual_url_label)
                .size(theme::FONT_BODY)
                .color(p.text_primary),
        );
        ui.add_space(theme::SPACE_XS);
        let mut start_url_download = false;
        let url_empty = app.iso_url_input.trim().is_empty();
        theme::single_line_sides(
            ui,
            |ui| {
                let edit_w = ui.available_width().clamp(180.0, 560.0);
                ui.add(
                    egui::TextEdit::singleline(&mut app.iso_url_input)
                        .hint_text(s.iso_manual_url_hint)
                        .desired_width(edit_w),
                );
            },
            |ui| {
                if theme::add_secondary_button(ui, !is_busy && !url_empty, s.btn_download_from_url)
                    .clicked()
                {
                    start_url_download = true;
                }
            },
        );
        if start_url_download {
            app.clear_tab_banner(NavTab::IsoRecovery);
            let cfg = app.download_job_config(true, false);
            let _ = app.backend_tx.send(BackendCommand::DownloadIsoFromUrl {
                url: app.iso_url_input.trim().to_string(),
                config: cfg,
            });
        }

        ui.add_space(theme::SPACE_MD);

        ui.horizontal_wrapped(|ui| {
            if theme::add_secondary_button(ui, !is_busy, s.btn_select_local_iso).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(s.filter_iso_image, &["iso"])
                    .pick_file()
                {
                    app.iso_local_path = Some(path);
                }
            }
            let selected_label = app
                .iso_local_path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| s.iso_selected_file_none.to_string());
            ui.label(
                RichText::new(selected_label)
                    .size(theme::FONT_CAPTION)
                    .color(p.text_secondary),
            );
        });

        ui.add_space(theme::SPACE_MD);

        ui.horizontal_wrapped(|ui| {
            if theme::add_primary_button(
                ui,
                !is_busy && app.iso_local_path.is_some(),
                s.btn_launch_iso_repair,
            )
            .clicked()
            {
                if let Some(iso_path) = app.iso_local_path.clone() {
                    app.pending_iso_launch = Some(iso_path);
                }
            }

            if let Some(mounted_path) = app.mounted_iso_path.clone() {
                theme::pill_badge(ui, s.iso_mounted_badge, p.info_bg, p.info_fg);
                if theme::add_secondary_button(ui, !is_busy, s.btn_dismount_iso).clicked() {
                    let _ = app
                        .backend_tx
                        .send(BackendCommand::DismountIso { iso_path: mounted_path });
                }
            }
        });

        ui.add_space(theme::SPACE_SM);
        ui.label(
            RichText::new(s.iso_disk_requirement)
                .size(theme::FONT_CAPTION)
                .color(p.text_muted),
        );
    });
}
