//! Un dock = un écran. Deux fenêtres :
//! - `backdrop` : la forme exacte de la barre, dont le fond (flou acrylique) est fourni par DWM ;
//! - `content` : surface DirectComposition transparente où Prisme dessine reflets, contour et icônes.
//!
//! Rien n'est dessiné tant que rien ne change : une image n'est produite qu'en réponse à un
//! événement (souris, fenêtre ouverte, minute qui passe) ou pendant une animation.

use crate::geom::Frame;
use crate::items::{IconSrc, Item, Kind};
use prisme_core::{Config, Edge, Effective, Rgba, Visibility, anim::{Smooth, Spring}, layout};
use prisme_render::{GlassStyle, Gpu, IconCache, Painter, RectF, Surface, text_format, text_format_leading};
use prisme_win::{accent, accent::Backdrop, icons, media::MediaInfo, monitors::Monitor, windows_list};
use std::time::Instant;
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{DirectWrite::*, Gdi::CreateRectRgn, Gdi::CreateRoundRectRgn, Gdi::RDW_ERASE, Gdi::RDW_ERASENOW, Gdi::RDW_INVALIDATE, Gdi::RDW_UPDATENOW, Gdi::RedrawWindow, Gdi::SetWindowRgn},
    UI::WindowsAndMessaging::*,
};
use windows::core::{Interface, Result};

pub const TIMER_ANIM: usize = 1;
pub const TIMER_HIDE: usize = 2;

pub struct Fonts {
    pub label: IDWriteTextFormat,
    pub clock: IDWriteTextFormat,
    pub date: IDWriteTextFormat,
    pub glyph: IDWriteTextFormat,
    pub initial: IDWriteTextFormat,
    pub media_title: IDWriteTextFormat,
    pub media_artist: IDWriteTextFormat,
    pub media_glyph: IDWriteTextFormat,
    pub status: IDWriteTextFormat,
}

/// Place de chaque icône d'état le long de la barre.
const STATUS_W: f32 = 24.0;

/// Zones cliquables du lecteur de musique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaPart {
    Prev,
    Cover,
    Next,
    Title,
    Repeat,
}

pub struct Drag {
    pub item: usize,
    pub pin: usize,
    pub u: f32,
}

pub struct Dock {
    pub monitor: Monitor,
    pub eff: Effective,
    pub content: HWND,
    pub backdrop: HWND,
    pub items: Vec<Item>,
    surface: Option<Surface>,
    fonts: Option<Fonts>,
    frame: Frame,
    scale: f32,
    influence: Smooth,
    reveal: Smooth,
    /// 0 = barre collée au bord, 1 = barre flottante (application ouverte).
    float: Smooth,
    /// Décalage animé de chaque élément le long du bord (glisser-déposer).
    shifts: Vec<Smooth>,
    ghosts: Vec<Ghost>,
    /// Éléments de l'image précédente (détection des arrivées et départs).
    last_ids: Vec<String>,
    /// Niveau du son (0..1) : le halo du lecteur bat à ce rythme.
    pub beat: f32,
    /// Repère d'insertion du glisser : position le long du bord, apparition (0..1), horloge de pulsation.
    marker: Smooth,
    marker_on: Smooth,
    pulse_t: f32,
    /// Passages consécutifs de la souris loin du bord et du dock (masquage automatique).
    away: u32,
    bounces: Vec<(String, f32)>,
    /// États animés de chaque élément, par identité (survivent aux reconstructions de la liste).
    fx: std::collections::HashMap<String, Fx>,
    pub cursor: Option<(f32, f32)>,
    pub hover: Option<usize>,
    /// Icône d'appli survolée : (élément, milieu du bord de la barre au-dessus, écran) pour l'aperçu.
    /// Écrit pendant la peinture (qui ne prend `self` qu'en lecture).
    pub anchor: std::cell::Cell<Option<(usize, f32, f32)>>,
    /// Icône de cette appli survolée, à l'écran : cible de l'effet aspirateur.
    /// Icône de chaque appli à l'écran, à la dernière image : cible de l'effet aspirateur.
    pub icon_boxes: std::cell::RefCell<Vec<(usize, RectF)>>,
    /// Un aperçu de fenêtres est affiché pour ce dock : pas de bulle de nom en plus.
    pub preview_on: bool,
    pub press: Option<(usize, f32)>,
    pub drag: Option<Drag>,
    expanded: bool,
    win: RECT,
    /// Zone interactive (écran) : la région de la fenêtre de contenu, qui elle ne change pas de taille.
    hit: RECT,
    bar: RECT,
    bar_radius: i32,
    backdrop_hidden: bool,
    last_tick: Instant,
    timer_on: bool,
    pub tracking: bool,
    pub fullscreen: bool,
    pub appbar: bool,
    pub reserved: i32,
    backdrop_ok: bool,
    pub menu_open: bool,
    /// Média en cours (lecteur de musique), fourni par l'application.
    pub media: Option<MediaInfo>,
    /// Réseau, volume et batterie (icônes d'état), fourni par l'application.
    pub status: prisme_win::quick::Status,
    /// Couleur de la pochette dans le verre : rouge, vert, bleu, intensité (fondu entre morceaux).
    tint: [Smooth; 4],
}

/// Animations propres à une icône.
#[derive(Clone)]
struct Fx {
    /// Survol : halo, légère montée et bulle de nom.
    hover: Spring,
    /// Appui : l'icône s'enfonce puis rebondit.
    press: Spring,
    /// Apparition d'une nouvelle icône.
    appear: Spring,
    /// Application ouverte (points) et au premier plan (pastille).
    open: Smooth,
    active: Smooth,
    /// Décalage le long du bord : une appli arrive ou part, les voisines glissent à leur place.
    slide: Spring,
    /// Centre au repos (sans agrandissement) à l'image précédente.
    rest: f32,
    /// Icône d'une appli, pour son animation de départ.
    icon: Option<String>,
}

impl Fx {
    fn new(appear: f32) -> Self {
        Fx {
            hover: Spring::new(0.0, 260.0, 20.0),
            press: Spring::new(0.0, 520.0, 26.0),
            appear: Spring::new(appear, 170.0, 15.0),
            open: Smooth::new(0.0, 12.0),
            active: Smooth::new(0.0, 14.0),
            slide: Spring::new(0.0, 230.0, 25.0),
            rest: f32::NAN,
            icon: None,
        }
    }

    fn step(&mut self, dt: f32, speed: f32) -> bool {
        let a = self.hover.step(dt, speed);
        let b = self.press.step(dt, speed);
        let c = self.appear.step(dt, speed);
        let d = self.open.step(dt, speed);
        let e = self.slide.step(dt, speed);
        self.active.step(dt, speed) | a | b | c | d | e
    }
}

/// Appli qui vient de quitter le dock : elle rétrécit et s'efface à sa dernière place.
struct Ghost {
    icon: String,
    u: f32,
    t: Smooth,
}

/// Paramètres visuels communs, dérivés de la configuration.
#[derive(Clone)]
pub struct Look {
    pub glass: GlassStyle,
    pub text: Rgba,
    pub radius: f32,
    pub speed: f32,
    pub light: bool,
    pub win11: bool,
    pub clock_seconds: bool,
    pub english: bool,
    pub visibility: Visibility,
    pub spacing: f32,
    pub padding: f32,
    pub margin: f32,
    pub full_width: bool,
    pub align: prisme_core::Align,
    pub float_margin: f32,
    pub float_radius: f32,
    pub float_opacity: f32,
    pub float_width: f32,
    pub float_autohide: bool,
    pub float_when: prisme_core::FloatWhen,
    pub media_title: bool,
    pub media_source: bool,
    pub media_width: f32,
    pub media_tint: f32,
    /// Part de la pleine largeur occupée par la barre (1 = d'un bord à l'autre, 0 = juste le contenu).
    pub fill: f32,
}

impl Look {
    pub fn new(c: &Config, eff: &Effective, win11: bool) -> Self {
        let a = &c.appearance;
        let light = a.tint.luminance() > 0.55;
        Look {
            glass: GlassStyle {
                tint: a.tint,
                accent: a.accent,
                opacity: a.opacity,
                intensity: a.glass_intensity,
                border: a.border_width,
                highlights: eff.highlights,
                fill_base: false,
                fill_exact: false,
                light_theme: light,
            },
            text: a.text,
            radius: a.corner_radius,
            speed: a.animation_speed,
            light,
            win11,
            clock_seconds: c.dock.clock_seconds,
            english: c.general.language == prisme_core::Language::En,
            visibility: c.dock.visibility,
            spacing: c.dock.spacing,
            padding: c.dock.padding,
            margin: c.dock.margin,
            full_width: c.dock.full_width,
            align: c.dock.align,
            float_margin: c.dock.float_margin,
            float_radius: c.dock.float_radius,
            float_opacity: c.dock.float_opacity,
            float_width: c.dock.float_width,
            // Espace réservé : la barre ne recouvre plus rien, inutile de la cacher.
            // Le masquage n'a de sens que si la barre flotte au-dessus des applications ouvertes.
            float_autohide: c.dock.float_autohide && !c.dock.reserves() && c.dock.float_when == prisme_core::FloatWhen::AppOpen,
            float_when: c.dock.float_when,
            media_title: c.dock.media_title,
            media_source: c.dock.media_source,
            media_width: c.dock.media_width,
            media_tint: c.dock.media_tint,
            fill: 1.0,
        }
    }
}

impl Dock {
    pub fn new(monitor: Monitor, eff: Effective, content: HWND, backdrop: HWND) -> Self {
        let scale = monitor.scale();
        Dock {
            frame: Frame { edge: eff.edge, area: monitor.work },
            monitor,
            eff,
            content,
            backdrop,
            items: Vec::new(),
            surface: None,
            fonts: None,
            anchor: std::cell::Cell::new(None),
            icon_boxes: Default::default(),
            preview_on: false,
            scale,
            influence: Smooth::new(0.0, 14.0),
            reveal: Smooth::new(1.0, 18.0),
            float: Smooth::new(0.0, 9.0),
            shifts: Vec::new(),
            ghosts: Vec::new(),
            last_ids: Vec::new(),
            beat: 0.0,
            marker: Smooth::new(0.0, 22.0),
            marker_on: Smooth::new(0.0, 14.0),
            pulse_t: 0.0,
            away: 0,
            bounces: Vec::new(),
            fx: std::collections::HashMap::new(),
            cursor: None,
            hover: None,
            press: None,
            drag: None,
            expanded: false,
            win: RECT::default(),
            hit: RECT::default(),
            bar: RECT::default(),
            bar_radius: -1,
            backdrop_hidden: false,
            last_tick: Instant::now(),
            timer_on: false,
            tracking: false,
            fullscreen: false,
            appbar: false,
            reserved: 0,
            backdrop_ok: false,
            menu_open: false,
            media: None,
            status: Default::default(),
            tint: [Smooth::new(0.0, 5.0); 4],
        }
    }

    pub fn edge(&self) -> Edge {
        self.eff.edge
    }

    /// Mélange l'apparence normale et l'apparence flottante selon l'avancement de la transition.
    pub fn floated(&self, mut look: Look) -> Look {
        if self.float.target > 0.5 && look.float_autohide {
            look.visibility = Visibility::AutoHide;
        }
        let t = self.float.value;
        if t > 0.0 {
            let mix = |a: f32, b: f32| a + (b - a) * t;
            look.margin = mix(look.margin, look.float_margin);
            look.radius = mix(look.radius, look.float_radius);
            look.glass.opacity = mix(look.glass.opacity, look.float_opacity);
            look.fill = mix(1.0, look.float_width);
        }
        look
    }

    /// Démarre la transition vers la barre flottante (`true`) ou collée au bord.
    /// `autohide` : la barre flottante se cache ensuite sous le bord (réveil à la souris).
    pub fn set_floating(&mut self, on: bool, autohide: bool) {
        // Plus de masquage (mode changé, ou barre redevenue plate) : la barre doit être visible.
        if !(on && autohide) && self.reveal.target < 1.0 && !self.fullscreen {
            self.reveal.set(1.0);
            self.kick();
        }
        let target = if on { 1.0 } else { 0.0 };
        if self.float.target != target {
            self.float.set(target);
            if !self.eff.animations {
                self.float.jump(target);
            }
            if on && autohide && self.cursor.is_none() {
                // Laisse voir la transition, puis la barre glisse hors de l'écran.
                unsafe {
                    SetTimer(Some(self.content), TIMER_HIDE, 450, None);
                }
            } else if !on {
                self.reveal.set(1.0);
                if !self.eff.animations {
                    self.reveal.jump(1.0);
                }
            }
            self.kick();
        }
    }

    // ------------------------------------------------------------------ géométrie

    fn params(&self, look: &Look) -> layout::Params {
        let s = self.scale;
        let (b0, b1) = self.bar_span(look, 0.0);
        let target = if look.full_width { b1 - b0 } else { 0.0 };
        layout::Params { icon: self.eff.icon_size * s, spacing: look.spacing * s, padding: look.padding * s, magnification: self.max_magnification(look), target }
    }

    /// Agrandissement au survol plafonné pour que l'icône reste dans la barre
    /// (2 px de marge en haut et en bas).
    fn max_magnification(&self, look: &Look) -> f32 {
        let icon = self.eff.icon_size;
        let fit = (icon + 2.0 * look.padding - 4.0) / icon;
        self.eff.magnification.min(fit.max(1.0))
    }

    fn slots(&self, look: &Look) -> Vec<layout::Slot> {
        let icon = self.eff.icon_size * self.scale;
        let clock_len = if self.edge().is_vertical() {
            icon
        } else {
            (if look.clock_seconds { 74.0 } else { 56.0 }) * self.scale
        };
        self.items
            .iter()
            .map(|it| match it.kind {
                Kind::Separator => layout::Slot::Separator,
                Kind::Spacer => layout::Slot::Flex,
                Kind::Clock => layout::Slot::Fixed(clock_len),
                Kind::Status => layout::Slot::Fixed((crate::items::status_glyphs(&self.status).len() as f32 * STATUS_W + 14.0) * self.scale),
                Kind::Media => layout::Slot::Fixed(self.media_parts(look).1),
                _ => layout::Slot::Icon,
            })
            .collect()
    }

    /// Découpage du lecteur le long de la barre : (zone, début, fin) depuis le début de son
    /// emplacement, et longueur totale. ⏮ [pochette] ⏭ titre ⟲.
    fn media_parts(&self, look: &Look) -> (Vec<(MediaPart, f32, f32)>, f32) {
        let s = self.scale;
        let icon = self.eff.icon_size * s;
        let (bw, cover, gap) = (icon * 0.62, icon * 0.86, 6.0 * s);
        let mut parts = Vec::with_capacity(5);
        let mut u = gap;
        let mut put = |part: MediaPart, len: f32, after: f32, u: &mut f32| {
            parts.push((part, *u, *u + len));
            *u += len + after;
        };
        put(MediaPart::Prev, bw, gap * 0.5, &mut u);
        put(MediaPart::Cover, cover, gap * 0.5, &mut u);
        put(MediaPart::Next, bw, gap, &mut u);
        if look.media_title {
            put(MediaPart::Title, look.media_width * s, gap * 0.5, &mut u);
        }
        put(MediaPart::Repeat, bw, gap, &mut u);
        (parts, u)
    }

    /// Zone du lecteur sous la position `u` (repère dock), pour l'élément `idx`.
    pub fn media_part(&self, look: &Look, idx: usize, u: f32) -> Option<MediaPart> {
        let l = self.layout(look);
        let start = self.items_origin(look, l.length) + l.items.get(idx)?.start;
        let (parts, _) = self.media_parts(look);
        parts.into_iter().find(|&(_, a, b)| u - start >= a - 3.0 && u - start <= b + 3.0).map(|(p, _, _)| p)
    }

    fn center(&self) -> f32 {
        self.frame.main_len() / 2.0
    }

    /// Début et fin de la barre de verre le long du bord (centrée, ou d'un bord à l'autre).
    fn bar_span(&self, look: &Look, length: f32) -> (f32, f32) {
        let c = self.center();
        let full = self.frame.main_len() - 2.0 * look.margin * self.scale;
        let len = if look.full_width { (full * look.fill).max(length) } else { length };
        (c - len / 2.0, c + len / 2.0)
    }

    /// Début du premier élément le long du bord, selon l'alignement choisi.
    fn items_origin(&self, look: &Look, length: f32) -> f32 {
        let (b0, b1) = self.bar_span(look, length);
        match look.align {
            prisme_core::Align::Left if look.full_width => b0,
            prisme_core::Align::Right if look.full_width => b1 - length,
            _ => self.center() - length / 2.0,
        }
    }

    fn shadow_margin(&self) -> f32 {
        if self.eff.shadow > 0.0 { 16.0 * self.scale } else { 3.0 * self.scale }
    }

    fn overflow(&self, look: &Look) -> f32 {
        let s = self.scale;
        let icon = self.eff.icon_size * s;
        let grow = icon * (self.eff.magnification - 1.0);
        let _ = look;
        if self.edge().is_vertical() { grow + 260.0 * s } else { grow + 44.0 * s }
    }

    /// Décalage vers l'extérieur de l'écran (masquage automatique), en pixels.
    fn hide_shift(&self, look: &Look, thickness: f32) -> f32 {
        let m = look.margin * self.scale;
        ((1.0 - self.reveal.value) * (m + thickness + self.shadow_margin() - 2.0)).max(0.0)
    }

    fn cursor_rest(&self, look: &Look, rest_len: f32) -> Option<f32> {
        let _ = look;
        self.cursor.map(|(u, _)| u - self.items_origin(look, rest_len))
    }

    pub fn layout(&self, look: &Look) -> layout::Layout {
        let slots = self.slots(look);
        let p = self.params(look);
        let rest = layout::rest_length(&slots, &p);
        let mut l = layout::compute(&slots, &p, self.cursor_rest(look, rest), self.influence.value);
        // Pendant un glisser-déposer, pas d'agrandissement : l'utilisateur vise un emplacement.
        if self.drag.is_some() {
            l = layout::compute(&slots, &p, None, 0.0);
        }
        l
    }

    /// Calcule la zone d'ancrage : zone de travail de l'écran, sans compter l'espace
    /// que Prisme se réserve lui-même.
    pub fn refresh_area(&mut self) {
        if let Some(m) = prisme_win::monitors::info(self.monitor.hmonitor()) {
            self.monitor = m;
        }
        self.scale = self.monitor.scale();
        let mut a = self.monitor.work;
        if self.reserved > 0 {
            match self.edge() {
                Edge::Bottom => a.bottom = (a.bottom + self.reserved).min(self.monitor.rect.bottom),
                Edge::Top => a.top = (a.top - self.reserved).max(self.monitor.rect.top),
                Edge::Left => a.left = (a.left - self.reserved).max(self.monitor.rect.left),
                Edge::Right => a.right = (a.right + self.reserved).min(self.monitor.rect.right),
            }
        }
        self.frame = Frame { edge: self.edge(), area: a };
    }

    /// Épaisseur à réserver (barre + marge), en pixels physiques.
    pub fn reserve_thickness(&self, look: &Look) -> i32 {
        let p = self.params(look);
        // La barre flottante remonte de son écart : la bande réservée doit la contenir aussi,
        // sinon elle recouvre le bas des fenêtres agrandies.
        let m = if look.float_when == prisme_core::FloatWhen::AppOpen { look.margin.max(look.float_margin) } else { look.margin };
        (m * self.scale + p.icon + 2.0 * p.padding).ceil() as i32
    }

    /// Rectangle de la fenêtre de contenu dans le repère dock (u0, v0, u1, v1).
    fn window_span(&self, look: &Look, rest_len: f32, thickness: f32) -> (f32, f32, f32, f32) {
        let s = self.scale;
        let sm = self.shadow_margin();
        let m = look.margin * s;
        let c = self.center();
        let shift = self.hide_shift(look, thickness);
        let (len, top) = if self.expanded {
            let icon = self.eff.icon_size * s;
            let extra = (icon * (self.eff.magnification - 1.0) * 2.6).max(if self.edge().is_vertical() { 0.0 } else { 220.0 * s });
            ((rest_len + extra).min(self.frame.main_len() - 2.0 * sm), m + thickness + self.overflow(look) + sm)
        } else {
            (rest_len, m + thickness + sm)
        };
        let (b0, b1) = self.bar_span(look, rest_len);
        let len = len.max(b1 - b0);
        let mut u0 = (c - len / 2.0 - sm).floor();
        let mut u1 = (c + len / 2.0 + sm).ceil();
        if look.full_width {
            // Pas de débordement sur l'écran voisin : l'ombre est coupée aux bords.
            (u0, u1) = (u0.max(0.0), u1.min(self.frame.main_len()));
        }
        let v0 = (m - sm).max(0.0) - shift;
        (u0, v0.floor(), u1, (top - shift).ceil())
    }

    /// Rectangle fixe de la fenêtre de contenu (repère dock) : tout le bord, à la hauteur du dock
    /// agrandi. Elle ne fait que se déplacer (masquage) : la redimensionner afficherait, le temps
    /// d'une image, l'ancienne image calée en haut de la fenêtre (reflet parasite au survol).
    fn window_bounds(&self, look: &Look, thickness: f32) -> (f32, f32, f32, f32) {
        let sm = self.shadow_margin();
        let m = look.margin * self.scale;
        let v0 = (m - sm).max(0.0);
        let h = (m + thickness + self.overflow(look) + sm - v0).ceil();
        let v0 = (v0 - self.hide_shift(look, thickness)).floor();
        (0.0, v0, self.frame.main_len().floor(), v0 + h)
    }

    // ------------------------------------------------------------------ apparence

    pub fn apply_backdrop(&mut self, config: &Config) {
        let a = &config.appearance;
        let kind = match self.eff.quality {
            prisme_core::Quality::Ultra | prisme_core::Quality::High if self.eff.blur => Backdrop::Acrylic,
            prisme_core::Quality::Medium if self.eff.blur => Backdrop::Blur,
            _ => Backdrop::Tint,
        };
        // Le flou acrylique exige une teinte non totalement transparente.
        let alpha = if kind == Backdrop::Tint { a.opacity.max(0.55) } else { a.opacity.max(0.02) };
        let tint = a.tint.with_alpha(alpha).to_abgr_u32();
        self.backdrop_ok = accent::apply(self.backdrop, kind, tint);
    }

    fn ensure_fonts(&mut self, gpu: &Gpu, look: &Look) -> Result<()> {
        if self.fonts.is_some() {
            return Ok(());
        }
        let s = self.scale;
        let ui = if look.win11 { "Segoe UI Variable Text" } else { "Segoe UI" };
        let display = if look.win11 { "Segoe UI Variable Display" } else { "Segoe UI" };
        let glyphs = if look.win11 { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
        let icon = self.eff.icon_size * s;
        let vertical = self.edge().is_vertical();
        self.fonts = Some(Fonts {
            label: text_format(gpu, ui, 12.5 * s, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            clock: text_format(gpu, display, if vertical { 12.0 * s } else { 14.0 * s }, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            date: text_format(gpu, ui, 10.5 * s, DWRITE_FONT_WEIGHT_NORMAL)?,
            glyph: text_format(gpu, glyphs, icon * 0.42, DWRITE_FONT_WEIGHT_NORMAL)?,
            initial: text_format(gpu, display, icon * 0.45, DWRITE_FONT_WEIGHT_BOLD)?,
            media_title: text_format_leading(gpu, display, 12.5 * s, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            media_artist: text_format_leading(gpu, ui, 10.5 * s, DWRITE_FONT_WEIGHT_NORMAL)?,
            media_glyph: text_format(gpu, glyphs, icon * 0.32, DWRITE_FONT_WEIGHT_NORMAL)?,
            status: text_format(gpu, glyphs, 15.0 * s, DWRITE_FONT_WEIGHT_NORMAL)?,
        });
        Ok(())
    }

    pub fn reset_fonts(&mut self) {
        self.fonts = None;
    }

    pub fn drop_surface(&mut self) {
        self.surface = None;
    }

    // ------------------------------------------------------------------ icônes

    pub fn icon_px(&self) -> u32 {
        ((self.eff.icon_size * self.scale * self.eff.magnification).ceil() as u32).clamp(16, 256)
    }

    pub fn ensure_icons(&self, gpu: &Gpu, cache: &mut IconCache) {
        let px = self.icon_px();
        for it in &self.items {
            let Some(key) = it.icon_key() else { continue };
            let k = format!("{key}@{px}");
            if cache.contains(&k) || cache.failed(&k) {
                continue;
            }
            let img = match &it.icon {
                IconSrc::Path(p) => icons::from_path(p, px).or_else(|| it.windows.first().and_then(|w| windows_list::window_icon(w.handle())).and_then(|h| icons::from_hicon(h, px.min(64)))),
                IconSrc::Window(h) => windows_list::window_icon(HWND(*h as _)).and_then(|h| icons::from_hicon(h, px.min(64))),
                IconSrc::None => None,
            };
            match img.and_then(|img| gpu.bitmap(img.width, img.height, &img.pixels).ok()) {
                Some(bmp) => cache.insert(k, bmp),
                // Échec mémorisé : pas de nouvelle tentative à chaque événement.
                None => cache.mark_failed(k),
            }
        }
    }

    // ------------------------------------------------------------------ animation

    pub fn bounce(&mut self, item: usize) {
        if !self.eff.animations {
            return;
        }
        if let Some(it) = self.items.get(item) {
            let id = it.identity();
            self.bounces.retain(|(k, _)| *k != id);
            self.bounces.push((id, 0.0));
            self.kick();
        }
    }

    /// Démarre la minuterie d'animation si elle ne tourne pas déjà.
    pub fn kick(&mut self) {
        if !self.timer_on {
            self.timer_on = true;
            self.last_tick = Instant::now();
            // Les minuteries Windows tombent par pas de 15,6 ms : demander 16 ms en donne 31
            // (≈ 32 images/s). On demande un peu moins pour tenir la cadence voulue.
            let ms = (1000 / self.eff.max_fps.max(15)).saturating_sub(6).max(10);
            unsafe {
                SetTimer(Some(self.content), TIMER_ANIM, ms, None);
            }
        }
    }

    fn stop_timer(&mut self) {
        if self.timer_on {
            self.timer_on = false;
            unsafe {
                let _ = KillTimer(Some(self.content), TIMER_ANIM);
            }
        }
    }

    /// Avance les animations. Renvoie `true` s'il faut continuer.
    pub fn step(&mut self, look: &Look) -> bool {
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32().min(0.1);
        self.last_tick = now;
        let speed = if self.eff.animations { look.speed } else { 1000.0 };
        let mut busy = self.influence.step(dt, speed);
        for sh in &mut self.shifts {
            busy |= sh.step(dt, speed);
        }
        // Repère d'insertion : glisse d'un emplacement à l'autre et pulse tant qu'on glisse.
        let target = self.drag.as_ref().and(self.marker_target(look));
        if let Some(u) = target {
            if self.marker_on.value < 0.02 {
                self.marker.jump(u); // apparaît sur place, sans traverser le dock
            }
            self.marker.set(u);
        }
        self.marker_on.set(if target.is_some() { 1.0 } else { 0.0 });
        busy |= self.marker.step(dt, speed);
        busy |= self.marker_on.step(dt, speed);
        if self.drag.is_some() {
            self.pulse_t += dt;
            busy = true;
        }
        busy |= self.reveal.step(dt, speed);
        busy |= self.float.step(dt, speed);
        for t in &mut self.tint {
            busy |= t.step(dt, speed);
        }
        for f in self.fx.values_mut() {
            busy |= f.step(dt, speed);
        }
        for g in &mut self.ghosts {
            busy |= g.t.step(dt, speed);
        }
        self.ghosts.retain(|g| g.t.value > 0.02);
        for b in &mut self.bounces {
            b.1 += dt * look.speed;
        }
        self.bounces.retain(|b| b.1 < 0.9);
        busy |= !self.bounces.is_empty();
        if !busy {
            self.stop_timer();
            // Fin de l'animation de sortie : la fenêtre reprend sa taille minimale
            // pour ne pas gêner les clics autour du dock.
            if self.expanded && self.cursor.is_none() && self.influence.value == 0.0 {
                self.expanded = false;
                return true; // une dernière image pour appliquer la nouvelle taille
            }
        }
        busy
    }

    pub fn set_cursor(&mut self, pos: Option<(f32, f32)>, look: &Look) {
        let entering = self.cursor.is_none() && pos.is_some();
        self.cursor = pos;
        if entering {
            self.expanded = true;
            unsafe {
                let _ = KillTimer(Some(self.content), TIMER_HIDE);
            }
        }
        self.influence.set(if pos.is_some() { 1.0 } else { 0.0 });
        if pos.is_some() {
            self.reveal.set(1.0);
        } else if look.visibility == Visibility::AutoHide && !self.menu_open {
            unsafe {
                SetTimer(Some(self.content), TIMER_HIDE, 650, None);
            }
        }
        if !self.eff.animations {
            self.influence.jump(self.influence.target);
            self.reveal.jump(self.reveal.target);
        }
        self.kick();
    }

    /// Masquage automatique : appelé ~16 fois par seconde avec la position de la souris
    /// (pixels écran). Toute la longueur du bord réveille la barre, pas seulement la zone sous
    /// elle ; elle reste tant que la souris est sur elle ou contre le bord.
    pub fn edge_poll(&mut self, look: &Look, x: i32, y: i32) {
        if look.visibility != Visibility::AutoHide || self.fullscreen {
            self.away = 0;
            return;
        }
        let m = self.monitor.rect;
        let on_screen = x >= m.left && x < m.right && y >= m.top && y < m.bottom;
        let at_edge = on_screen
            && match self.edge() {
                Edge::Bottom => y >= m.bottom - 1,
                Edge::Top => y <= m.top,
                Edge::Left => x <= m.left,
                Edge::Right => x >= m.right - 1,
            };
        let w = self.hit;
        let over = x >= w.left && x < w.right && y >= w.top && y < w.bottom && !self.is_hidden();
        if at_edge || over || self.cursor.is_some() || self.menu_open || self.drag.is_some() {
            self.away = 0;
            if at_edge {
                // Souris contre le bord : annule un masquage programmé à la sortie du dock.
                unsafe {
                    let _ = KillTimer(Some(self.content), TIMER_HIDE);
                }
            }
            if at_edge && self.reveal.target < 1.0 {
                self.reveal.set(1.0);
                if !self.eff.animations {
                    self.reveal.jump(1.0);
                }
                self.kick();
            }
        } else if self.reveal.target > 0.0 {
            self.away += 1;
            if self.away >= 8 {
                self.away = 0;
                self.hide_now(look);
            }
        }
    }

    pub fn hide_now(&mut self, look: &Look) {
        if look.visibility == Visibility::AutoHide && self.cursor.is_none() && !self.menu_open {
            self.reveal.set(0.0);
            if !self.eff.animations {
                self.reveal.jump(0.0);
            }
            self.kick();
        }
    }

    pub fn init_visibility(&mut self, look: &Look) {
        let v = if look.visibility == Visibility::AutoHide { 0.0 } else { 1.0 };
        self.reveal.jump(v);
    }

    // ------------------------------------------------------------------ souris

    /// Convertit un point client de la fenêtre de contenu en repère dock.
    pub fn client_to_dock(&self, x: i32, y: i32) -> (f32, f32) {
        self.frame.from_screen((self.win.left + x) as f32, (self.win.top + y) as f32)
    }

    /// Indice de l'élément sous le point (repère dock), et `true` si le point est dans la zone active.
    pub fn hit(&self, look: &Look, u: f32, v: f32) -> (Option<usize>, bool) {
        let l = self.layout(look);
        let s = self.scale;
        let m = look.margin * s;
        let shift = self.hide_shift(look, l.thickness);
        let u0 = self.items_origin(look, l.length);
        let icon = self.eff.icon_size * s;
        let grow = if self.expanded { icon * (self.max_magnification(look) - 1.0) } else { 0.0 };
        let slack = 6.0 * s;
        let inside = u >= u0 - slack && u <= u0 + l.length + slack && v <= m + l.thickness + grow - shift + slack;
        if !inside {
            return (None, false);
        }
        let idx = layout::hit(&l, u - u0).filter(|&i| !matches!(self.items[i].kind, Kind::Separator | Kind::Spacer));
        (idx, true)
    }

    /// Emplacement d'insertion parmi les épinglés pendant un glisser.
    pub fn drop_slot(&self, look: &Look, u: f32) -> Option<usize> {
        let l = self.layout(look);
        let u0 = self.items_origin(look, l.length);
        let pins: Vec<(usize, &layout::Placed)> = self.items.iter().zip(&l.items).filter_map(|(it, p)| it.pin.map(|i| (i, p))).collect();
        if pins.is_empty() {
            return None;
        }
        for (i, p) in &pins {
            if u < u0 + p.start + p.len / 2.0 {
                return Some(*i);
            }
        }
        Some(pins.last().map(|(i, _)| i + 1).unwrap_or(0))
    }

    /// Position (le long du bord, repère dock) du repère d'insertion pour le glisser en cours.
    fn marker_target(&self, look: &Look) -> Option<f32> {
        let slot = self.drop_slot(look, self.drag.as_ref()?.u)?;
        let l = self.layout(look);
        let u0 = self.items_origin(look, l.length);
        let half_gap = look.spacing * self.scale / 2.0;
        let mut at = None;
        for (it, pl) in self.items.iter().zip(&l.items) {
            if it.pin == Some(slot) {
                return Some(u0 + pl.start - half_gap);
            }
            if it.pin == Some(slot.wrapping_sub(1)) {
                at = Some(u0 + pl.start + pl.len + half_gap);
            }
        }
        at
    }

    fn shift(&self, i: usize) -> f32 {
        self.shifts.get(i).map_or(0.0, |s| s.value)
    }

    /// Fin d'un glisser : la liste vient d'être réordonnée (épinglé `dragged` posé avant
    /// l'emplacement `slot`). Chaque icône part de son ancienne place et glisse vers la nouvelle ;
    /// l'icône posée part du curseur `from_u`.
    pub fn land(&mut self, look: &Look, dragged: usize, slot: Option<usize>, from_u: f32) {
        let l = self.layout(look);
        let u0 = self.items_origin(look, l.length);
        let step = (self.eff.icon_size + look.spacing) * self.scale;
        let n = self.items.iter().filter(|it| it.pin.is_some()).count();
        // nouvelle place -> ancienne place
        let mut old_of = (0..n).collect::<Vec<usize>>();
        if let Some(slot) = slot {
            for p in 0..n {
                let q = layout::reorder_index(p, dragged, slot).min(n - 1);
                old_of[q] = p;
            }
        }
        let landed = slot.map_or(dragged, |s| layout::reorder_index(dragged, dragged, s).min(n.saturating_sub(1)));
        self.shifts = vec![Smooth::new(0.0, 16.0); self.items.len()];
        for (i, (it, pl)) in self.items.iter().zip(&l.items).enumerate() {
            let Some(q) = it.pin else { continue };
            self.shifts[i].value = if q == landed {
                from_u - (u0 + pl.start + pl.len / 2.0)
            } else {
                (old_of.get(q).copied().unwrap_or(q) as f32 - q as f32) * step
            };
        }
        if !self.eff.animations {
            self.shifts.iter_mut().for_each(|s| s.jump(0.0));
        }
        // Le réordonnancement est animé ici : pas de second glissement « arrivée/départ ».
        self.last_ids = self.items.iter().map(|it| it.identity()).collect();
        for f in self.fx.values_mut() {
            f.slide.value = 0.0;
            f.slide.velocity = 0.0;
            f.rest = f32::NAN;
        }
        self.kick();
    }

    // ------------------------------------------------------------------ dessin

    /// Positionne les fenêtres et dessine une image.
    pub fn draw(&mut self, gpu: &Gpu, cache: &mut IconCache, look: &Look, foreground: isize) -> Result<()> {
        if self.fullscreen {
            return Ok(());
        }
        self.ensure_fonts(gpu, look)?;
        // La pochette colore le verre : accent et teinte glissent vers sa couleur dominante.
        let goal = self.media.as_ref().and_then(|m| m.color);
        if let Some(c) = goal {
            let fresh = self.tint[3].value < 0.01;
            for (t, v) in self.tint.iter_mut().zip([c.r, c.g, c.b]) {
                if fresh { t.jump(v) } else { t.set(v) }
            }
        }
        self.tint[3].set(if goal.is_some() { look.media_tint } else { 0.0 });
        if self.tint.iter().any(|t| !t.settled()) {
            self.kick();
        }
        // Cibles des animations par icône. La première image après le lancement n'anime pas l'arrivée.
        let first = self.fx.is_empty();
        let mut moving = false;
        let ids: Vec<String> = self.items.iter().map(|it| it.identity()).collect();
        // Une appli arrive ou part : chaque voisine part de son ancienne place et glisse vers
        // la nouvelle (places au repos, l'agrandissement au survol ne compte pas).
        let changed = ids != self.last_ids && !first && self.eff.animations;
        let rest_l = layout::compute(&self.slots(look), &self.params(look), None, 0.0);
        let ru0 = self.items_origin(look, rest_l.length);
        if changed {
            for (k, f) in &self.fx {
                if let (false, Some(icon)) = (ids.contains(k), &f.icon) {
                    if f.rest.is_finite() {
                        let mut t = Smooth::new(1.0, 9.0);
                        t.set(0.0);
                        self.ghosts.push(Ghost { icon: icon.clone(), u: f.rest + f.slide.value, t });
                    }
                }
            }
        }
        for (i, (it, id)) in self.items.iter().zip(&ids).enumerate() {
            let f = self.fx.entry(id.clone()).or_insert_with(|| Fx::new(if first || !self.eff.animations { 1.0 } else { 0.0 }));
            let rest = rest_l.items.get(i).map_or(f32::NAN, |p| ru0 + p.start + p.len / 2.0);
            if changed && f.rest.is_finite() && rest.is_finite() {
                f.slide.value += f.rest - rest;
            }
            f.rest = rest;
            f.slide.set(0.0);
            f.icon = if it.kind == Kind::App { it.icon_key() } else { None };
            moving |= !f.slide.settled();
            f.hover.set(if self.hover == Some(i) && self.drag.is_none() && self.cursor.is_some() { 1.0 } else { 0.0 });
            f.press.set(if self.press.is_some_and(|(p, _)| p == i) && self.drag.is_none() { 1.0 } else { 0.0 });
            f.appear.set(1.0);
            f.open.set(if it.windows.is_empty() { 0.0 } else { 1.0 });
            f.active.set(if it.windows.iter().any(|w| w.hwnd == foreground) { 1.0 } else { 0.0 });
            moving |= !(f.hover.settled() && f.press.settled() && f.appear.settled() && f.open.settled() && f.active.settled());
        }
        self.fx.retain(|k, _| ids.contains(k));
        self.last_ids = ids;
        if moving || !self.ghosts.is_empty() {
            self.kick();
        }
        let tinted = self.tinted(look);
        let look = &tinted;
        let s = self.scale;
        let l = self.layout(look);
        let slots = self.slots(look);
        let rest_len = layout::rest_length(&slots, &self.params(look));
        let (hu0, hv0, hu1, hv1) = self.window_span(look, rest_len, l.thickness);
        let hit = self.frame.rect_i(hu0, hv0, hu1, hv1);
        let (wu0, wv0, wu1, wv1) = self.window_bounds(look, l.thickness);
        let win = self.frame.rect_i(wu0, wv0, wu1, wv1);
        let (w, h) = ((win.right - win.left) as u32, (win.bottom - win.top) as u32);

        // 1. Fenêtre de contenu : taille et position.
        if win != self.win {
            unsafe {
                let _ = SetWindowPos(self.content, Some(HWND_TOPMOST), win.left, win.top, w as i32, h as i32, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            self.win = win;
            self.hit = RECT { left: -1, ..RECT::default() }; // force la mise à jour de la région
        }
        // La région limite les clics à la zone utile : autour, ils passent aux fenêtres dessous.
        if hit != self.hit {
            self.hit = hit;
            unsafe {
                let rgn = CreateRectRgn(hit.left - win.left, hit.top - win.top, hit.right - win.left, hit.bottom - win.top);
                SetWindowRgn(self.content, Some(rgn), false);
            }
        }
        match self.surface.as_mut() {
            Some(sf) => sf.resize(gpu, w, h)?,
            None => self.surface = Some(Surface::new(gpu, self.content, w, h)?),
        }

        // 2. Barre de verre (repère dock → écran → client).
        let m = look.margin * s;
        let shift = self.hide_shift(look, l.thickness);
        let bu0 = self.items_origin(look, l.length);
        let bar_v0 = m - shift;
        let (b0, b1) = self.bar_span(look, l.length);
        let bar_scr = self.frame.rect_i(b0, bar_v0, b1, bar_v0 + l.thickness);
        let radius = (look.radius * s).min(l.thickness / 2.0);
        let r_px = (2.0 * radius).round() as i32;
        // Barre flottante : le flou acrylique de Windows déborde des coins arrondis. On le
        // réduit à une région vide (le cacher puis le réafficher le fait clignoter en blanc)
        // et le verre est peint par Prisme, aux bords nets.
        let floating = self.float.value > 0.001;
        if floating != self.backdrop_hidden {
            self.backdrop_hidden = floating;
            self.bar = RECT { left: -1, ..RECT::default() }; // force le repositionnement ci-dessous
        }
        if floating {
            // Le flou acrylique ignore la région sur Windows 11 : seule une taille nulle le fait
            // disparaître sans le cacher (le réafficher le ferait clignoter en blanc).
            if self.bar != RECT::default() {
                self.bar = RECT::default();
                unsafe {
                    let _ = SetWindowPos(self.backdrop, Some(self.content), bar_scr.left, bar_scr.top, 0, 0, SWP_NOACTIVATE);
                }
            }
        } else if bar_scr != self.bar || r_px != self.bar_radius {
            self.bar = bar_scr;
            self.bar_radius = r_px;
            let (bw, bh) = (bar_scr.right - bar_scr.left, bar_scr.bottom - bar_scr.top);
            unsafe {
                let _ = SetWindowPos(self.backdrop, Some(self.content), bar_scr.left, bar_scr.top, bw, bh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                let rgn = CreateRoundRectRgn(0, 0, bw + 1, bh + 1, r_px, r_px);
                // La fenêtre devient propriétaire de la région : pas de DeleteObject ici.
                SetWindowRgn(self.backdrop, Some(rgn), true);
                // Peint tout de suite le fond noir (transparent sous l'acrylique) : une zone
                // jamais peinte apparaît en blanc.
                let _ = RedrawWindow(Some(self.backdrop), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ERASENOW | RDW_UPDATENOW);
            }
        }
        let to_client = |u0: f32, v0: f32, u1: f32, v1: f32| {
            let (x, y, w, h) = self.frame.rect(u0, v0, u1, v1);
            RectF::new(x - win.left as f32, y - win.top as f32, w, h)
        };
        let bar = to_client(b0, bar_v0, b1, bar_v0 + l.thickness);

        let mut surface = self.surface.take().unwrap();
        surface.begin(gpu)?;
        let r = self.paint(gpu, cache, look, &l, bar, bar_v0, bu0, radius, win, (w, h), &to_client);
        let end = surface.end(gpu);
        self.surface = Some(surface);
        r.and(end)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(
        &self,
        gpu: &Gpu,
        cache: &mut IconCache,
        look: &Look,
        l: &layout::Layout,
        bar: RectF,
        bar_v0: f32,
        bu0: f32,
        radius: f32,
        win: RECT,
        (w, h): (u32, u32),
        to_client: &dyn Fn(f32, f32, f32, f32) -> RectF,
    ) -> Result<()> {
        let _ = win;
        let s = self.scale;
        let p = Painter::new(gpu)?;
        let steps = match self.eff.quality {
            prisme_core::Quality::Ultra => 12,
            prisme_core::Quality::High => 8,
            prisme_core::Quality::Medium => 4,
            _ => 0,
        };
        p.shadow(bar, radius, self.eff.shadow, 14.0 * s, steps);
        let mut style = look.glass;
        let floating = self.float.value > 0.001;
        style.fill_base = !self.backdrop_ok || floating;
        style.fill_exact = floating;
        style.border *= s;
        p.glass(bar, radius, &style)?;
        // Reflet de la pochette à travers la transparence : voile sur toute la barre, plus
        // intense autour du lecteur. Peint par Prisme : le flou de Windows garde sa teinte fixe.
        let k = self.tint[3].value;
        if k > 0.005 {
            let c = self.tint_color();
            p.fill_rr(bar, radius, c.with_alpha(0.34 * k));
            if let Some((_, pl)) = self.items.iter().zip(&l.items).find(|(it, _)| it.kind == Kind::Media) {
                let uc = bu0 + pl.start + pl.len / 2.0;
                let (cx, cy) = to_client(uc, bar_v0, uc, bar_v0 + l.thickness).center();
                p.push_clip_rr(bar, radius)?;
                p.glow(cx, cy, pl.len * (1.4 + 0.5 * self.beat), c.with_alpha((0.55 + 0.3 * self.beat) * k))?;
                p.pop_clip();
            }
        }

        // 3. Éléments.
        let fonts = self.fonts.as_ref().unwrap();
        let px = self.icon_px();
        let pad = look.padding * s;
        let icon_base = self.eff.icon_size * s;
        let mut label: Option<(String, f32, f32, f32)> = None; // texte, centre u, sommet v de l'icône, apparition
        let mut anchor = None;
        let mut icon_boxes = Vec::new();
        for (i, (it, pl)) in self.items.iter().zip(&l.items).enumerate() {
            let fx = self.fx.get(&it.identity());
            let slide = fx.map_or(0.0, |f| f.slide.value);
            let uc = bu0 + pl.start + pl.len / 2.0 + self.shift(i) + slide;
            let hovered = self.hover == Some(i) && self.drag.is_none();
            match it.kind {
                Kind::Spacer => {}
                Kind::Separator => {
                    let r = to_client(uc - 0.5 * s, bar_v0 + pad * 1.2, uc + 0.5 * s, bar_v0 + l.thickness - pad * 1.2);
                    p.fill_rr(r, 0.0, look.text.with_alpha(0.22));
                }
                Kind::Clock => {
                    let r = to_client(bu0 + pl.start + slide, bar_v0, bu0 + pl.start + pl.len + slide, bar_v0 + l.thickness);
                    let hv = fx.map_or(0.0, |f| f.hover.value.clamp(0.0, 1.0));
                    if hv > 0.01 {
                        p.fill_rr(r.inflate(-2.0 * s), 10.0 * s, look.text.with_alpha(0.08 * hv));
                    }
                    let (time, date) = clock_text(look);
                    if self.edge().is_vertical() {
                        p.text(&time, &fonts.clock, r, look.text);
                    } else {
                        let half = r.h / 2.0;
                        p.text(&time, &fonts.clock, RectF::new(r.x, r.y + half * 0.28, r.w, half * 0.95), look.text);
                        p.text(&date, &fonts.date, RectF::new(r.x, r.y + half * 1.05, r.w, half * 0.75), look.text.with_alpha(0.75));
                    }
                    if hv > 0.05 {
                        label = Some((it.name.clone(), uc, bar_v0 + l.thickness - pad, hv));
                    }
                }
                Kind::Status => {
                    let (a, b) = (bu0 + pl.start + self.shift(i) + slide, pl.len);
                    let hv = fx.map_or(0.0, |f| f.hover.value.clamp(0.0, 1.0));
                    let r = to_client(a, bar_v0, a + b, bar_v0 + l.thickness);
                    p.fill_rr(r.inflate(-3.0 * s), 12.0 * s, look.text.with_alpha(0.05 + 0.08 * hv));
                    if hv > 0.01 {
                        p.stroke_rr(r.inflate(-3.5 * s), 11.5 * s, look.glass.accent.with_alpha(0.65 * hv), 1.0 * s);
                    }
                    let glyphs = crate::items::status_glyphs(&self.status);
                    for (k, g) in glyphs.iter().enumerate() {
                        // Barre verticale : `to_client` inverse l'axe, l'ordre de lecture est gardé.
                        let u = a + (7.0 + k as f32 * STATUS_W) * s;
                        let r = to_client(u, bar_v0, u + STATUS_W * s, bar_v0 + l.thickness);
                        p.text(&g.to_string(), &fonts.status, r, look.text.with_alpha(0.9 + 0.1 * hv));
                    }
                    if hv > 0.05 {
                        label = Some((it.name.clone(), uc, bar_v0 + l.thickness - pad, hv));
                    }
                }
                Kind::Media => {
                    let start = bu0 + pl.start + self.shift(i) + slide;
                    let part = self.cursor.filter(|_| hovered).and_then(|(u, _)| {
                        self.media_parts(look).0.into_iter().find(|&(_, a, b)| u - start >= a - 3.0 && u - start <= b + 3.0).map(|(p, _, _)| p)
                    });
                    self.paint_media(&p, gpu, cache, look, fonts, start, pl.len, bar_v0, l.thickness, part, to_client)?;
                }
                Kind::Start | Kind::Settings | Kind::Tray | Kind::App => {
                    let (hv, pr, ap) = fx.map_or((0.0, 0.0, 1.0), |f| (f.hover.value, f.press.value, f.appear.value));
                    let hv_c = hv.clamp(0.0, 1.0);
                    // Arrivée en fondu et en grossissant, appui qui enfonce l'icône, rebond du ressort.
                    let size = icon_base * pl.scale * (0.5 + 0.5 * ap.max(0.0)) * (1.0 - 0.13 * pr);
                    let bounce = self.bounces.iter().find(|(k, _)| *k == it.identity()).map(|(_, t)| {
                        // Petits sauts amortis au lancement d'une appli.
                        let k = t / 0.9;
                        (k * std::f32::consts::PI * 2.0).sin().abs() * icon_base * 0.30 * (1.0 - k) * (1.0 - k)
                    });
                    // Centrée dans l'épaisseur de la barre ; le survol la soulève d'un rien.
                    let v0 = bar_v0 + (l.thickness - size) / 2.0 + bounce.unwrap_or(0.0) + hv * 2.0 * s;
                    let dragging = self.drag.as_ref().is_some_and(|d| d.item == i);
                    let r = to_client(uc - size / 2.0, v0, uc + size / 2.0, v0 + size);
                    let alpha = if dragging { 0.35 } else { 1.0 } * ap.clamp(0.0, 1.0);
                    if hv_c > 0.01 && self.eff.highlights {
                        let (cx, cy) = r.center();
                        let rad = size * (0.55 + 0.25 * hv_c);
                        if let Ok(glow) = p.radial(cx, cy, rad, rad, &[(0.0, look.glass.accent.with_alpha(0.30 * hv_c)), (1.0, look.glass.accent.with_alpha(0.0))]) {
                            unsafe { gpu.dc.FillEllipse(&windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE { point: windows_numerics::Vector2 { X: cx, Y: cy }, radiusX: rad, radiusY: rad }, &glow) };
                        }
                    }
                    match it.kind {
                        Kind::Start => draw_start(&p, r, look)?,
                        Kind::Settings | Kind::Tray => {
                            p.fill_rr(r.inflate(-size * 0.08), size * 0.28, look.text.with_alpha(0.08 + 0.07 * hv_c));
                            p.text(if it.kind == Kind::Tray { "\u{E70E}" } else { "\u{E713}" }, &fonts.glyph, r, look.text.with_alpha(alpha));
                        }
                        _ => {
                            let bmp = it.icon_key().and_then(|k| cache.get(&format!("{k}@{px}")));
                            match bmp {
                                Some(b) => p.bitmap(&b, r, alpha),
                                None => {
                                    p.fill_rr(r.inflate(-size * 0.06), size * 0.24, look.glass.accent.with_alpha(0.55 * alpha));
                                    let ch: String = it.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                                    p.text(&ch, &fonts.initial, r, Rgba::new(1.0, 1.0, 1.0, alpha));
                                }
                            }
                        }
                    }
                    // Indicateurs d'application ouverte : un point par fenêtre (3 max),
                    // une pastille allongée pour l'application au premier plan.
                    // Les points se rejoignent en pastille quand l'appli passe au premier plan,
                    // et apparaissent en grandissant à son ouverture.
                    let (open, act) = fx.map_or((0.0, 0.0), |f| (f.open.value, f.active.value));
                    if open > 0.01 {
                        let dv = bar_v0 + pad * 0.42;
                        let dot = 2.2 * s * open;
                        let n = it.windows.len().clamp(1, 3) as f32;
                        let len = dot + (12.0 * s - dot) * act;
                        let color = look.text.with_alpha(0.7).lerp(look.glass.accent, act);
                        let gap = dot * 2.4 * (1.0 - act);
                        for k in 0..n as usize {
                            let du = (k as f32 - (n - 1.0) / 2.0) * gap;
                            let w = if n > 1.0 && act < 0.999 { dot + (len - dot) * act / n } else { len };
                            let r = to_client(uc + du - w / 2.0, dv - dot / 2.0, uc + du + w / 2.0, dv + dot / 2.0);
                            p.fill_rr(r, dot, color);
                        }
                    }
                    if it.kind == Kind::App {
                        let (x, y, w, h) = self.frame.rect(uc - size / 2.0, v0, uc + size / 2.0, v0 + size);
                        icon_boxes.push((i, RectF::new(x, y, w, h)));
                    }
                    if hovered && it.kind == Kind::App {
                        let (ax, ay) = self.frame.to_screen(uc, bar_v0 + l.thickness);
                        anchor = Some((i, ax, ay));
                    }
                    if hv_c > 0.05 && !(self.preview_on && it.kind == Kind::App) && label.as_ref().is_none_or(|l| l.3 < hv_c) {
                        let text = match (it.kind, it.windows.len()) {
                            (Kind::App, 1) => it.windows[0].title.clone(),
                            (Kind::App, n) if n > 1 => format!("{} · {n} fenêtres", it.name),
                            _ => it.name.clone(),
                        };
                        label = Some((text, uc, v0 + size, hv_c));
                    }
                }
            }
        }

        self.anchor.set(anchor);
        *self.icon_boxes.borrow_mut() = icon_boxes;

        // Applis parties : l'icône rétrécit, descend un peu et s'efface.
        for g in &self.ghosts {
            let t = g.t.value.clamp(0.0, 1.0);
            let Some(b) = cache.get(&format!("{}@{px}", g.icon)) else { continue };
            let size = icon_base * (0.45 + 0.55 * t);
            let v0 = bar_v0 + (l.thickness - size) / 2.0 + (1.0 - t) * 6.0 * s;
            p.bitmap(&b, to_client(g.u - size / 2.0, v0, g.u + size / 2.0, v0 + size), t * t);
        }

        // Repère d'insertion : faisceau lumineux qui s'étire en apparaissant et pulse.
        let on = self.marker_on.value;
        if on > 0.01 {
            let full = l.thickness - pad * 1.2;
            let len = full * (0.35 + 0.65 * on);
            let mid = bar_v0 + l.thickness / 2.0;
            let thick = 3.0 * s;
            let u = self.marker.value;
            let pulse = 0.78 + 0.22 * (self.pulse_t * 6.0).sin();
            let r = to_client(u - thick / 2.0, mid - len / 2.0, u + thick / 2.0, mid + len / 2.0);
            p.beam(r, look.glass.accent, on * pulse)?;
        }

        // Icône prise : soulevée, un peu plus grande, sous le curseur.
        if let Some(d) = self.drag.as_ref() {
            if let Some(it) = self.items.get(d.item) {
                let size = icon_base * 1.12;
                let v0 = bar_v0 + pad + 8.0 * s - (size - icon_base) / 2.0;
                let r = to_client(d.u - size / 2.0, v0, d.u + size / 2.0, v0 + size);
                if let Some(b) = it.icon_key().and_then(|k| cache.get(&format!("{k}@{px}"))) {
                    p.bitmap(&b, r, 1.0);
                }
            }
        }

        // 4. Étiquette du survol (petite bulle de verre).
        if let Some((text, uc, top, shown)) = label {
            let text: String = if text.chars().count() > 48 { text.chars().take(46).collect::<String>() + "…" } else { text };
            let tw = p.measure(&text, &fonts.label) + 22.0 * s;
            let th = 26.0 * s;
            // La bulle monte de quelques pixels en apparaissant.
            let gap = (4.0 + 4.0 * shown) * s;
            let r = if self.edge().is_vertical() { to_client(uc - th / 2.0, top + gap, uc + th / 2.0, top + gap + tw) } else { to_client(uc - tw / 2.0, top + gap, uc + tw / 2.0, top + gap + th) };
            // Reste dans la fenêtre.
            let r = RectF::new(r.x.clamp(2.0, (w as f32 - r.w - 2.0).max(2.0)), r.y.clamp(2.0, (h as f32 - r.h - 2.0).max(2.0)), r.w, r.h);
            let opacity = (self.influence.value * shown).clamp(0.0, 1.0);
            if opacity > 0.05 {
                let mut ls = style;
                ls.fill_base = true;
                ls.opacity = 0.92 * opacity;
                ls.highlights = false;
                p.shadow(r, th / 2.0, self.eff.shadow * 0.6 * opacity, 6.0 * s, (steps / 2).max(if steps > 0 { 3 } else { 0 }));
                p.glass(r, th / 2.0, &ls)?;
                p.text(&text, &fonts.label, r, look.text.with_alpha(opacity));
            }
        }
        Ok(())
    }

    /// Apparence teintée par la couleur de la pochette en cours (accent et verre).
    pub fn tinted(&self, look: &Look) -> Look {
        let mut tinted = look.clone();
        let k = self.tint[3].value;
        if k > 0.0 {
            let c = self.tint_color();
            tinted.glass.accent = tinted.glass.accent.lerp(c.with_alpha(tinted.glass.accent.a), (k * 1.6).min(1.0));
            let deep = if tinted.light { c.lerp(Rgba::new(1.0, 1.0, 1.0, 1.0), 0.6) } else { Rgba::new(c.r * 0.35, c.g * 0.35, c.b * 0.35, 1.0) };
            tinted.glass.tint = tinted.glass.tint.lerp(deep.with_alpha(tinted.glass.tint.a), k);
        }
        tinted
    }

    /// Zone interactive du dock, à l'écran.
    pub fn zone(&self) -> RECT {
        self.hit
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    fn tint_color(&self) -> Rgba {
        Rgba::new(self.tint[0].value, self.tint[1].value, self.tint[2].value, 1.0)
    }

    /// Lecteur de musique, thème futuriste : capsule de verre teintée de la couleur d'accent,
    /// pochette cerclée de néon (halo quand ça joue) avec le logo de l'appli source dessous,
    /// boutons lumineux au survol, barre de progression en faisceau avec tête brillante.
    #[allow(clippy::too_many_arguments)]
    fn paint_media(
        &self,
        p: &Painter,
        gpu: &Gpu,
        cache: &mut IconCache,
        look: &Look,
        fonts: &Fonts,
        start: f32,
        len: f32,
        bar_v0: f32,
        thickness: f32,
        hover: Option<MediaPart>,
        to_client: &dyn Fn(f32, f32, f32, f32) -> RectF,
    ) -> Result<()> {
        let Some(m) = self.media.as_ref() else { return Ok(()) };
        let s = self.scale;
        let accent = look.glass.accent;
        let white = Rgba::new(1.0, 1.0, 1.0, 1.0);
        let (parts, _) = self.media_parts(look);
        let span = |part: MediaPart| parts.iter().find(|x| x.0 == part).map(|&(_, a, b)| (start + a, start + b));
        let mid = bar_v0 + thickness / 2.0;

        // Capsule.
        let inset = (thickness * 0.14).max(4.0 * s);
        let cap = to_client(start + 2.0 * s, bar_v0 + inset, start + len - 2.0 * s, bar_v0 + thickness - inset);
        let rad = cap.h.min(cap.w) / 2.0;
        let fill = p.linear(cap.x, cap.y, cap.x + cap.w, cap.y, &[(0.0, accent.with_alpha(0.22)), (0.5, accent.with_alpha(0.07)), (1.0, accent.with_alpha(0.16))])?;
        p.fill_rr_with(cap, rad, &fill.cast()?);
        p.stroke_rr(cap, rad, accent.with_alpha(if hover.is_some() { 0.75 } else { 0.45 }), 1.0 * s);
        // Reflet fin en haut de la capsule.
        p.line(cap.x + rad, cap.y + 1.0 * s, cap.x + cap.w - rad, cap.y + 1.0 * s, white.with_alpha(0.16), 1.0 * s);

        // Boutons ⏮ ⏭ ⟲.
        let button = |part: MediaPart, glyph: &str, enabled: bool, lit: bool| -> Result<()> {
            let Some((a, b)) = span(part) else { return Ok(()) };
            let r = to_client(a, mid - (b - a) / 2.0, b, mid + (b - a) / 2.0);
            let (cx, cy) = r.center();
            let hot = hover == Some(part) && enabled;
            if lit || hot {
                p.glow(cx, cy, r.w * 0.62, accent.with_alpha(if hot { 0.55 } else { 0.35 }))?;
            }
            let c = if !enabled {
                look.text.with_alpha(0.3)
            } else if lit || hot {
                if hot { white } else { accent }
            } else {
                look.text.with_alpha(0.85)
            };
            p.text(glyph, &fonts.media_glyph, r, c);
            Ok(())
        };
        button(MediaPart::Prev, "\u{E892}", m.can_prev, false)?;
        button(MediaPart::Next, "\u{E893}", m.can_next, false)?;
        button(MediaPart::Repeat, if m.repeat { "\u{E8ED}" } else { "\u{E8EE}" }, true, m.repeat)?;
        if m.repeat {
            if let Some((a, b)) = span(MediaPart::Repeat) {
                let (cx, cy) = to_client(a, mid, b, mid).center();
                p.fill_ellipse(cx, cy + (b - a) * 0.42, 1.6 * s, 1.6 * s, accent);
            }
        }

        // Pochette : image (ou logo de l'appli), anneau néon, lecture/pause au milieu.
        if let Some((a, b)) = span(MediaPart::Cover) {
            let size = (b - a).min(thickness - 2.0 * inset - 4.0 * s);
            let uc = (a + b) / 2.0;
            let r = to_client(uc - size / 2.0, mid - size / 2.0, uc + size / 2.0, mid + size / 2.0);
            let (cx, cy) = r.center();
            let corner = size * 0.26;
            if m.playing {
                let b = self.beat;
                p.glow(cx, cy, size * (0.95 + 0.6 * b), accent.with_alpha(0.45 + 0.4 * b))?;
            }
            let key = format!("media-cover:{}", m.cover_id);
            let cover = match (cache.get(&key), m.cover.as_ref()) {
                (Some(b), _) => Some(b),
                (None, Some(img)) => gpu.bitmap(img.width, img.height, &img.pixels).ok().inspect(|b| cache.insert(key, b.clone())),
                _ => None,
            };
            let app_icon = self.items.iter().find(|it| it.kind == Kind::Media).and_then(|it| it.icon_key()).and_then(|k| cache.get(&format!("{k}@{}", self.icon_px())));
            p.push_clip_rr(r, corner)?;
            match (&cover, &app_icon) {
                (Some(bmp), _) => p.bitmap(bmp, r, 1.0),
                (None, icon) => {
                    let bg = p.linear(r.x, r.y, r.x + r.w, r.y + r.h, &[(0.0, accent.with_alpha(0.65)), (1.0, Rgba::new(0.05, 0.05, 0.12, 0.9))])?;
                    p.fill_rr_with(r, corner, &bg.cast()?);
                    match icon {
                        Some(ic) => p.bitmap(ic, r.inflate(-size * 0.2), 1.0),
                        None => p.text("\u{E8D6}", &fonts.media_glyph, r, white),
                    }
                }
            }
            let hot = hover == Some(MediaPart::Cover);
            if hot || !m.playing {
                p.fill_rr(r, corner, Rgba::new(0.0, 0.0, 0.0, if hot { 0.5 } else { 0.38 }));
                p.text(if m.playing { "\u{E769}" } else { "\u{E768}" }, &fonts.media_glyph, r, white);
            }
            p.pop_clip();
            p.stroke_rr(r, corner, accent.with_alpha(if m.playing || hot { 0.95 } else { 0.5 }), (1.5 + 1.5 * self.beat) * s);

            // Logo de l'appli source, en tout petit sous la pochette.
            if look.media_source && cover.is_some() {
                if let Some(ic) = app_icon.as_ref() {
                    let bs = size * 0.36;
                    let (bx, by) = (cx, r.y + r.h + bs * 0.12);
                    p.fill_ellipse(bx, by, bs * 0.66, bs * 0.66, accent.with_alpha(0.9));
                    p.fill_ellipse(bx, by, bs * 0.58, bs * 0.58, Rgba::new(0.04, 0.04, 0.09, 0.95));
                    p.bitmap(ic, RectF::new(bx - bs / 2.0, by - bs / 2.0, bs, bs), 1.0);
                }
            }
        }

        // Titre, artiste, progression.
        if let Some((a, b)) = span(MediaPart::Title) {
            let line = (thickness - 2.0 * inset) / 2.0;
            let top = mid - line * 0.98;
            let title = if m.title.is_empty() { "Lecture en cours" } else { m.title.as_str() };
            let hot = hover == Some(MediaPart::Title);
            p.text(title, &fonts.media_title, to_client(a, top, b, top + line), if hot { accent } else { look.text });
            if !m.artist.is_empty() {
                p.text(&m.artist, &fonts.media_artist, to_client(a, top + line * 0.92, b, top + line * 1.62), look.text.with_alpha(0.68));
            }
            if m.duration > 0.0 {
                let k = (m.position_now() / m.duration).clamp(0.0, 1.0) as f32;
                let v = mid + line * 0.78;
                let track = to_client(a, v - 1.0 * s, b, v + 1.0 * s);
                p.fill_rr(track, 1.0 * s, look.text.with_alpha(0.14));
                if k > 0.0 {
                    let done = RectF::new(track.x, track.y, track.w * k, track.h);
                    let bar = p.linear(done.x, done.y, done.x + done.w.max(1.0), done.y, &[(0.0, accent.with_alpha(0.35)), (1.0, accent)])?;
                    p.fill_rr_with(done, 1.0 * s, &bar.cast()?);
                    let (hx, hy) = (done.x + done.w, done.y + done.h / 2.0);
                    p.glow(hx, hy, 6.0 * s, accent.with_alpha(0.8))?;
                    p.fill_ellipse(hx, hy, 1.8 * s, 1.8 * s, white);
                }
            }
        }
        Ok(())
    }

    /// Nouvel échantillon du niveau du son : montée rapide, retombée douce.
    /// Renvoie `true` si le halo a assez changé pour redessiner.
    pub fn sample_beat(&mut self, peak: f32) -> bool {
        let peak = peak.clamp(0.0, 1.0);
        let b = if peak > self.beat { self.beat + (peak - self.beat) * 0.6 } else { self.beat * 0.82 };
        let changed = (b - self.beat).abs() > 0.004;
        self.beat = b;
        changed
    }

    /// `true` quand le dock est (presque) caché par le masquage automatique.
    /// Cachée ou en train de se cacher.
    pub fn is_leaving(&self) -> bool {
        self.reveal.target < 0.5
    }

    pub fn is_hidden(&self) -> bool {
        self.reveal.value < 0.5
    }

    pub fn show(&mut self, visible: bool) {
        unsafe {
            let cmd = if visible { SW_SHOWNOACTIVATE } else { SW_HIDE };
            let _ = ShowWindow(self.content, cmd);
            let _ = ShowWindow(self.backdrop, cmd);
        }
        if visible {
            // Force le repositionnement à la prochaine image.
            self.win = RECT::default();
            self.hit = RECT::default();
            self.bar = RECT::default();
        }
    }

    pub fn destroy(&mut self) {
        crate::drop::revoke(self.content);
        self.surface = None;
        if self.appbar {
            prisme_win::appbar::unregister(self.content);
            self.appbar = false;
        }
        unsafe {
            let _ = DestroyWindow(self.content);
            let _ = DestroyWindow(self.backdrop);
        }
    }
}

fn draw_start(p: &Painter, r: RectF, look: &Look) -> Result<()> {
    // Logo Prisme : un prisme triangulaire dont une face capte la lumière.
    let (cx, cy) = r.center();
    let k = r.w * 0.36;
    let top = (cx, cy - k * 1.0);
    let left = (cx - k * 1.05, cy + k * 0.75);
    let right = (cx + k * 1.05, cy + k * 0.75);
    let mid = (cx + k * 0.12, cy + k * 0.2);
    let a = look.glass.accent;
    let face1 = p.linear(top.0, top.1, left.0, left.1, &[(0.0, Rgba::new(1.0, 1.0, 1.0, 0.95)), (1.0, a.with_alpha(0.9))])?;
    let face2 = p.linear(top.0, top.1, right.0, right.1, &[(0.0, a.lerp(Rgba::new(1.0, 1.0, 1.0, 1.0), 0.3)), (1.0, a.with_alpha(0.55))])?;
    let face3 = p.linear(left.0, left.1, right.0, right.1, &[(0.0, a.with_alpha(0.7)), (1.0, a.with_alpha(0.35))])?;
    p.fill_polygon(&[top, left, mid], &face1.cast()?)?;
    p.fill_polygon(&[top, mid, right], &face2.cast()?)?;
    p.fill_polygon(&[left, right, mid], &face3.cast()?)?;
    p.stroke_polygon(&[top, left, right], Rgba::new(1.0, 1.0, 1.0, if look.light { 0.5 } else { 0.35 }), r.w * 0.025);
    Ok(())
}

fn clock_text(look: &Look) -> (String, String) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let time = if look.clock_seconds { format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond) } else { format!("{:02}:{:02}", t.wHour, t.wMinute) };
    let (days, months): (&[&str], &[&str]) = if look.english {
        (&["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"], &["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"])
    } else {
        (&["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."], &["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."])
    };
    let d = days.get(t.wDayOfWeek as usize).copied().unwrap_or("");
    let m = months.get((t.wMonth as usize).saturating_sub(1)).copied().unwrap_or("");
    let date = if look.english { format!("{d} {m} {}", t.wDay) } else { format!("{d} {} {m}", t.wDay) };
    (time, date)
}
