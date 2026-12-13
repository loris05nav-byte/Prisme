//! Composants d'interface réutilisés par toutes les pages.

use crate::style::{self, CARD, CARD_STROKE, TEXT_DIM};
use eframe::egui::{self, Align, Color32, CornerRadius, FontFamily, FontId, Layout, Response, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use prisme_core::Rgba;

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn page_header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).font(bold(28.0)));
    ui.label(RichText::new(subtitle).color(TEXT_DIM));
    ui.add_space(10.0);
}

/// Carte de verre : fond translucide, contour clair, coins arrondis, légère ombre.
pub fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, CARD_STROKE))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(egui::Margin::same(18))
        .shadow(egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(60) })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(RichText::new(title).font(bold(16.0)));
                ui.add_space(4.0);
            }
            add(ui)
        })
        .inner
}

/// Ligne de réglage : libellé et description à gauche, contrôle à droite.
pub fn row<R>(ui: &mut Ui, label: &str, desc: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    let r = ui
        .horizontal(|ui| {
            ui.set_min_height(34.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(label);
                if !desc.is_empty() {
                    ui.label(RichText::new(desc).small().color(TEXT_DIM));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), control).inner
        })
        .inner;
    ui.add_space(2.0);
    r
}

/// Interrupteur animé.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = vec2(44.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let accent = ui.visuals().selection.stroke.color;
    let off = Color32::from_white_alpha(30);
    let bg = lerp_color(off, accent, t);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(12), bg);
    p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, Color32::from_white_alpha(if resp.hovered() { 60 } else { 30 })), StrokeKind::Inside);
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
    p.circle_filled(egui::pos2(x, rect.center().y), 8.5, Color32::WHITE);
    resp
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

pub fn slider(ui: &mut Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str, decimals: usize) -> Response {
    ui.add(egui::Slider::new(v, range).suffix(suffix).fixed_decimals(decimals))
}

/// Sélecteur à segments (choix exclusif).
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (v, label) in options.iter().rev() {
            let sel = *value == *v;
            let accent = ui.visuals().selection.stroke.color;
            let b = egui::Button::new(RichText::new(*label).color(if sel { Color32::WHITE } else { style::TEXT }))
                .fill(if sel { accent.gamma_multiply(0.75) } else { Color32::from_white_alpha(10) })
                .corner_radius(CornerRadius::same(9));
            if ui.add(b).clicked() && !sel {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

pub fn color_button(ui: &mut Ui, c: &mut Rgba) -> bool {
    let mut col = style::color(*c);
    let changed = ui.color_edit_button_srgba(&mut col).changed();
    if changed {
        *c = style::rgba(col);
    }
    ui.label(RichText::new(c.to_hex()).monospace().color(TEXT_DIM));
    changed
}

pub fn badge(ui: &mut Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(egui::Margin::symmetric(10, 3))
        .show(ui, |ui| ui.label(RichText::new(text).small().color(color)));
}

/// Grande valeur chiffrée avec son libellé.
pub fn stat(ui: &mut Ui, label: &str, value: &str, hint: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(RichText::new(label).small().color(TEXT_DIM));
        ui.label(RichText::new(value).font(bold(22.0)));
        if !hint.is_empty() {
            ui.label(RichText::new(hint).small().color(TEXT_DIM));
        }
    });
}

pub fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(TEXT_DIM));
}

pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    let accent = ui.visuals().selection.stroke.color;
    ui.add(egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(accent.gamma_multiply(0.8)).corner_radius(CornerRadius::same(10)))
}

pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(RichText::new(text).color(style::DANGER)).fill(style::DANGER.gamma_multiply(0.12)).corner_radius(CornerRadius::same(10)))
}

/// Mini-graphique de l'historique (RAM ou CPU).
pub fn sparkline(ui: &mut Ui, values: &[f32], max: f32, color: Color32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), Color32::from_black_alpha(50));
    if values.len() < 2 {
        p.text(rect.center(), egui::Align2::CENTER_CENTER, "Collecte des mesures…", FontId::proportional(12.0), TEXT_DIM);
        return;
    }
    let max = max.max(values.iter().cloned().fold(0.0, f32::max) * 1.15).max(0.001);
    let n = 90.0f32;
    let pts: Vec<egui::Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = rect.right() - (values.len() - 1 - i) as f32 / (n - 1.0) * rect.width();
            let y = rect.bottom() - 6.0 - (v / max).clamp(0.0, 1.0) * (rect.height() - 12.0);
            egui::pos2(x, y)
        })
        .collect();
    let mut fill = egui::Mesh::default();
    for (i, pt) in pts.iter().enumerate() {
        fill.colored_vertex(*pt, color.gamma_multiply(0.25));
        fill.colored_vertex(egui::pos2(pt.x, rect.bottom() - 2.0), color.gamma_multiply(0.0));
        if i > 0 {
            let k = (i * 2) as u32;
            fill.add_triangle(k - 2, k - 1, k);
            fill.add_triangle(k - 1, k, k + 1);
        }
    }
    p.add(egui::Shape::mesh(fill));
    p.add(egui::Shape::line(pts, Stroke::new(2.0, color)));
}
