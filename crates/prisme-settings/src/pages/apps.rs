use crate::app::{Confirm, Settings};
use crate::{style, widgets::*};
use eframe::egui::{self, Color32, RichText, Ui};
use prisme_core::PinnedApp;

pub fn show(s: &mut Settings, ui: &mut Ui) {
    page_header(ui, "Applications", "Applications épinglées au dock : ordre, nom, icône et arguments.");
    s.ensure_pinned_icons(ui.ctx());
    card(ui, "", |ui| {
        ui.horizontal(|ui| {
            if primary_button(ui, "Ajouter une application…").clicked() {
                if let Some(files) = rfd::FileDialog::new().add_filter("Programmes et raccourcis", &["exe", "lnk", "url"]).pick_files() {
                    for f in files {
                        let path = f.to_string_lossy().to_string();
                        let name = f.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        if !s.draft.pinned.iter().any(|p| p.path.eq_ignore_ascii_case(&path)) {
                            s.draft.pinned.push(PinnedApp::new(&name, &path));
                        }
                    }
                }
            }
            note(ui, "Astuce : déposez aussi un programme directement sur le dock, ou faites glisser ses icônes pour les réordonner.");
        });
    });
    ui.add_space(12.0);

    let mut action: Option<(usize, i32)> = None; // (indice, -1 monter / +1 descendre / 0 supprimer)
    let mut changed_icon: Option<(usize, String)> = None;
    let n = s.draft.pinned.len();
    for i in 0..n {
        let key = {
            let p = &s.draft.pinned[i];
            p.icon.clone().filter(|x| !x.is_empty()).unwrap_or_else(|| p.path.clone())
        };
        let tex = s.icons.get(&key).cloned();
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                match &tex {
                    Some(t) => {
                        ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        ui.painter().rect_filled(r, 10.0, Color32::from_white_alpha(20));
                    }
                }
                let p = &mut s.draft.pinned[i];
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Nom").small().color(style::TEXT_DIM));
                        ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(220.0));
                        ui.label(RichText::new("Arguments").small().color(style::TEXT_DIM));
                        ui.add(egui::TextEdit::singleline(&mut p.args).desired_width(180.0));
                    });
                    ui.label(RichText::new(&p.path).small().monospace().color(style::TEXT_DIM));
                    if !std::path::Path::new(&prisme_win::shell::expand(&p.path)).exists() {
                        ui.label(RichText::new("Fichier introuvable").small().color(style::WARN));
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if danger_button(ui, "Retirer").clicked() {
                        action = Some((i, 0));
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new("▼")).clicked() {
                        action = Some((i, 1));
                    }
                    if ui.add_enabled(i > 0, egui::Button::new("▲")).clicked() {
                        action = Some((i, -1));
                    }
                    if p.icon.is_some() && ui.button("Icône d'origine").clicked() {
                        changed_icon = Some((i, String::new()));
                    }
                    if ui.button("Changer l'icône…").clicked() {
                        if let Some(f) = rfd::FileDialog::new().add_filter("Icônes", &["ico", "exe", "dll", "png", "lnk"]).pick_file() {
                            changed_icon = Some((i, f.to_string_lossy().to_string()));
                        }
                    }
                });
            });
        });
        ui.add_space(8.0);
    }
    if n == 0 {
        note(ui, "Aucune application épinglée.");
    }
    if let Some((i, icon)) = changed_icon {
        let old = s.draft.pinned[i].icon.clone().unwrap_or_default();
        s.forget_icon(&old);
        s.draft.pinned[i].icon = if icon.is_empty() { None } else { Some(icon) };
    }
    match action {
        Some((i, 0)) => {
            s.draft.pinned.remove(i);
        }
        Some((i, -1)) => s.draft.pinned.swap(i, i - 1),
        Some((i, 1)) => s.draft.pinned.swap(i, i + 1),
        _ => {}
    }
    ui.add_space(8.0);
    if danger_button(ui, "Rétablir les applications par défaut").clicked() {
        s.confirm = Some(Confirm::ResetSection("pinned"));
    }
}
