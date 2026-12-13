//! Aperçu interactif du dock : même moteur de mise en page que le vrai dock
//! (`prisme_core::layout`), donc tailles, espacements et agrandissement sont fidèles.
//! Le flou réel est fourni par Windows et ne peut pas être reproduit ici : il est suggéré.

use crate::style;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, pos2, vec2};
use prisme_core::{Config, Edge, Rgba, layout};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq)]
enum K {
    Start,
    App(usize),
    Sep,
    Clock,
    Settings,
}

/// Contour d'un rectangle arrondi (pour remplir avec des dégradés).
fn rounded_outline(r: Rect, radius: f32) -> Vec<Pos2> {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let mut pts = Vec::new();
    let corners = [
        (r.right() - radius, r.top() + radius, -90.0f32),
        (r.right() - radius, r.bottom() - radius, 0.0),
        (r.left() + radius, r.bottom() - radius, 90.0),
        (r.left() + radius, r.top() + radius, 180.0),
    ];
    for (cx, cy, start) in corners {
        for i in 0..=8 {
            let a = (start + i as f32 * 90.0 / 8.0).to_radians();
            pts.push(pos2(cx + a.cos() * radius, cy + a.sin() * radius));
        }
    }
    pts
}

/// Remplit un rectangle arrondi avec un dégradé vertical (haut → bas).
pub fn gradient_rr(p: &egui::Painter, r: Rect, radius: f32, top: Color32, bottom: Color32) {
    let pts = rounded_outline(r, radius);
    let mut mesh = egui::Mesh::default();
    let col = |y: f32| crate::widgets::lerp_color(top, bottom, ((y - r.top()) / r.height()).clamp(0.0, 1.0));
    mesh.colored_vertex(r.center(), col(r.center().y));
    for pt in &pts {
        mesh.colored_vertex(*pt, col(pt.y));
    }
    let n = pts.len() as u32;
    for i in 1..=n {
        mesh.add_triangle(0, i, if i == n { 1 } else { i + 1 });
    }
    p.add(egui::Shape::mesh(mesh));
}

pub fn dock_preview(ui: &mut Ui, cfg: &Config, icons: &HashMap<String, TextureHandle>, height: f32) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter_at(rect);
    // « Fond d'écran » de l'aperçu.
    gradient_rr(&p, rect, 14.0, Color32::from_rgb(0x2A, 0x3A, 0x6A), Color32::from_rgb(0x4A, 0x24, 0x52));
    style::halo(&p, rect.left_top() + vec2(rect.width() * 0.25, rect.height() * 0.3), rect.height() * 0.9, Color32::from_rgb(0xFF, 0x9A, 0x62).gamma_multiply(0.35));
    style::halo(&p, rect.right_bottom() - vec2(rect.width() * 0.2, rect.height() * 0.2), rect.height(), Color32::from_rgb(0x3E, 0xD6, 0xC8).gamma_multiply(0.25));

    let d = &cfg.dock;
    let a = &cfg.appearance;
    let mut kinds = Vec::new();
    if d.show_start_button {
        kinds.push(K::Start);
    }
    for i in 0..cfg.pinned.len().min(10) {
        kinds.push(K::App(i));
    }
    if d.show_clock || d.show_settings_button {
        kinds.push(K::Sep);
    }
    if d.show_clock {
        kinds.push(K::Clock);
    }
    if d.show_settings_button {
        kinds.push(K::Settings);
    }
    let vertical = d.edge.is_vertical();
    let avail_main = if vertical { rect.height() } else { rect.width() } - 40.0;
    let clock_len = if vertical { d.icon_size } else if d.clock_seconds { 74.0 } else { 56.0 };
    let slots: Vec<layout::Slot> = kinds
        .iter()
        .map(|k| match k {
            K::Sep => layout::Slot::Separator,
            K::Clock => layout::Slot::Fixed(clock_len),
            _ => layout::Slot::Icon,
        })
        .collect();
    let params = layout::Params { icon: d.icon_size, spacing: d.spacing, padding: d.padding, magnification: if a.animations { d.magnification } else { 1.0 }, target: 0.0 };
    let rest = layout::rest_length(&slots, &params);
    // Réduction si le dock ne tient pas dans l'aperçu.
    let avail_cross = if vertical { rect.width() } else { rect.height() };
    let k = (avail_main / rest).min((avail_cross * 0.45) / (d.icon_size + 2.0 * d.padding)).min(1.0);

    let main0 = if vertical { rect.top() } else { rect.left() };
    let center = main0 + (if vertical { rect.height() } else { rect.width() }) / 2.0;
    // Repère (u le long du bord, v depuis le bord vers l'intérieur) → écran de l'aperçu.
    let to = |u: f32, v: f32| -> Pos2 {
        match d.edge {
            Edge::Bottom => pos2(u, rect.bottom() - v),
            Edge::Top => pos2(u, rect.top() + v),
            Edge::Left => pos2(rect.left() + v, u),
            Edge::Right => pos2(rect.right() - v, u),
        }
    };
    let rect_of = |u0: f32, v0: f32, u1: f32, v1: f32| Rect::from_two_pos(to(u0, v0), to(u1, v1));

    let cursor = resp.hover_pos().map(|hp| {
        let u = if vertical { hp.y } else { hp.x };
        (u - (center - rest * k / 2.0)) / k
    });
    let l = layout::compute(&slots, &params, cursor, if cursor.is_some() { 1.0 } else { 0.0 });
    if cursor.is_some() {
        ui.ctx().request_repaint();
    }
    let len = l.length * k;
    let thick = l.thickness * k;
    let m = d.margin.min(30.0) * k + 6.0;
    let u0 = center - len / 2.0;
    let bar = rect_of(u0, m, u0 + len, m + thick);
    let radius = (a.corner_radius * k).min(thick / 2.0);

    // Ombre, verre, voile, contour.
    if a.shadow > 0.0 {
        let sh = egui::Shadow { offset: [0, 4], blur: (18.0 * a.shadow) as u8, spread: 0, color: Color32::from_black_alpha((120.0 * a.shadow) as u8) };
        p.add(sh.as_shape(bar, egui::CornerRadius::same(radius.min(255.0) as u8)));
    }
    let tint_alpha = if a.blur { a.opacity.max(0.3) * 0.85 + 0.12 } else { a.opacity.max(0.55) };
    // Le flou mélange les couleurs de l'arrière-plan : approximé en éclaircissant la teinte.
    let frosted = if a.blur { a.tint.lerp(Rgba::new(0.55, 0.5, 0.65, 1.0), 0.18) } else { a.tint };
    gradient_rr(&p, bar, radius, style::color(frosted.with_alpha(tint_alpha)), style::color(frosted.with_alpha(tint_alpha)));
    let i = a.glass_intensity;
    gradient_rr(&p, bar, radius, Color32::from_white_alpha((255.0 * 0.12 * (0.4 + i)) as u8), Color32::TRANSPARENT);
    if a.border_width > 0.0 {
        p.rect_stroke(bar, egui::CornerRadius::same(radius as u8), Stroke::new(a.border_width, Color32::from_white_alpha((255.0 * (0.18 + 0.4 * i)) as u8)), egui::StrokeKind::Inside);
    }

    let accent = style::color(a.accent);
    let text = style::color(a.text);
    let mut label: Option<(String, Pos2)> = None;
    for (idx, (kind, pl)) in kinds.iter().zip(&l.items).enumerate() {
        let uc = u0 + (pl.start + pl.len / 2.0) * k;
        let size = d.icon_size * pl.scale * k;
        let v0 = m + d.padding * k;
        let r = rect_of(uc - size / 2.0, v0, uc + size / 2.0, v0 + size);
        let hovered = cursor.is_some() && layout::hit(&l, cursor.unwrap()) == Some(idx);
        match kind {
            K::Sep => {
                let s = rect_of(uc - 0.5, m + d.padding * k * 1.2, uc + 0.5, m + thick - d.padding * k * 1.2);
                p.rect_filled(s, 0.0, text.gamma_multiply(0.25));
            }
            K::Clock => {
                let c = rect_of(u0 + pl.start * k, m, u0 + (pl.start + pl.len) * k, m + thick);
                p.text(c.center() - vec2(0.0, if vertical { 0.0 } else { 6.0 * k }), egui::Align2::CENTER_CENTER, if d.clock_seconds { "14:32:08" } else { "14:32" }, FontId::proportional(14.0 * k.max(0.7)), text);
                if !vertical {
                    p.text(c.center() + vec2(0.0, 9.0 * k), egui::Align2::CENTER_CENTER, "sam. 13 déc.", FontId::proportional(10.5 * k.max(0.7)), text.gamma_multiply(0.75));
                }
            }
            K::Start => {
                let c = r.center();
                let s = r.width() * 0.36;
                let tri = vec![pos2(c.x, c.y - s), pos2(c.x + s * 1.05, c.y + s * 0.75), pos2(c.x - s * 1.05, c.y + s * 0.75)];
                p.add(egui::Shape::convex_polygon(tri, accent, Stroke::new(1.0, Color32::from_white_alpha(120))));
                if hovered {
                    label = Some(("Démarrer".into(), r.center_top()));
                }
            }
            K::Settings => {
                p.rect_filled(r.shrink(size * 0.08), egui::CornerRadius::same((size * 0.28) as u8), text.gamma_multiply(0.1));
                p.text(r.center(), egui::Align2::CENTER_CENTER, "\u{E713}", crate::widgets::icon_font(size * 0.42), text);
                if hovered {
                    label = Some(("Paramètres de Prisme".into(), r.center_top()));
                }
            }
            K::App(i) => {
                let pin = &cfg.pinned[*i];
                let key = pin.icon.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| pin.path.clone());
                match icons.get(&key) {
                    Some(t) => {
                        p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        p.rect_filled(r.shrink(size * 0.06), egui::CornerRadius::same((size * 0.24) as u8), accent.gamma_multiply(0.6));
                        let ch = pin.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                        p.text(r.center(), egui::Align2::CENTER_CENTER, ch, FontId::proportional(size * 0.45), Color32::WHITE);
                    }
                }
                // Indicateur d'exemple sur la première application (application au premier plan).
                if *i == 0 {
                    let dv = m + d.padding * k * 0.42;
                    let dot = rect_of(uc - 6.0 * k, dv - 1.1 * k, uc + 6.0 * k, dv + 1.1 * k);
                    p.rect_filled(dot.expand(0.5), 2.0, accent);
                }
                if hovered {
                    label = Some((pin.name.clone(), r.center_top()));
                }
            }
        }
    }
    if let Some((t, at)) = label {
        if !vertical && d.edge == Edge::Bottom {
            let galley = p.layout_no_wrap(t, FontId::proportional(12.5), text);
            let lr = Rect::from_center_size(at - vec2(0.0, 20.0), galley.size() + vec2(20.0, 10.0));
            gradient_rr(&p, lr, lr.height() / 2.0, style::color(a.tint.with_alpha(0.92)), style::color(a.tint.with_alpha(0.92)));
            p.rect_stroke(lr, egui::CornerRadius::same((lr.height() / 2.0) as u8), Stroke::new(1.0, Color32::from_white_alpha(60)), egui::StrokeKind::Inside);
            p.galley(lr.center() - galley.size() / 2.0, galley, text);
        }
    }
    let _ = resp;
}
