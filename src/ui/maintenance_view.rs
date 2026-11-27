use eframe::egui::{self, RichText};

use crate::app::{FastWuApp, NavTab};
use crate::backend::maintenance::MaintenanceTask;
use crate::backend::BackendCommand;
use crate::i18n;
use crate::ui::{self, theme};

pub fn show(ui: &mut egui::Ui, app: &mut FastWuApp) {
    let ctx = ui.ctx().clone();
    let p = theme::palette(&ctx);
    let s = i18n::tr(app.config.language);
    let is_busy = app.operation.is_busy();

    theme::section_header(ui, s.maintenance_title, Some(s.maintenance_subtitle));

    ui::render_status_banner(ui, app);

    maintenance_action_card(
        ui,
        s.maint_reset_wu_title,
        s.maint_reset_wu_desc,
        None,
        s.btn_reset_wu,
        !is_busy,
        || {
            app.clear_tab_banner(NavTab::Maintenance);
            let _ = app
                .backend_tx
                .send(BackendCommand::RunMaintenanceTask(MaintenanceTask::ResetWuCache));
        },
    );
    ui.add_space(theme::SPACE_SM);

    maintenance_action_card(
        ui,
        s.maint_dism_title,
        s.maint_dism_desc,
        None,
        s.btn_run_dism,
        !is_busy,
        || {
            app.clear_tab_banner(NavTab::Maintenance);
            let _ = app.backend_tx.send(BackendCommand::RunMaintenanceTask(
                MaintenanceTask::DismRestoreHealth,
            ));
        },
    );
    ui.add_space(theme::SPACE_SM);

    maintenance_action_card(
        ui,
        s.maint_sfc_title,
        s.maint_sfc_desc,
        None,
        s.btn_run_sfc,
        !is_busy,
        || {
            app.clear_tab_banner(NavTab::Maintenance);
            let _ = app
                .backend_tx
                .send(BackendCommand::RunMaintenanceTask(MaintenanceTask::SfcScan));
        },
    );
    ui.add_space(theme::SPACE_SM);

    maintenance_action_card(
        ui,
        s.maint_winsxs_title,
        s.maint_winsxs_desc,
        Some(s.maint_winsxs_note),
        s.btn_run_winsxs,
        !is_busy,
        || {
            app.clear_tab_banner(NavTab::Maintenance);
            let _ = app.backend_tx.send(BackendCommand::RunMaintenanceTask(
                MaintenanceTask::WinSxSCleanup,
            ));
        },
    );
    ui.add_space(theme::SPACE_MD);

    // Pause Standard Windows Update Card
    theme::full_width_card(ui, |ui| {
        ui.label(theme::bold_text(
            s.maint_pause_title,
            theme::FONT_SUBTITLE,
            p.text_primary,
        ));
        ui.add_space(theme::SPACE_XS);
        ui.label(
            RichText::new(s.maint_pause_desc)
                .size(theme::FONT_BODY)
                .color(p.text_secondary),
        );
        ui.add_space(theme::SPACE_MD);

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(s.maint_pause_weeks_label)
                    .size(theme::FONT_BODY)
                    .color(p.text_primary),
            );
            egui::ComboBox::from_id_salt("pause_weeks_combo")
                .selected_text(format!("{}", app.pause_weeks))
                .show_ui(ui, |ui| {
                    for weeks in 1u8..=5u8 {
                        ui.selectable_value(&mut app.pause_weeks, weeks, format!("{weeks}"));
                    }
                });

            if theme::add_primary_button(ui, !is_busy, s.btn_pause_wu).clicked() {
                app.clear_tab_banner(NavTab::Maintenance);
                let _ = app.backend_tx.send(BackendCommand::PauseWindowsUpdate {
                    weeks: app.pause_weeks,
                });
            }
            if theme::add_secondary_button(ui, !is_busy, s.btn_resume_wu).clicked() {
                app.clear_tab_banner(NavTab::Maintenance);
                let _ = app.backend_tx.send(BackendCommand::ResumeWindowsUpdate);
            }
            if theme::add_secondary_button(ui, !is_busy, s.btn_refresh).clicked() {
                let _ = app.backend_tx.send(BackendCommand::QueryMaintenanceState);
            }
        });

        ui.add_space(theme::SPACE_SM);
        let pause_status_text = match &app.wu_pause_expiry {
            Some(until) => format!("{} {until}", s.maint_pause_status_active),
            None => s.maint_pause_inactive.to_string(),
        };
        ui.label(
            RichText::new(pause_status_text)
                .size(theme::FONT_CAPTION)
                .color(if app.wu_pause_expiry.is_some() {
                    p.warning_fg
                } else {
                    p.text_muted
                }),
        );
    });
}

fn maintenance_action_card(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    note: Option<&str>,
    button_label: &str,
    enabled: bool,
    on_click: impl FnOnce(),
) {
    let ctx = ui.ctx().clone();
    let p = theme::palette(&ctx);

    theme::full_width_card(ui, |ui| {
        theme::multiline_action_row(
            ui,
            |ui| {
                ui.add(
                    egui::Label::new(theme::bold_text(title, theme::FONT_SUBTITLE, p.text_primary))
                        .wrap(),
                );
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(description)
                            .size(theme::FONT_BODY)
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
                if let Some(note_text) = note {
                    ui.add_space(theme::SPACE_XS);
                    ui.add(
                        egui::Label::new(
                            RichText::new(note_text)
                                .size(theme::FONT_CAPTION)
                                .color(p.text_muted),
                        )
                        .wrap(),
                    );
                }
            },
            |ui| {
                if theme::add_secondary_button(ui, enabled, button_label).clicked() {
                    on_click();
                }
            },
        );
    });
}
