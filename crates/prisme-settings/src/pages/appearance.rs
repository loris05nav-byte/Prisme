use crate::app::{Confirm, Settings};
use crate::{preview, style, widgets::*};
use eframe::egui::{self, Color32, CornerRadius, Sense, Stroke, Ui};
use prisme_core::{store::Store, theme::{self, Theme}};

pub fn show(s: &mut Settings, ui: &mut Ui) {
    page_header(ui, "Apparence", "Couleurs, verre, formes et animations. Les changements sont visibles dans l'aperçu.");
    s.ensure_pinned_icons(ui.ctx());
    card(ui, "", |ui| preview::dock_preview(ui, &s.draft, &s.icons, 140.0));
    ui.add_space(12.0);

    card(ui, "Thèmes", |ui| {
        ui.horizontal_wrapped(|ui| {
            for t in theme::builtin() {
                theme_tile(ui, s, &t, false);
            }
            for t in s.user_themes.clone() {
                theme_tile(ui, s, &t, true);
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut s.new_theme_name).hint_text("Nom du nouveau thème").desired_width(200.0));
            if ui.button("Enregistrer comme thème").clicked() {
                let name = s.new_theme_name.trim().to_string();
                if name.is_empty() {
                    s.notify_error("Donnez un nom au thème.");
                } else {
                    let mut a = s.draft.appearance.clone();
                    a.theme = name.clone();
                    match s.store.save_theme(&Theme { name: name.clone(), author: String::new(), appearance: a }) {
                        Ok(_) => {
                            s.draft.appearance.theme = name.clone();
                            s.user_themes = s.store.list_themes();
                            s.new_theme_name.clear();
                            s.notify(&format!("Thème « {name} » enregistré."));
                        }
                        Err(e) => s.notify_error(&e.to_string()),
                    }
                }
            }
            if ui.button("Importer…").clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("Thème Prisme", &["prisme-theme", "toml"]).pick_file() {
                    match s.store.import_theme(&path) {
                        Ok(t) => {
                            s.user_themes = s.store.list_themes();
                            s.notify(&format!("Thème « {} » importé.", t.name));
                        }
                        Err(e) => s.notify_error(&format!("Import impossible : {e}")),
                    }
                }
            }
            if ui.button("Exporter le thème actuel…").clicked() {
                let name = if s.draft.appearance.theme.is_empty() { "Mon thème".to_string() } else { s.draft.appearance.theme.clone() };
                if let Some(path) = rfd::FileDialog::new().set_file_name(format!("{name}.prisme-theme")).add_filter("Thème Prisme", &["prisme-theme"]).save_file() {
                    let t = Theme { name, author: String::new(), appearance: s.draft.appearance.clone() };
                    match Store::export_theme(&t, &path) {
                        Ok(()) => s.notify("Thème exporté."),
                        Err(e) => s.notify_error(&format!("Export impossible : {e}")),
                    }
                }
            }
        });
    });
    ui.add_space(12.0);

    let a = &mut s.draft.appearance;
    card(ui, "Couleurs", |ui| {
        row(ui, "Couleur principale", "Indicateurs, survol, contour lumineux, logo.", |ui| color_button(ui, &mut a.accent));
        row(ui, "Teinte du verre", "Couleur du fond du dock. Une teinte claire active le style clair.", |ui| color_button(ui, &mut a.tint));
        row(ui, "Couleur du texte", "Horloge et étiquettes.", |ui| color_button(ui, &mut a.text));
    });
    ui.add_space(12.0);
    card(ui, "Verre", |ui| {
        row(ui, "Flou de l'arrière-plan", "Calculé par Windows, sans capture d'écran. Ignoré en qualité Faible et Économie.", |ui| toggle(ui, &mut a.blur));
        row(ui, "Opacité de la teinte", "0 = verre clair, 1 = opaque.", |ui| slider(ui, &mut a.opacity, 0.0..=1.0, "", 2));
        row(ui, "Intensité du verre", "Force des reflets et du contour lumineux.", |ui| slider(ui, &mut a.glass_intensity, 0.0..=1.0, "", 2));
        row(ui, "Bordure", "Épaisseur du contour.", |ui| slider(ui, &mut a.border_width, 0.0..=4.0, " px", 1));
        row(ui, "Ombre", "Ombre douce sous le dock.", |ui| slider(ui, &mut a.shadow, 0.0..=1.0, "", 2));
        row(ui, "Arrondi", "Rayon des coins.", |ui| slider(ui, &mut a.corner_radius, 0.0..=40.0, " px", 0));
    });
    ui.add_space(12.0);
    card(ui, "Animations", |ui| {
        row(ui, "Animations", "Agrandissement, rebond au lancement, apparition.", |ui| toggle(ui, &mut a.animations));
        ui.add_enabled_ui(a.animations, |ui| {
            row(ui, "Vitesse", "1 = normale.", |ui| slider(ui, &mut a.animation_speed, 0.25..=3.0, "×", 2));
        });
        row(ui, "Taille des icônes", "Aussi réglable dans Barre des tâches.", |ui| slider(ui, &mut s.draft.dock.icon_size, 16.0..=128.0, " px", 0));
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if danger_button(ui, "Réinitialiser l'apparence").clicked() {
            s.confirm = Some(Confirm::ResetSection("appearance"));
        }
    });
}

fn theme_tile(ui: &mut Ui, s: &mut Settings, t: &Theme, user: bool) {
    let selected = s.draft.appearance.theme == t.name;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(150.0, 92.0), Sense::click());
    let p = ui.painter();
    let a = &t.appearance;
    preview::gradient_rr(p, rect, 12.0, Color32::from_rgb(0x2A, 0x3A, 0x6A), Color32::from_rgb(0x4A, 0x24, 0x52));
    let bar = egui::Rect::from_center_size(rect.center() + egui::vec2(0.0, 8.0), egui::vec2(110.0, 26.0));
    preview::gradient_rr(p, bar, (a.corner_radius * 0.6).min(13.0), style::color(a.tint.with_alpha(a.opacity.max(0.4))), style::color(a.tint.with_alpha(a.opacity.max(0.4))));
    p.rect_stroke(bar, CornerRadius::same((a.corner_radius * 0.6).min(13.0) as u8), Stroke::new(1.0, Color32::from_white_alpha(90)), egui::StrokeKind::Inside);
    for i in 0..4 {
        let c = egui::pos2(bar.left() + 20.0 + i as f32 * 23.0, bar.center().y);
        p.circle_filled(c, 7.0, if i == 0 { style::color(a.accent) } else { Color32::from_white_alpha(70) });
    }
    p.text(rect.left_top() + egui::vec2(10.0, 8.0), egui::Align2::LEFT_TOP, &t.name, egui::FontId::proportional(12.5), Color32::WHITE);
    let stroke = if selected { Stroke::new(2.0, style::color(a.accent)) } else if resp.hovered() { Stroke::new(1.0, Color32::from_white_alpha(90)) } else { Stroke::new(1.0, Color32::from_white_alpha(25)) };
    p.rect_stroke(rect, CornerRadius::same(12), stroke, egui::StrokeKind::Inside);
    if resp.clicked() {
        s.draft.appearance = t.appearance.clone();
        s.draft.appearance.theme = t.name.clone();
    }
    if user {
        resp.context_menu(|ui| {
            if ui.button("Supprimer ce thème").clicked() {
                s.confirm = Some(Confirm::DeleteTheme(t.name.clone()));
                ui.close();
            }
        });
    }
}
