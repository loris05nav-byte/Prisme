use crate::app::{Confirm, Settings};
use crate::{style, sys, widgets::*};
use eframe::egui::{self, RichText, Ui};
use prisme_core::Quality;

pub fn show(s: &mut Settings, ui: &mut Ui) {
    page_header(ui, "Performances", "Consommation du dock en direct et niveau d'effets.");
    s.sampler.tick(s.dock_pid);

    card(ui, "Diagnostic en direct", |ui| {
        let eff = s.saved.effective("", s.on_battery);
        ui.columns(4, |c| {
            match s.sampler.current {
                Some(m) => {
                    stat(&mut c[0], "RAM (plage de travail)", &format!("{:.1} Mo", m.ram_mb), &format!("privée : {:.1} Mo", m.private_mb));
                    stat(&mut c[1], "Processeur", &format!("{:.2} %", m.cpu_pct), "toutes les 1 s");
                    stat(&mut c[2], "Threads", &m.threads.to_string(), "");
                }
                None => {
                    stat(&mut c[0], "RAM", "—", "dock arrêté");
                    stat(&mut c[1], "Processeur", "—", "");
                    stat(&mut c[2], "Threads", "—", "");
                }
            }
            stat(&mut c[3], "GPU", "non mesuré", "à venir");
        });
        ui.add_space(6.0);
        ui.columns(4, |c| {
            stat(&mut c[0], "Qualité appliquée", eff.quality.label(), if s.on_battery && s.saved.performance.auto_quality { "plafonnée (batterie)" } else { "" });
            stat(&mut c[1], "Animations", &format!("{} i/s max", eff.max_fps), if eff.animations { "actives" } else { "désactivées" });
            stat(&mut c[2], "Widgets actifs", "0", "module à venir");
            stat(&mut c[3], "Mode économie", if s.saved.performance.eco_mode { "activé" } else { "désactivé" }, "");
        });
        ui.add_space(8.0);
        let ram: Vec<f32> = s.sampler.history.iter().map(|x| x.ram_mb).collect();
        let cpu: Vec<f32> = s.sampler.history.iter().map(|x| x.cpu_pct).collect();
        ui.label(RichText::new("RAM — 90 dernières secondes").small().color(style::TEXT_DIM));
        sparkline(ui, &ram, 40.0, style::color(s.draft.appearance.accent), 70.0);
        ui.label(RichText::new("Processeur — 90 dernières secondes").small().color(style::TEXT_DIM));
        sparkline(ui, &cpu, 2.0, style::WARN, 70.0);
        let own = sys::own_usage();
        note(ui, &format!("Cette fenêtre de paramètres utilise {:.0} Mo ; elle ne consomme rien une fois fermée.", own.working_set_mb));
    });
    ui.add_space(12.0);

    let p = &mut s.draft.performance;
    card(ui, "Mode économie", |ui| {
        ui.horizontal(|ui| {
            let text = if p.eco_mode { "Quitter le mode économie" } else { "Passer en mode économie" };
            if primary_button(ui, text).clicked() {
                p.eco_mode = !p.eco_mode;
            }
            note(ui, "Désactive flou dynamique, reflets, ombres, animations et limite à 30 images/s.");
        });
    });
    ui.add_space(12.0);
    card(ui, "Qualité graphique", |ui| {
        ui.add_enabled_ui(!p.eco_mode, |ui| {
            for q in Quality::ALL {
                let desc = match q {
                    Quality::Ultra => "Verre acrylique, reflets, lueur de survol, ombre la plus douce.",
                    Quality::High => "Verre acrylique et reflets, ombre douce. Recommandé.",
                    Quality::Medium => "Flou simple, sans reflets, ombre légère.",
                    Quality::Low => "Teinte sans flou, sans animations.",
                    Quality::Eco => "Le minimum : priorité absolue aux performances.",
                };
                ui.horizontal(|ui| {
                    ui.radio_value(&mut p.quality, q, RichText::new(q.label()).strong());
                    note(ui, desc);
                });
            }
        });
        ui.add_space(6.0);
        row(ui, "Réduire automatiquement sur batterie", "Plafonne la qualité à Moyen quand le PC n'est pas branché.", |ui| toggle(ui, &mut p.auto_quality));
        row(ui, "Fréquence maximale des animations", "Les animations ne tournent que lorsqu'il y a un mouvement.", |ui| {
            let mut f = p.max_fps as f32;
            if ui.add(egui::Slider::new(&mut f, 15.0..=240.0).suffix(" i/s").fixed_decimals(0)).changed() {
                p.max_fps = f as u32;
            }
        });
    });
    ui.add_space(12.0);
    if danger_button(ui, "Réinitialiser les performances").clicked() {
        s.confirm = Some(Confirm::ResetSection("performance"));
    }
}
