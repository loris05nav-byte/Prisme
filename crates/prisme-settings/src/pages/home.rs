use crate::app::{Page, Settings};
use crate::{preview, style, sys, widgets::*};
use eframe::egui::{self, RichText, Ui};

pub fn show(s: &mut Settings, ui: &mut Ui) {
    page_header(ui, "Accueil", "État de Prisme et accès rapide aux réglages.");
    s.sampler.tick(s.dock_pid);
    s.ensure_pinned_icons(ui.ctx());

    card(ui, "Aperçu du dock", |ui| {
        preview::dock_preview(ui, &s.draft, &s.icons, 150.0);
        note(ui, "Survolez l'aperçu pour voir l'agrandissement. Le flou réel est calculé par Windows.");
    });
    ui.add_space(12.0);

    card(ui, "État", |ui| {
        ui.horizontal(|ui| {
            match s.dock_pid {
                Some(pid) => {
                    badge(ui, "Dock en cours d'exécution", style::OK);
                    note(ui, &format!("processus {pid}"));
                    if ui.button("Arrêter le dock").clicked() {
                        sys::stop_dock();
                    }
                }
                None => {
                    badge(ui, "Dock arrêté", style::DANGER);
                    if primary_button(ui, "Démarrer le dock").clicked() {
                        if let Err(e) = sys::start_dock() {
                            s.notify_error(&e);
                        }
                    }
                }
            }
        });
        ui.add_space(8.0);
        ui.columns(5, |c| {
            match s.sampler.current {
                Some(m) => {
                    stat(&mut c[0], "RAM du dock", &format!("{:.1} Mo", m.ram_mb), &format!("{:.1} Mo privés", m.private_mb));
                    stat(&mut c[1], "Processeur", &format!("{:.1} %", m.cpu_pct), "moyenne sur 1 s");
                }
                None => {
                    stat(&mut c[0], "RAM du dock", "—", "dock arrêté");
                    stat(&mut c[1], "Processeur", "—", "");
                }
            }
            stat(&mut c[2], "GPU", "non mesuré", "prévu à une étape suivante");
            let modules = 1 + s.guardian as usize;
            stat(&mut c[3], "Modules actifs", &modules.to_string(), if s.guardian { "dock + gardien" } else { "dock" });
            stat(&mut c[4], "Version", prisme_core::VERSION, "mises à jour : module à venir");
        });
    });
    ui.add_space(12.0);

    card(ui, "Accès rapide", |ui| {
        ui.horizontal_wrapped(|ui| {
            for p in [Page::Appearance, Page::Taskbar, Page::Apps, Page::Displays, Page::Performance, Page::General] {
                let b = egui::Button::new(RichText::new(p.label())).min_size(egui::vec2(150.0, 40.0));
                if ui.add(b).clicked() {
                    s.page = p;
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let eco = s.draft.performance.eco_mode;
            let text = if eco { "Quitter le mode économie" } else { "Activer le mode économie" };
            if primary_button(ui, text).clicked() {
                s.draft.performance.eco_mode = !eco;
            }
            note(ui, "Désactive flou, reflets, ombres et animations.");
        });
    });
}
