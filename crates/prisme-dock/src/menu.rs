//! Menu contextuel de Prisme, dessiné par Prisme : panneau de verre fumé dans le thème du dock.
//!
//! Ouverture : le panneau grandit depuis le curseur (échelle + fondu), un faisceau balaie le
//! verre et les lignes arrivent en cascade. Une capsule lumineuse glisse d'une ligne à l'autre
//! au survol. Le rendu suit la fréquence de l'écran (DwmFlush) tant que quelque chose bouge,
//! puis plus aucune image n'est dessinée.
//!
//! `run` est modal, comme `TrackPopupMenu` : il renvoie l'identifiant choisi, ou 0.
//! Les interrupteurs et les choix ne ferment pas le menu : ils s'animent sur place et le
//! réglage est appliqué juste après (`act`), une fois l'animation lancée.

use prisme_core::{Edge, Rgba, anim::Smooth};
use prisme_render::{Gpu, GlassStyle, Painter, RectF, Surface, text_format, text_format_leading};
use std::{cell::RefCell, mem::ManuallyDrop, time::Instant};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Direct2D::{Common::D2D_RECT_F, *},
        DirectWrite::*,
        Dwm::DwmFlush,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::WM_MOUSELEAVE,
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};
use windows::core::w;
use windows_numerics::Matrix3x2;

pub enum Row {
    /// Titre non cliquable (nom de l'appli), avec son icône.
    Header { text: String, icon: Option<ID2D1Bitmap1> },
    Item { id: usize, text: String, glyph: char, icon: Option<ID2D1Bitmap1>, danger: bool },
    /// Interrupteur : le menu reste ouvert.
    Toggle { id: usize, text: String, glyph: char, on: bool },
    /// Choix parmi plusieurs valeurs, qui défilent à chaque clic : le menu reste ouvert.
    Choice { id: usize, text: String, glyph: char, options: Vec<String>, index: usize },
    Sep,
}

pub struct Spec {
    pub rows: Vec<Row>,
    /// Point du clic (écran).
    pub at: POINT,
    /// Écran du dock.
    pub monitor: RECT,
    pub scale: f32,
    pub edge: Edge,
    pub accent: Rgba,
    pub tint: Rgba,
    pub text: Rgba,
    pub light: bool,
    pub win11: bool,
    pub intensity: f32,
    pub speed: f32,
}

const OPEN: f32 = 0.30;
const CLOSE: f32 = 0.13;
const DANGER: Rgba = Rgba::new(1.0, 0.36, 0.42, 1.0);
const WHITE: Rgba = Rgba::new(1.0, 1.0, 1.0, 1.0);
const TIMER_WATCH: usize = 1;
/// Délai avant d'appliquer un réglage : l'interrupteur a le temps de glisser sans à-coup.
const APPLY_DELAY: f32 = 0.16;

struct Fonts {
    text: IDWriteTextFormat,
    header: IDWriteTextFormat,
    glyph: IDWriteTextFormat,
    value: IDWriteTextFormat,
}

struct State {
    hwnd: HWND,
    gpu: Gpu,
    surface: Surface,
    fonts: Fonts,
    spec: Spec,
    /// Lignes : (haut, hauteur) dans le panneau.
    rows: Vec<(f32, f32)>,
    panel: RectF,
    /// Point d'où le panneau grandit (coordonnées fenêtre).
    origin: (f32, f32),
    /// Coin haut-gauche de la fenêtre (écran).
    win_pos: (i32, i32),
    start: Instant,
    last: Instant,
    hover: Option<usize>,
    pill_y: Smooth,
    pill_h: Smooth,
    pill_a: Smooth,
    tracking: bool,
    /// Fermeture en cours : (début, identifiant choisi ou 0).
    closing: Option<(Instant, usize)>,
    buttons_down: [bool; 3],
    /// Par ligne : position de l'interrupteur (0..1) ou entrée de la nouvelle valeur d'un choix.
    anims: Vec<Smooth>,
    /// Réglages à appliquer : (moment du clic, identifiant, valeur).
    pending: Vec<(Instant, usize, usize)>,
}

thread_local! {
    static MENU: RefCell<Option<State>> = const { RefCell::new(None) };
    static RIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn ease_out(t: f32, pow: i32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(pow)
}

fn clickable(r: &Row) -> bool {
    !matches!(r, Row::Header { .. } | Row::Sep)
}

impl State {
    fn speed(&self) -> f32 {
        self.spec.speed.clamp(0.25, 3.0)
    }

    /// Progression de l'ouverture (0..=1) et de la fermeture (1 = fermé).
    fn phases(&self) -> (f32, f32) {
        let s = self.speed();
        let open = (self.start.elapsed().as_secs_f32() * s / OPEN).min(1.0);
        let close = self.closing.map_or(0.0, |(t, _)| (t.elapsed().as_secs_f32() * s / CLOSE).min(1.0));
        (open, close)
    }

    fn animating(&self) -> bool {
        let (open, _) = self.phases();
        open < 1.0
            || self.closing.is_some()
            || !self.pending.is_empty()
            || !self.pill_y.settled()
            || !self.pill_h.settled()
            || !self.pill_a.settled()
            || self.anims.iter().any(|a| !a.settled())
    }

    /// Réglages dont le délai est écoulé (tous si `all`).
    fn due(&mut self, all: bool) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        self.pending.retain(|&(t, id, v)| {
            let ready = all || t.elapsed().as_secs_f32() >= APPLY_DELAY;
            if ready {
                out.push((id, v));
            }
            !ready
        });
        out
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        let p = self.panel;
        if !p.contains(x, y) {
            return None;
        }
        self.rows.iter().position(|&(top, h)| y >= p.y + top && y < p.y + top + h).filter(|&i| clickable(&self.spec.rows[i]))
    }

    fn set_hover(&mut self, h: Option<usize>) {
        if self.closing.is_some() || h == self.hover {
            return;
        }
        if let Some(i) = h {
            let (top, ht) = self.rows[i];
            // Première apparition : la capsule naît sur place au lieu de glisser depuis loin.
            if self.pill_a.value < 0.05 {
                self.pill_y.jump(top);
                self.pill_h.jump(ht);
            }
            self.pill_y.set(top);
            self.pill_h.set(ht);
            self.pill_a.set(1.0);
        } else {
            self.pill_a.set(0.0);
        }
        self.hover = h;
    }

    fn step_hover(&mut self, dir: i32) {
        let n = self.spec.rows.len() as i32;
        let mut i = self.hover.map_or(if dir > 0 { -1 } else { n }, |h| h as i32);
        for _ in 0..n {
            i += dir;
            if i < 0 || i >= n {
                break;
            }
            if clickable(&self.spec.rows[i as usize]) {
                self.set_hover(Some(i as usize));
                return;
            }
        }
    }

    fn finish(&mut self, id: usize) {
        if self.closing.is_none() {
            self.closing = Some((Instant::now(), id));
        }
    }

    fn choose(&mut self) {
        let Some(i) = self.hover else { return };
        if self.closing.is_some() {
            return;
        }
        match &mut self.spec.rows[i] {
            Row::Item { id, .. } => {
                let id = *id;
                self.finish(id);
            }
            Row::Toggle { id, on, .. } => {
                *on = !*on;
                self.anims[i].set(if *on { 1.0 } else { 0.0 });
                self.pending.push((Instant::now(), *id, *on as usize));
            }
            Row::Choice { id, options, index, .. } => {
                *index = (*index + 1) % options.len().max(1);
                self.anims[i].jump(0.0);
                self.anims[i].set(1.0);
                self.pending.push((Instant::now(), *id, *index));
            }
            _ => {}
        }
    }

    fn draw(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.05);
        self.last = now;
        let sp = self.speed();
        for s in [&mut self.pill_y, &mut self.pill_h, &mut self.pill_a].into_iter().chain(self.anims.iter_mut()) {
            s.step(dt, sp);
        }
        let _ = self.paint();
    }

    fn paint(&mut self) -> windows::core::Result<()> {
        let (open, close) = self.phases();
        let sc = self.spec.scale;
        let sp = &self.spec;
        let gpu = &self.gpu;
        self.surface.begin(gpu)?;
        let p = Painter::new(gpu)?;
        let dc = &gpu.dc;

        // Échelle + glissement depuis le curseur ; fondu de tout le panneau.
        let grow = ease_out(open, 4);
        let k = (0.90 + 0.10 * grow) * (1.0 - 0.04 * ease_out(close, 2));
        let alpha = ease_out(open / 0.6, 3) * (1.0 - ease_out(close, 2));
        let (ox, oy) = self.origin;
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: ox * (1.0 - k), M32: oy * (1.0 - k) };
        let layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
            geometricMask: ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: alpha,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            dc.SetTransform(&m);
            dc.PushLayer(&layer, None::<&ID2D1Layer>);
        }

        let r = self.panel;
        let radius = 14.0 * sc;
        let accent = sp.accent.with_alpha(1.0);
        // Ombre, puis aura d'accent autour du verre.
        p.shadow(r, radius, 1.1, 18.0 * sc, 9);
        for i in 0..4 {
            let d = (i as f32 + 1.0) * 2.0 * sc;
            p.stroke_rr(r.inflate(d), radius + d, accent.with_alpha(0.07 * (1.0 - i as f32 / 4.0)), 2.0 * sc);
        }
        let base = if sp.light { sp.tint.lerp(WHITE, 0.35) } else { sp.tint.lerp(Rgba::new(0.0, 0.0, 0.0, 1.0), 0.45) };
        let style = GlassStyle {
            tint: base.with_alpha(1.0),
            accent,
            opacity: 0.93,
            intensity: sp.intensity.max(0.6),
            border: 1.0 * sc,
            highlights: true,
            fill_base: true,
            fill_exact: true,
            light_theme: sp.light,
        };
        p.glass(r, radius, &style)?;

        // Filet lumineux en haut du verre.
        let top = p.linear(r.x, 0.0, r.x + r.w, 0.0, &[(0.0, accent.with_alpha(0.0)), (0.5, accent.with_alpha(0.9)), (1.0, accent.with_alpha(0.0))])?;
        p.fill_rr_with(RectF::new(r.x + radius, r.y + 0.5 * sc, r.w - 2.0 * radius, 1.5 * sc), 0.0, &top);

        // Crochets d'angle façon viseur : ils se referment sur le panneau à l'ouverture.
        let off = 5.0 * sc + (1.0 - grow) * 12.0 * sc;
        let len = 10.0 * sc;
        let bc = accent.with_alpha(0.75);
        let (x0, y0, x1, y1) = (r.x - off, r.y - off, r.x + r.w + off, r.y + r.h + off);
        let lw = 1.6 * sc;
        for (cx, cy, dx, dy) in [(x0, y0, 1.0, 1.0), (x1, y0, -1.0, 1.0), (x0, y1, 1.0, -1.0), (x1, y1, -1.0, -1.0)] {
            p.line(cx, cy, cx + dx * len, cy, bc, lw);
            p.line(cx, cy, cx, cy + dy * len, bc, lw);
        }

        p.push_clip_rr(r, radius)?;
        // Faisceau de balayage pendant l'ouverture.
        let scan = ease_out(open / 0.85, 2);
        if scan < 1.0 {
            let y = r.y + (r.h + 40.0 * sc) * scan - 20.0 * sc;
            let a = 1.0 - scan;
            let band = 22.0 * sc;
            let b = p.linear(0.0, y - band, 0.0, y + band, &[
                (0.0, accent.with_alpha(0.0)),
                (0.45, accent.with_alpha(0.28 * a)),
                (0.5, WHITE.with_alpha(0.35 * a)),
                (0.55, accent.with_alpha(0.28 * a)),
                (1.0, accent.with_alpha(0.0)),
            ])?;
            p.fill_rr_with(RectF::new(r.x, y - band, r.w, band * 2.0), 0.0, &b);
        }

        // Capsule de survol.
        let pa = self.pill_a.value * (1.0 + 0.6 * ease_out(close, 1));
        if pa > 0.01 {
            let danger = matches!(self.hover.map(|i| &sp.rows[i]), Some(Row::Item { danger: true, .. }));
            let c = if danger { DANGER } else { accent };
            let pr = RectF::new(r.x + 6.0 * sc, r.y + self.pill_y.value + 1.0 * sc, r.w - 12.0 * sc, self.pill_h.value - 2.0 * sc);
            let fill = p.linear(pr.x, 0.0, pr.x + pr.w, 0.0, &[(0.0, c.with_alpha(0.34 * pa)), (0.7, c.with_alpha(0.10 * pa)), (1.0, c.with_alpha(0.04 * pa))])?;
            p.fill_rr_with(pr, 9.0 * sc, &fill);
            p.stroke_rr(pr.inflate(-0.5 * sc), 8.5 * sc, c.with_alpha(0.40 * pa), 1.0 * sc);
            // Barre néon à gauche, avec son halo.
            let (_, cy) = pr.center();
            let bh = pr.h * 0.5;
            p.glow(pr.x + 2.0 * sc, cy, 12.0 * sc, c.with_alpha(0.45 * pa))?;
            p.fill_rr(RectF::new(pr.x + 0.5 * sc, cy - bh / 2.0, 3.0 * sc, bh), 1.5 * sc, c.with_alpha(pa.min(1.0)));
        }

        // Lignes, en cascade.
        let n = sp.rows.len().max(1) as f32;
        for (i, row) in sp.rows.iter().enumerate() {
            let (top, h) = self.rows[i];
            let delay = 0.12 + 0.45 * i as f32 / n;
            let a = ease_out((open - delay) / 0.4, 3);
            if a <= 0.0 {
                continue;
            }
            let slide = (1.0 - a) * 12.0 * sc;
            let y = r.y + top;
            // Proximité de la capsule : décale et éclaire la ligne survolée en douceur.
            let near = (1.0 - (self.pill_y.value - top).abs() / h).clamp(0.0, 1.0) * self.pill_a.value;
            match row {
                Row::Sep => {
                    let ly = y + h / 2.0;
                    let g = p.linear(r.x + 14.0 * sc, 0.0, r.x + r.w - 14.0 * sc, 0.0, &[
                        (0.0, sp.text.with_alpha(0.0)),
                        (0.5, sp.text.with_alpha(0.20 * a)),
                        (1.0, sp.text.with_alpha(0.0)),
                    ])?;
                    p.fill_rr_with(RectF::new(r.x + 14.0 * sc, ly - 0.5 * sc, r.w - 28.0 * sc, 1.0 * sc), 0.0, &g);
                }
                Row::Header { text, icon } => {
                    let x = r.x + 16.0 * sc - slide;
                    let is = 18.0 * sc;
                    let mut tx = x;
                    if let Some(b) = icon {
                        p.bitmap(b, RectF::new(x, y + (h - is) / 2.0, is, is), a);
                        tx += is + 9.0 * sc;
                    }
                    let c = sp.text.lerp(accent, 0.55).with_alpha(a);
                    let tw = p.measure(text, &self.fonts.header).min(r.x + r.w - tx - 16.0 * sc);
                    p.text(text, &self.fonts.header, RectF::new(tx, y, tw + 1.0, h), c);
                    // Trait qui prolonge le titre jusqu'au bord, façon interface de pilotage.
                    let lx = tx + tw + 10.0 * sc;
                    let rx = r.x + r.w - 16.0 * sc;
                    if rx > lx {
                        let g = p.linear(lx, 0.0, rx, 0.0, &[(0.0, accent.with_alpha(0.55 * a)), (1.0, accent.with_alpha(0.0))])?;
                        p.fill_rr_with(RectF::new(lx, y + h / 2.0 - 0.5 * sc, rx - lx, 1.0 * sc), 0.0, &g);
                    }
                }
                Row::Item { text, glyph, icon, danger, .. } => {
                    let hot = if *danger { DANGER } else { accent };
                    let lit = near.max(if *danger { 0.55 } else { 0.0 });
                    self.label(&p, r, y, h, a, slide, near, lit, hot, *glyph, icon.as_ref(), text, 14.0 * sc);
                }
                Row::Toggle { text, glyph, .. } => {
                    let t = self.anims[i].value.clamp(0.0, 1.0);
                    let right = r.x + r.w - 16.0 * sc;
                    let (tw, th) = (36.0 * sc, 20.0 * sc);
                    let tr = RectF::new(right - tw, y + (h - th) / 2.0, tw, th);
                    self.label(&p, r, y, h, a, slide, near, near.max(t * 0.6), accent, *glyph, None, text, tw + 28.0 * sc);
                    // Piste : grise éteinte, dégradé d'accent allumée, avec un halo.
                    let off_c = sp.text.with_alpha(0.16 * a);
                    p.fill_rr(tr, th / 2.0, off_c);
                    if t > 0.01 {
                        let g = p.linear(tr.x, 0.0, tr.x + tr.w, 0.0, &[(0.0, accent.with_alpha(0.55 * t * a)), (1.0, accent.with_alpha(t * a))])?;
                        p.fill_rr_with(tr, th / 2.0, &g);
                    }
                    p.stroke_rr(tr.inflate(-0.5 * sc), th / 2.0, sp.text.with_alpha(0.30 * a).lerp(accent.with_alpha(0.9 * a), t), 1.0 * sc);
                    let kr = 7.0 * sc;
                    let kx = tr.x + th / 2.0 + (tr.w - th) * t;
                    let ky = tr.y + th / 2.0;
                    if t > 0.01 {
                        p.glow(kx, ky, 14.0 * sc, accent.with_alpha(0.55 * t * a))?;
                    }
                    // Accent clair (pochette noir et blanc) : bouton sombre, sinon blanc sur blanc.
                    let knob = if accent.luminance() > 0.55 { Rgba::new(0.10, 0.10, 0.13, 1.0) } else { WHITE };
                    p.fill_ellipse(kx, ky, kr, kr, WHITE.lerp(knob, t).with_alpha(a));
                }
                Row::Choice { text, glyph, options, index, .. } => {
                    let t = self.anims[i].value.clamp(0.0, 1.0);
                    let value = options.get(*index).map(String::as_str).unwrap_or("");
                    let vw = p.measure(value, &self.fonts.text) + 22.0 * sc;
                    let right = r.x + r.w - 14.0 * sc;
                    let vr = RectF::new(right - vw, y + 6.0 * sc, vw, h - 12.0 * sc);
                    self.label(&p, r, y, h, a, slide, near, near, accent, *glyph, None, text, vw + 26.0 * sc);
                    p.fill_rr(vr, vr.h / 2.0, accent.with_alpha((0.14 + 0.16 * near) * a));
                    p.stroke_rr(vr.inflate(-0.5 * sc), vr.h / 2.0, accent.with_alpha(0.55 * a), 1.0 * sc);
                    // La nouvelle valeur entre par la droite.
                    let vc = sp.text.lerp(accent, 0.35).lerp(WHITE, if sp.light { 0.0 } else { 0.5 });
                    p.push_clip_rr(vr, vr.h / 2.0)?;
                    p.text(value, &self.fonts.value, vr.offset((1.0 - t) * 10.0 * sc, 0.0), vc.with_alpha(a * t));
                    p.pop_clip();
                }
            }
        }
        p.pop_clip();

        unsafe {
            dc.PopLayer();
            dc.SetTransform(&Matrix3x2::identity());
        }
        self.surface.end(gpu)
    }
}

impl State {
    /// Icône (ou glyphe) et libellé d'une ligne cliquable. `reserve` : place gardée à droite.
    #[allow(clippy::too_many_arguments)]
    fn label(
        &self,
        p: &Painter,
        r: RectF,
        y: f32,
        h: f32,
        a: f32,
        slide: f32,
        near: f32,
        lit: f32,
        hot: Rgba,
        glyph: char,
        icon: Option<&ID2D1Bitmap1>,
        text: &str,
        reserve: f32,
    ) {
        let sc = self.spec.scale;
        let text_c = self.spec.text;
        let x = r.x + 14.0 * sc - slide + near * 3.0 * sc;
        let gs = 18.0 * sc;
        let gx = x + 4.0 * sc;
        if let Some(b) = icon {
            p.bitmap(b, RectF::new(gx, y + (h - gs) / 2.0, gs, gs), a);
        } else {
            let gc = text_c.with_alpha(0.62).lerp(hot, lit);
            p.text(&glyph.to_string(), &self.fonts.glyph, RectF::new(gx, y, gs, h), gc.with_alpha(gc.a * a));
        }
        let tc = text_c.lerp(if self.spec.light { text_c } else { WHITE }, near);
        let tx = gx + gs + 12.0 * sc;
        p.text(text, &self.fonts.text, RectF::new(tx, y, (r.x + r.w - tx - reserve).max(0.0), h), tc.with_alpha(a));
    }
}

fn instance() -> windows::Win32::Foundation::HINSTANCE {
    unsafe { GetModuleHandleW(None).map(|h| h.into()).unwrap_or_default() }
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    MENU.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn is_button(msg: u32) -> bool {
    (WM_LBUTTONDOWN..=WM_MBUTTONDBLCLK).contains(&msg) || (WM_NCLBUTTONDOWN..=WM_NCMBUTTONDBLCLK).contains(&msg)
}

fn is_button_down(msg: u32) -> bool {
    matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN | WM_NCMBUTTONDOWN)
}

/// Affiche le menu et attend un choix. Renvoie l'identifiant choisi, ou 0 si le menu est fermé.
/// Le choix du dernier menu s'est fait au clic droit.
pub fn last_right() -> bool {
    RIGHT.with(|r| r.get())
}

pub fn run(gpu: Gpu, spec: Spec, act: &mut dyn FnMut(usize, usize)) -> usize {
    RIGHT.with(|r| r.set(false));
    if spec.rows.iter().all(|r| !clickable(r)) {
        return 0;
    }
    let Some(hwnd) = create(gpu, spec) else { return 0 };
    let mut quit = None;
    loop {
        let Some((animating, done)) = with(|s| (s.animating(), s.closing.is_some() && s.phases().1 >= 1.0)) else { break };
        if done {
            break;
        }
        let mut msg = MSG::default();
        if animating {
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                if msg.message == WM_QUIT {
                    quit = Some(msg.wParam.0 as i32);
                    break;
                }
                dispatch(hwnd, &msg);
            }
            if quit.is_some() {
                break;
            }
            with(|s| s.draw());
            apply(hwnd, act, false);
            // Cadence de l'écran : une image par rafraîchissement du compositeur.
            unsafe {
                let _ = DwmFlush();
            }
        } else {
            let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if r.0 == 0 {
                quit = Some(msg.wParam.0 as i32);
                break;
            }
            if r.0 < 0 {
                break;
            }
            dispatch(hwnd, &msg);
        }
    }
    apply(hwnd, act, true);
    let id = MENU.with(|m| m.borrow_mut().take()).and_then(|s| s.closing.map(|(_, id)| id)).unwrap_or(0);
    unsafe {
        let _ = DestroyWindow(hwnd);
        if let Some(code) = quit {
            PostQuitMessage(code);
        }
    }
    id
}

/// Applique les réglages en attente, hors de tout emprunt : `act` peut reconstruire le dock.
fn apply(menu: HWND, act: &mut dyn FnMut(usize, usize), all: bool) {
    let due = with(|s| s.due(all)).unwrap_or_default();
    if due.is_empty() {
        return;
    }
    for (id, v) in due {
        act(id, v);
    }
    // Le dock reconstruit est « au premier plan » lui aussi : le menu repasse devant.
    unsafe {
        let _ = SetWindowPos(menu, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

fn dispatch(menu: HWND, msg: &MSG) {
    // Clic sur une autre fenêtre de Prisme (le dock) : il ferme le menu et n'agit pas.
    if msg.hwnd != menu && is_button(msg.message) {
        if is_button_down(msg.message) {
            with(|s| s.finish(0));
        }
        return;
    }
    unsafe {
        let _ = TranslateMessage(msg);
        DispatchMessageW(msg);
    }
}

fn create(gpu: Gpu, spec: Spec) -> Option<HWND> {
    let sc = spec.scale;
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(menu_proc),
        hInstance: instance(),
        lpszClassName: w!("Prisme.Menu"),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) };

    let ui = if spec.win11 { "Segoe UI Variable Text" } else { "Segoe UI" };
    let display = if spec.win11 { "Segoe UI Variable Display" } else { "Segoe UI" };
    let glyphs = if spec.win11 { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
    let fonts = Fonts {
        text: text_format_leading(&gpu, ui, 13.0 * sc, DWRITE_FONT_WEIGHT_NORMAL).ok()?,
        header: text_format_leading(&gpu, display, 12.0 * sc, DWRITE_FONT_WEIGHT_BOLD).ok()?,
        glyph: text_format(&gpu, glyphs, 14.0 * sc, DWRITE_FONT_WEIGHT_NORMAL).ok()?,
        value: text_format(&gpu, ui, 12.0 * sc, DWRITE_FONT_WEIGHT_SEMI_BOLD).ok()?,
    };

    // Mise en page : hauteurs des lignes et largeur du texte le plus long.
    let pad = 6.0 * sc;
    let mut rows = Vec::with_capacity(spec.rows.len());
    let mut y = pad;
    let mut text_w: f32 = 0.0;
    {
        let p = Painter::new(&gpu).ok()?;
        for r in &spec.rows {
            let h = match r {
                Row::Sep => 11.0 * sc,
                Row::Header { text, icon } => {
                    let icon_w = if icon.is_some() { 27.0 * sc } else { 0.0 };
                    // En-tête : marges 16 + icône + texte + au moins 30 px de trait ; ramené à l'échelle des lignes (82 px hors texte).
                    text_w = text_w.max(p.measure(text, &fonts.header) + icon_w + 62.0 * sc - 82.0 * sc);
                    32.0 * sc
                }
                Row::Item { text, .. } => {
                    text_w = text_w.max(p.measure(text, &fonts.text));
                    34.0 * sc
                }
                Row::Toggle { text, .. } => {
                    text_w = text_w.max(p.measure(text, &fonts.text) + 56.0 * sc);
                    36.0 * sc
                }
                Row::Choice { text, options, .. } => {
                    let widest = options.iter().map(|o| p.measure(o, &fonts.text)).fold(0.0, f32::max);
                    text_w = text_w.max(p.measure(text, &fonts.text) + widest + 48.0 * sc);
                    36.0 * sc
                }
            };
            rows.push((y, h));
            y += h;
        }
    }
    let pw = (text_w + 82.0 * sc).clamp(230.0 * sc, 400.0 * sc).round();
    let ph = (y + pad).round();

    // Placement : à côté du curseur, du côté opposé au bord du dock, dans l'écran.
    let at = (spec.at.x as f32, spec.at.y as f32);
    let gap = 14.0 * sc;
    let (mut px, mut py) = match spec.edge {
        Edge::Bottom => (at.0 - pw / 2.0, at.1 - gap - ph),
        Edge::Top => (at.0 - pw / 2.0, at.1 + gap),
        Edge::Left => (at.0 + gap, at.1 - ph / 2.0),
        Edge::Right => (at.0 - gap - pw, at.1 - ph / 2.0),
    };
    let mon = spec.monitor;
    let edge_pad = 8.0 * sc;
    px = px.clamp(mon.left as f32 + edge_pad, (mon.right as f32 - edge_pad - pw).max(mon.left as f32 + edge_pad));
    py = py.clamp(mon.top as f32 + edge_pad, (mon.bottom as f32 - edge_pad - ph).max(mon.top as f32 + edge_pad));

    // Marge transparente autour du panneau pour l'ombre, l'aura et les crochets.
    let margin = (30.0 * sc).ceil();
    let wx = (px - margin).round() as i32;
    let wy = (py - margin).round() as i32;
    let ww = (pw + 2.0 * margin) as i32;
    let wh = (ph + 2.0 * margin) as i32;
    let panel = RectF::new(margin, margin, pw, ph);
    let origin = ((at.0 - wx as f32).clamp(panel.x, panel.x + pw), (at.1 - wy as f32).clamp(panel.y, panel.y + ph));

    let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP;
    let hwnd = unsafe { CreateWindowExW(ex, w!("Prisme.Menu"), w!("Prisme Menu"), WS_POPUP, wx, wy, ww, wh, None, None, Some(instance()), None).ok()? };
    let Ok(surface) = Surface::new(&gpu, hwnd, ww as u32, wh as u32) else {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return None;
    };
    let now = Instant::now();
    let mut state = State {
        hwnd,
        gpu,
        surface,
        fonts,
        spec,
        rows,
        panel,
        origin,
        win_pos: (wx, wy),
        start: now,
        last: now,
        hover: None,
        pill_y: Smooth::new(0.0, 22.0),
        pill_h: Smooth::new(0.0, 22.0),
        pill_a: Smooth::new(0.0, 16.0),
        tracking: false,
        closing: None,
        buttons_down: [true; 3],
        anims: Vec::new(),
        pending: Vec::new(),
    };
    state.anims = state
        .spec
        .rows
        .iter()
        .map(|r| match r {
            Row::Toggle { on, .. } => Smooth::new(if *on { 1.0 } else { 0.0 }, 18.0),
            _ => Smooth::new(1.0, 14.0),
        })
        .collect();
    // Première image (encore invisible) avant d'afficher la fenêtre : aucun éclair.
    state.draw();
    MENU.with(|m| *m.borrow_mut() = Some(state));
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        SetTimer(Some(hwnd), TIMER_WATCH, 30, None);
    }
    Some(hwnd)
}

fn client_xy(lp: LPARAM) -> (f32, f32) {
    ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32)
}

unsafe extern "system" fn menu_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = with(|s| {
        if s.hwnd != hwnd {
            return None;
        }
        match msg {
            WM_MOUSEMOVE => {
                if !s.tracking {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    s.tracking = unsafe { TrackMouseEvent(&mut t) }.is_ok();
                }
                let (x, y) = client_xy(lp);
                let h = s.row_at(x, y);
                s.set_hover(h);
                Some(0)
            }
            WM_MOUSELEAVE => {
                s.tracking = false;
                s.set_hover(None);
                Some(0)
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                let (x, y) = client_xy(lp);
                if !s.panel.contains(x, y) {
                    s.finish(0);
                }
                Some(0)
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let (x, y) = client_xy(lp);
                let h = s.row_at(x, y);
                RIGHT.with(|r| r.set(msg == WM_RBUTTONUP));
                if h.is_some() {
                    s.set_hover(h);
                    s.choose();
                }
                Some(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                match VIRTUAL_KEY(wp.0 as u16) {
                    VK_ESCAPE | VK_MENU | VK_LWIN | VK_RWIN => s.finish(0),
                    VK_UP => s.step_hover(-1),
                    VK_DOWN | VK_TAB => s.step_hover(1),
                    VK_RETURN | VK_SPACE => s.choose(),
                    _ => {}
                }
                Some(0)
            }
            WM_ACTIVATE => {
                if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                    s.finish(0);
                }
                Some(0)
            }
            WM_TIMER => {
                // Clic ailleurs, même si Windows a refusé de donner le focus au menu.
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                let inside = s.panel.contains((pt.x - s.win_pos.0) as f32, (pt.y - s.win_pos.1) as f32);
                for (i, vk) in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().enumerate() {
                    let down = unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000 != 0;
                    if down && !s.buttons_down[i] && !inside {
                        s.finish(0);
                    }
                    s.buttons_down[i] = down;
                }
                Some(0)
            }
            WM_MOUSEACTIVATE => Some(MA_ACTIVATE as isize),
            _ => None,
        }
    })
    .flatten();
    match handled {
        Some(r) => LRESULT(r),
        None => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
