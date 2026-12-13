use crate::app::{Confirm, Settings};
use crate::{style, widgets::*};
use eframe::egui::{self, RichText, Ui};
use prisme_core::{Edge, MonitorOverride};

pub fn show(s: &mut Settings, ui: &mut Ui) {
    page_header(ui, "Écrans", "Un dock par écran, réglable individuellement. Les changements d'écran sont détectés automatiquement.");
    ui.horizontal(|ui| {
        if ui.button("Actualiser la liste").clicked() {
            s.monitors = prisme_win::monitors::all();
        }
        note(ui, &format!("{} écran(s) détecté(s).", s.monitors.len()));
    });
    ui.add_space(8.0);
    for m in s.monitors.clone() {
        let w = m.rect.right - m.rect.left;
        let h = m.rect.bottom - m.rect.top;
        let existing = s.draft.monitors.iter().position(|o| o.device.eq_ignore_ascii_case(&m.device));
        let blank = MonitorOverride { device: m.device.clone(), ..Default::default() };
        let mut local = existing.map(|i| s.draft.monitors[i].clone()).unwrap_or_else(|| blank.clone());
        let default_edge = s.draft.dock.edge;
        let default_size = s.draft.dock.icon_size;
        let o = &mut local;
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(m.device.trim_start_matches("\\\\.\\")).font(bold(16.0)));
                if m.primary {
                    badge(ui, "Principal", style::OK);
                }
                note(ui, &format!("{w} × {h} · mise à l'échelle {:.0} %", m.scale() * 100.0));
            });
            ui.add_space(4.0);
            row(ui, "Dock sur cet écran", "", |ui| toggle(ui, &mut o.enabled));
            ui.add_enabled_ui(o.enabled, |ui| {
                let mut edge = o.edge;
                row(ui, "Bord", "« Global » suit le réglage de la page Barre des tâches.", |ui| {
                    egui::ComboBox::from_id_salt(format!("edge-{}", m.device))
                        .selected_text(match edge {
                            None => format!("Global ({})", edge_label(default_edge)),
                            Some(e) => edge_label(e).to_string(),
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut edge, None, "Global");
                            for e in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
                                ui.selectable_value(&mut edge, Some(e), edge_label(e));
                            }
                        });
                });
                o.edge = edge;
                let mut custom = o.icon_size.is_some();
                row(ui, "Taille d'icônes propre à cet écran", "", |ui| {
                    if toggle(ui, &mut custom).changed() {
                        o.icon_size = if custom { Some(default_size) } else { None };
                    }
                });
                if let Some(sz) = o.icon_size.as_mut() {
                    row(ui, "Taille des icônes", "", |ui| slider(ui, sz, 16.0..=128.0, " px", 0));
                }
            });
        });
        // On n'écrit une entrée que si l'écran diffère des réglages globaux.
        match (existing, local == blank) {
            (Some(i), true) => {
                s.draft.monitors.remove(i);
            }
            (Some(i), false) => s.draft.monitors[i] = local,
            (None, false) => s.draft.monitors.push(local),
            (None, true) => {}
        }
        ui.add_space(8.0);
    }
    // Écrans mémorisés mais absents : on garde leurs réglages sans les afficher.
    if danger_button(ui, "Réinitialiser les réglages par écran").clicked() {
        s.confirm = Some(Confirm::ResetSection("monitors"));
    }
}

fn edge_label(e: Edge) -> &'static str {
    match e {
        Edge::Bottom => "Bas",
        Edge::Top => "Haut",
        Edge::Left => "Gauche",
        Edge::Right => "Droite",
    }
}
