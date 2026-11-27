pub mod history_view;
pub mod iso_view;
pub mod maintenance_view;
pub mod settings_view;
pub mod theme;
pub mod updates_view;

use eframe::egui::{self, RichText, Stroke};

use crate::app::FastWuApp;
use crate::backend::errors::SuggestedAction;
use crate::backend::BackendCommand;
use crate::config::Language;
use crate::i18n;

pub fn format_bytes(bytes: u64, zero_label: &str, lang: Language) -> String {
    if bytes == 0 {
        return zero_label.to_string();
    }
    let s = i18n::tr(lang);
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} {}", b / GIB, s.unit_gb)
    } else if b >= MIB {
        format!("{:.1} {}", b / MIB, s.unit_mb)
    } else if b >= KIB {
        format!("{:.0} {}", b / KIB, s.unit_kb)
    } else {
        format!("{bytes} {}", s.unit_b)
    }
}

pub fn format_eta(seconds: u64, lang: Language) -> String {
    let s = i18n::tr(lang);
    let mins = seconds / 60;
    let secs = seconds % 60;
    if mins >= 60 {
        let hrs = mins / 60;
        let rem_mins = mins % 60;
        format!("{hrs}{} {rem_mins:02}{} {secs:02}{}", s.unit_hr, s.unit_min, s.unit_sec)
    } else if mins > 0 {
        format!("{mins}{} {secs:02}{}", s.unit_min, s.unit_sec)
    } else {
        format!("{secs}{}", s.unit_sec)
    }
}

/// Renders the shared active operation / download telemetry card when an async task is running.
pub fn render_active_operation_card(ui: &mut egui::Ui, app: &mut FastWuApp) {
    if !app.operation.is_busy() {
        return;
    }
    let ctx = ui.ctx().clone();
    let p = theme::palette(&ctx);
    let lang = app.config.language;
    let s = i18n::tr(lang);
    let status_text = app.operation.message.format(lang);

    theme::full_width_card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if !app.operation.is_paused {
                ui.spinner();
            }
            ui.label(theme::bold_text(
                &status_text,
                theme::FONT_BODY,
                p.text_primary,
            ));
            if app.operation.is_paused {
                theme::pill_badge(ui, s.status_paused, p.warning_bg, p.warning_fg);
            }
        });

        if let Some(detail) = &app.operation.detail {
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    RichText::new(detail.format(lang))
                        .size(theme::FONT_CAPTION)
                        .color(p.text_secondary),
                )
                .wrap(),
            );
        }

        if let Some(raw_name) = &app.operation.technical_filename {
            let clean_name = crate::backend::system::strip_catalog_hash_suffix(raw_name);
            ui.label(
                RichText::new(clean_name)
                    .size(theme::FONT_CAPTION)
                    .color(p.text_muted),
            )
            .on_hover_text(raw_name);
        }

        ui.add_space(theme::SPACE_SM);
        theme::progress_bar(ui, app.operation.fraction, true);

        let has_metrics = app.operation.downloaded_bytes.is_some()
            || app.operation.speed_mb_s.is_some()
            || app.operation.eta_seconds.is_some();

        if has_metrics {
            ui.add_space(theme::SPACE_XS);
            let mut parts = Vec::new();
            if let Some(dl) = app.operation.downloaded_bytes {
                let dl_str = format_bytes(dl, "0", lang);
                if let Some(tot) = app.operation.total_bytes {
                    parts.push(format!("{dl_str} / {}", format_bytes(tot, s.size_unknown, lang)));
                } else {
                    parts.push(dl_str);
                }
            }
            if let (Some(mb_s), Some(mbps)) =
                (app.operation.speed_mb_s, app.operation.speed_mbps)
            {
                parts.push(format!(
                    "{mb_s:.2} {} ({mbps:.1} {})",
                    s.unit_mb_s, s.unit_mbps
                ));
            }
            if let Some(eta) = app.operation.eta_seconds {
                if eta > 0 {
                    parts.push(format!("{}: {}", s.eta_label, format_eta(eta, lang)));
                }
            }
            if !parts.is_empty() {
                ui.label(
                    RichText::new(parts.join("  •  "))
                        .size(theme::FONT_CAPTION)
                        .color(p.text_secondary),
                );
            }
        }

        if app.operation.can_pause_cancel {
            ui.add_space(theme::SPACE_SM);
            ui.horizontal(|ui| {
                if app.operation.is_paused {
                    if theme::add_primary_button(ui, true, s.btn_resume).clicked() {
                        app.operation.is_paused = false;
                        let _ = app.backend_tx.send(BackendCommand::ResumeDownload);
                    }
                } else if ui.add(theme::secondary_button(&ctx, s.btn_pause)).clicked() {
                    app.operation.is_paused = true;
                    let _ = app.backend_tx.send(BackendCommand::PauseDownload);
                }
                if ui
                    .add(theme::secondary_button(&ctx, s.btn_cancel_download))
                    .clicked()
                {
                    let _ = app.backend_tx.send(BackendCommand::CancelDownload);
                }
            });
        } else if app.operation.can_cancel {
            ui.add_space(theme::SPACE_SM);
            ui.horizontal(|ui| {
                if ui
                    .add(theme::secondary_button(&ctx, s.btn_cancel_task))
                    .clicked()
                {
                    let _ = app.backend_tx.send(BackendCommand::CancelOperation);
                }
            });
        }
    });
}

/// Renders the shared status/error banner, including decoded WU/DISM explanations and
/// a one-click suggested repair action button when a recognized hex error code is present.
pub fn render_status_banner(ui: &mut egui::Ui, app: &mut FastWuApp) {
    let Some(banner) = app.status_banner.as_ref() else {
        return;
    };
    if banner.tab.is_some_and(|tab| tab != app.active_tab) {
        return;
    }

    let ctx = ui.ctx().clone();
    let p = theme::palette(&ctx);
    let lang = app.config.language;
    let s = i18n::tr(lang);
    let (bg, border, fg) = if banner.is_error {
        (p.danger_bg, p.danger_border, p.danger_fg)
    } else {
        (p.info_bg, p.info_border, p.info_fg)
    };
    let msg_text = banner.message.format(lang);
    let decoded_opt = banner.decoded;

    let mut pending_action: Option<SuggestedAction> = None;
    let mut dismissed = false;

    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTAINER))
        .inner_margin(egui::Margin::same(theme::SPACE_MD as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::multiline_action_row(
                ui,
                |ui| {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&msg_text)
                                .size(theme::FONT_BODY)
                                .color(fg),
                        )
                        .wrap(),
                    );
                },
                |ui| {
                    if theme::close_icon_button(ui, s.btn_dismiss).clicked() {
                        dismissed = true;
                    }
                },
            );

            if let Some(decoded) = decoded_opt {
                ui.add_space(theme::SPACE_SM);
                ui.horizontal_wrapped(|ui| {
                    theme::pill_badge(
                        ui,
                        &format!("{}: {}", s.error_code_label, decoded.hex),
                        p.bg_control,
                        fg,
                    );
                    ui.label(theme::bold_text(
                        decoded.title(lang),
                        theme::FONT_BODY,
                        fg,
                    ));
                });
                ui.add_space(theme::SPACE_XS);
                ui.add(
                    egui::Label::new(
                        RichText::new(decoded.explanation(lang))
                            .size(theme::FONT_CAPTION)
                            .color(fg),
                    )
                    .wrap(),
                );
                ui.add_space(theme::SPACE_SM);
                if ui
                    .add(theme::secondary_button(&ctx, decoded.action.label(lang)))
                    .clicked()
                {
                    pending_action = Some(decoded.action);
                }
            }
        });

    ui.add_space(theme::SPACE_MD);

    if dismissed {
        app.status_banner = None;
    } else if let Some(action) = pending_action {
        app.trigger_suggested_action(action);
    }
}
