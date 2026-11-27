use eframe::egui::{self, RichText};

use crate::app::{FastWuApp, HistorySubTab, NavTab};
use crate::backend::{BackendCommand, InstalledPackage};
use crate::{i18n, logger};
use crate::ui::{self, theme};

pub fn show(ui: &mut egui::Ui, app: &mut FastWuApp) {
    let ctx = ui.ctx().clone();
    let p = theme::palette(&ctx);
    let s = i18n::tr(app.config.language);
    let is_busy = app.operation.is_busy();

    theme::section_header(ui, s.history_title, Some(s.history_subtitle));

    ui::render_status_banner(ui, app);

    theme::full_width_card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut app.history_sub_tab,
                HistorySubTab::Installed,
                s.tab_installed,
            );
            ui.selectable_value(&mut app.history_sub_tab, HistorySubTab::Hidden, s.tab_hidden);

            ui.add_space(theme::SPACE_MD);

            ui.add(
                egui::TextEdit::singleline(&mut app.history_search)
                    .hint_text(s.history_search_hint)
                    .desired_width(305.0),
            );

            if theme::add_secondary_button(ui, !is_busy, s.btn_refresh).clicked() {
                app.clear_tab_banner(NavTab::History);
                match app.history_sub_tab {
                    HistorySubTab::Hidden => {
                        let _ = app.backend_tx.send(BackendCommand::ScanUpdates {
                            include_drivers: app.config.include_drivers,
                            include_optional_preview: app.config.include_optional_preview,
                            os_info: app.os_info.clone(),
                            proxy_url: app.config.proxy_url.clone(),
                        });
                    }
                    HistorySubTab::Installed => {
                        let _ = app.backend_tx.send(BackendCommand::ListInstalledPackages);
                    }
                }
            }
        });
    });

    ui.add_space(theme::SPACE_MD);
    let query = app.history_search.trim().to_ascii_lowercase();

    match app.history_sub_tab {
        HistorySubTab::Installed => {
            let matching_pkgs: Vec<InstalledPackage> = app
                .installed_packages
                .iter()
                .filter(|pkg| {
                    query.is_empty()
                        || pkg.kb_id.to_ascii_lowercase().contains(&query)
                        || pkg.title.to_ascii_lowercase().contains(&query)
                        || pkg.package_identity.to_ascii_lowercase().contains(&query)
                })
                .cloned()
                .collect();

            if matching_pkgs.is_empty() {
                theme::full_width_card(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(theme::SPACE_LG);
                        ui.label(
                            RichText::new(s.installed_empty)
                                .size(theme::FONT_BODY)
                                .color(p.text_secondary),
                        );
                        ui.add_space(theme::SPACE_LG);
                    });
                });
            } else {
                for pkg in matching_pkgs {
                    theme::full_width_subtle_card(ui, |ui| {
                        theme::multiline_action_row(
                            ui,
                            |ui| {
                                ui.add(
                                    egui::Label::new(theme::bold_text(
                                        &pkg.title,
                                        theme::FONT_BODY,
                                        p.text_primary,
                                    ))
                                    .wrap(),
                                );
                                let localized_state = match pkg.state.trim().to_ascii_lowercase().as_str() {
                                    "installed" => s.pkg_state_installed,
                                    "install pending" => s.pkg_state_pending,
                                    "superseded" => s.pkg_state_superseded,
                                    "staged" => s.pkg_state_staged,
                                    _ => pkg.state.as_str(),
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!(
                                            "{} • {} • {}",
                                            if pkg.kb_id.is_empty() {
                                                &pkg.package_identity
                                            } else {
                                                &pkg.kb_id
                                            },
                                            pkg.installed_on,
                                            localized_state
                                        ))
                                        .size(theme::FONT_CAPTION)
                                        .color(p.text_secondary),
                                    )
                                    .wrap(),
                                );
                            },
                            |ui| {
                                if theme::add_secondary_button(ui, !is_busy, s.btn_uninstall)
                                    .clicked()
                                {
                                    app.pending_uninstall_pkg = Some(pkg.clone());
                                }
                            },
                        );
                    });
                    ui.add_space(theme::SPACE_SM);
                }
            }
        }
        HistorySubTab::Hidden => {
            let hidden_indices: Vec<usize> = app
                .updates
                .iter()
                .enumerate()
                .filter(|(_, u)| {
                    if !u.is_hidden {
                        return false;
                    }
                    if query.is_empty() {
                        return true;
                    }
                    u.title.to_ascii_lowercase().contains(&query)
                        || u.kb_ids
                            .iter()
                            .any(|kb| kb.to_ascii_lowercase().contains(&query))
                })
                .map(|(idx, _)| idx)
                .collect();

            if hidden_indices.is_empty() {
                theme::full_width_card(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(theme::SPACE_LG);
                        ui.label(
                            RichText::new(s.hidden_empty)
                                .size(theme::FONT_BODY)
                                .color(p.text_secondary),
                        );
                        ui.add_space(theme::SPACE_LG);
                    });
                });
            } else {
                let mut unhide_id: Option<String> = None;

                for idx in hidden_indices {
                    let item = &app.updates[idx];
                    let support_url = item.support_link();

                    theme::full_width_subtle_card(ui, |ui| {
                        theme::multiline_action_row(
                            ui,
                            |ui| {
                                ui.add(
                                    egui::Label::new(theme::bold_text(
                                        &item.title,
                                        theme::FONT_BODY,
                                        p.text_primary,
                                    ))
                                    .wrap(),
                                );
                                if !item.kb_ids.is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(item.kb_ids.join(", "))
                                                .size(theme::FONT_CAPTION)
                                                .color(p.text_secondary),
                                        )
                                        .wrap(),
                                    );
                                }
                            },
                            |ui| {
                                if theme::add_secondary_button(ui, !is_busy, s.btn_unhide).clicked()
                                {
                                    unhide_id = Some(item.update_id.clone());
                                }
                                if let Some(url) = support_url {
                                    if ui
                                        .add(theme::secondary_button(&ctx, s.btn_kb_info))
                                        .clicked()
                                    {
                                        if let Err(err) = open::that_detached(&url) {
                                            logger::warn(&format!(
                                                "Failed to open KB link '{url}': {err}"
                                            ));
                                        }
                                    }
                                }
                            },
                        );
                    });
                    ui.add_space(theme::SPACE_SM);
                }

                if let Some(update_id) = unhide_id {
                    let _ = app.backend_tx.send(BackendCommand::SetUpdateHidden {
                        update_id,
                        hide: false,
                    });
                }
            }
        }
    }
}
