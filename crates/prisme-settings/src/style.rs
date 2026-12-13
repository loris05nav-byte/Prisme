//! Identité visuelle de l'application de paramètres : sombre, verre, accent de l'utilisateur.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Visuals};
use prisme_core::Rgba;
use std::sync::Arc;

pub const BG_TOP: Color32 = Color32::from_rgb(0x0F, 0x12, 0x1A);
pub const BG_BOTTOM: Color32 = Color32::from_rgb(0x15, 0x11, 0x20);
pub const TEXT: Color32 = Color32::from_rgb(0xEE, 0xF1, 0xF7);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x9A, 0xA3, 0xB5);
pub const CARD: Color32 = Color32::from_rgba_premultiplied(18, 20, 28, 150);
pub const CARD_STROKE: Color32 = Color32::from_rgba_premultiplied(30, 32, 40, 40);
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x6B);
pub const OK: Color32 = Color32::from_rgb(0x4A, 0xDE, 0x9A);
pub const WARN: Color32 = Color32::from_rgb(0xFF, 0xC1, 0x5E);

pub fn color(c: Rgba) -> Color32 {
    let f = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(f(c.r), f(c.g), f(c.b), f(c.a))
}

pub fn rgba(c: Color32) -> Rgba {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Rgba::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0)
}

/// Polices : Segoe UI Variable / Segoe UI de Windows si présentes, plus la police d'icônes MDL2.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let read = |name: &str| std::fs::read(format!("{dir}\\{name}")).ok();
    if let Some(data) = read("SegUIVar.ttf").or_else(|| read("segoeui.ttf")) {
        fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(data)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    if let Some(data) = read("segoeuib.ttf").or_else(|| read("seguisb.ttf")) {
        fonts.font_data.insert("segoe-bold".into(), Arc::new(FontData::from_owned(data)));
        fonts.families.insert(FontFamily::Name("bold".into()), vec!["segoe-bold".into(), "segoe".into()]);
    } else {
        fonts.families.insert(FontFamily::Name("bold".into()), fonts.families[&FontFamily::Proportional].clone());
    }
    if let Some(data) = read("SegoeIcons.ttf").or_else(|| read("segmdl2.ttf")) {
        fonts.font_data.insert("icons".into(), Arc::new(FontData::from_owned(data)));
        fonts.families.insert(FontFamily::Name("icons".into()), vec!["icons".into()]);
    } else {
        fonts.families.insert(FontFamily::Name("icons".into()), fonts.families[&FontFamily::Proportional].clone());
    }
    ctx.set_fonts(fonts);
}

pub fn has_icon_font() -> bool {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    std::path::Path::new(&format!("{dir}\\Fonts\\segmdl2.ttf")).exists() || std::path::Path::new(&format!("{dir}\\Fonts\\SegoeIcons.ttf")).exists()
}

pub fn apply(ctx: &egui::Context, accent: Color32) {
    let mut v = Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = Color32::from_rgb(0x17, 0x1A, 0x24);
    v.window_stroke = Stroke::new(1.0, Color32::from_white_alpha(28));
    v.window_corner_radius = CornerRadius::same(16);
    v.extreme_bg_color = Color32::from_rgba_premultiplied(8, 10, 14, 180);
    v.faint_bg_color = Color32::from_white_alpha(6);
    v.selection.bg_fill = accent.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0, accent);
    v.hyperlink_color = accent;
    let r = CornerRadius::same(10);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_white_alpha(14));
    v.widgets.inactive.bg_fill = Color32::from_white_alpha(14);
    v.widgets.inactive.weak_bg_fill = Color32::from_white_alpha(12);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_white_alpha(18));
    v.widgets.hovered.bg_fill = Color32::from_white_alpha(26);
    v.widgets.hovered.weak_bg_fill = Color32::from_white_alpha(22);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, accent.gamma_multiply(0.7));
    v.widgets.active.bg_fill = accent.gamma_multiply(0.6);
    v.widgets.active.weak_bg_fill = accent.gamma_multiply(0.45);
    v.slider_trailing_fill = true;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(10.0, 10.0);
        s.spacing.button_padding = egui::vec2(14.0, 7.0);
        s.spacing.slider_width = 220.0;
        s.spacing.interact_size.y = 30.0;
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.5));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        s.text_styles.insert(egui::TextStyle::Heading, egui::FontId::new(26.0, FontFamily::Name("bold".into())));
    });
}

/// Fond : dégradé sombre et deux halos colorés qui donnent de la profondeur au verre des cartes.
pub fn paint_background(ui: &egui::Ui, accent: Color32) {
    let rect = ui.max_rect();
    let p = ui.painter();
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), BG_TOP);
    mesh.colored_vertex(rect.right_top(), BG_TOP);
    mesh.colored_vertex(rect.right_bottom(), BG_BOTTOM);
    mesh.colored_vertex(rect.left_bottom(), BG_BOTTOM);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
    halo(p, rect.right_top() + egui::vec2(-160.0, 120.0), 420.0, accent.gamma_multiply(0.22));
    halo(p, rect.left_bottom() + egui::vec2(380.0, -60.0), 360.0, Color32::from_rgb(0xB0, 0x5C, 0xFF).gamma_multiply(0.12));
}

/// Disque au bord fondu (dégradé radial approché par un éventail de triangles).
pub fn halo(p: &egui::Painter, c: egui::Pos2, r: f32, color: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, color);
    let n = 48;
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(c + egui::vec2(a.cos(), a.sin()) * r, Color32::TRANSPARENT);
    }
    for i in 1..=n as u32 {
        mesh.add_triangle(0, i, i + 1);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Icône de fenêtre : le prisme de Prisme, dessiné par calcul (aucune ressource externe).
pub fn app_icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    let (ax, ay, bx, by, cx, cy) = (32.0, 8.0, 7.0, 54.0, 57.0, 54.0);
    let sign = |px: f32, py: f32, x1: f32, y1: f32, x2: f32, y2: f32| (px - x2) * (y1 - y2) - (x1 - x2) * (py - y2);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let d1 = sign(px, py, ax, ay, bx, by);
            let d2 = sign(px, py, bx, by, cx, cy);
            let d3 = sign(px, py, cx, cy, ax, ay);
            let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
            let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
            if !(neg && pos) {
                let t = py / n as f32;
                let left = px < 32.0 + (py - 8.0) * 0.1;
                let (r, g, b) = if left { (200.0 - 80.0 * t, 215.0 - 60.0 * t, 255.0) } else { (124.0 - 40.0 * t, 156.0 - 50.0 * t, 255.0 - 30.0 * t) };
                let i = (y * n + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[r as u8, g as u8, b as u8, 255]);
            }
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}
