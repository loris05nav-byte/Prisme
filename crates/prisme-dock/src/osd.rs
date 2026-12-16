//! Indicateur de volume : petite carte de verre au-dessus de la barre, le temps d'un réglage
//! à la molette. Elle apparaît en glissant, suit le niveau en douceur et repart très vite.

use prisme_core::{Edge, Rgba};
use prisme_render::{Gpu, GlassStyle, Painter, RectF, Surface, text_format};
use std::{cell::RefCell, mem::ManuallyDrop, time::Instant};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
use windows::core::w;
use windows_numerics::Matrix3x2;

pub struct Spec {
    /// Icône de l'appli dont on règle le volume (sinon : volume général, haut-parleur).
    pub icon: Option<ID2D1Bitmap1>,
    pub level: f32,
    pub muted: bool,
    /// Milieu du bord de la barre, sous la souris (écran).
    pub anchor: (f32, f32),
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

const OPEN: f32 = 0.20;
const CLOSE: f32 = 0.16;
/// Temps d'affichage après le dernier cran de molette.
const HOLD: f32 = 0.85;
const TIMER: usize = 1;
const WHITE: Rgba = Rgba::new(1.0, 1.0, 1.0, 1.0);

struct State {
    hwnd: HWND,
    gpu: Gpu,
    surface: Option<Surface>,
    glyph_font: IDWriteTextFormat,
    num_font: IDWriteTextFormat,
    font_scale: f32,
    spec: Option<Spec>,
    /// Niveau affiché, qui rejoint le vrai niveau en douceur.
    shown: f32,
    panel: RectF,
    win: (i32, i32, i32, i32),
    opened: Instant,
    last: Instant,
    tick_at: Instant,
    hiding: Option<Instant>,
    visible: bool,
}

thread_local! {
    static OSD: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    OSD.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn ease_out(t: f32, pow: i32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(pow)
}

fn instance() -> windows::Win32::Foundation::HINSTANCE {
    unsafe { GetModuleHandleW(None).map(|h| h.into()).unwrap_or_default() }
}

/// Affiche le niveau, ou met à jour l'indicateur déjà affiché (il reste alors un peu plus).
pub fn show(gpu: &Gpu, spec: Spec) {
    if OSD.with(|m| m.borrow().is_none()) {
        let Some(st) = create(gpu.clone(), spec.win11) else { return };
        OSD.with(|m| *m.borrow_mut() = Some(st));
    }
    with(|s| {
        let now = Instant::now();
        if !s.visible || s.hiding.is_some() {
            s.opened = now;
            s.shown = spec.level;
        }
        s.hiding = None;
        s.last = now;
        s.tick_at = now;
        s.spec = Some(spec);
        if s.layout().is_none() {
            s.hide_now();
            return;
        }
        s.visible = true;
        s.frame();
        unsafe {
            let (x, y, w, h) = s.win;
            let _ = SetWindowPos(s.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetTimer(Some(s.hwnd), TIMER, 8, None);
        }
    });
}

fn create(gpu: Gpu, win11: bool) -> Option<State> {
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(proc_),
        hInstance: instance(),
        lpszClassName: w!("Prisme.Volume"),
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) };
    // Transparente aux clics : l'indicateur ne gêne jamais ce qui est dessous.
    let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP;
    let hwnd = unsafe { CreateWindowExW(ex, w!("Prisme.Volume"), w!("Prisme Volume"), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance()), None).ok()? };
    let glyphs = if win11 { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
    let ui = if win11 { "Segoe UI Variable Display" } else { "Segoe UI" };
    let glyph_font = text_format(&gpu, glyphs, 18.0, DWRITE_FONT_WEIGHT_NORMAL).ok()?;
    let num_font = text_format(&gpu, ui, 15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD).ok()?;
    let now = Instant::now();
    Some(State {
        hwnd,
        gpu,
        surface: None,
        glyph_font,
        num_font,
        font_scale: 1.0,
        spec: None,
        shown: 0.0,
        panel: RectF::default(),
        win: (0, 0, 1, 1),
        opened: now,
        last: now,
        tick_at: now,
        hiding: None,
        visible: false,
    })
}

impl State {
    fn speed(&self) -> f32 {
        self.spec.as_ref().map_or(1.0, |s| s.speed.clamp(0.25, 3.0))
    }

    fn hide_now(&mut self) {
        self.visible = false;
        self.hiding = None;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn layout(&mut self) -> Option<()> {
        let spec = self.spec.as_ref()?;
        let s = spec.scale;
        if (s - self.font_scale).abs() > 0.01 {
            let glyphs = if spec.win11 { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
            let ui = if spec.win11 { "Segoe UI Variable Display" } else { "Segoe UI" };
            self.glyph_font = text_format(&self.gpu, glyphs, 18.0 * s, DWRITE_FONT_WEIGHT_NORMAL).ok()?;
            self.num_font = text_format(&self.gpu, ui, 15.0 * s, DWRITE_FONT_WEIGHT_SEMI_BOLD).ok()?;
            self.font_scale = s;
        }
        let (pw, ph) = ((248.0 * s).round(), (52.0 * s).round());
        let (ax, ay) = spec.anchor;
        let off = 12.0 * s;
        let (mut px, mut py) = match spec.edge {
            Edge::Bottom => (ax - pw / 2.0, ay - off - ph),
            Edge::Top => (ax - pw / 2.0, ay + off),
            Edge::Left => (ax + off, ay - ph / 2.0),
            Edge::Right => (ax - off - pw, ay - ph / 2.0),
        };
        let m = spec.monitor;
        let e = 8.0 * s;
        px = px.clamp(m.left as f32 + e, (m.right as f32 - e - pw).max(m.left as f32 + e));
        py = py.clamp(m.top as f32 + e, (m.bottom as f32 - e - ph).max(m.top as f32 + e));
        let margin = (26.0 * s).ceil();
        let (ww, wh) = ((pw + 2.0 * margin) as i32, (ph + 2.0 * margin) as i32);
        self.win = ((px - margin).round() as i32, (py - margin).round() as i32, ww, wh);
        self.panel = RectF::new(margin, margin, pw, ph);
        match self.surface.as_mut() {
            Some(sf) => sf.resize(&self.gpu, ww as u32, wh as u32).ok()?,
            None => self.surface = Some(Surface::new(&self.gpu, self.hwnd, ww as u32, wh as u32).ok()?),
        }
        Some(())
    }

    /// (apparition, disparition) dans 0..=1.
    fn phases(&self) -> (f32, f32) {
        let sp = self.speed();
        let open = (self.opened.elapsed().as_secs_f32() * sp / OPEN).min(1.0);
        let close = self.hiding.map_or(0.0, |t| (t.elapsed().as_secs_f32() * sp / CLOSE).min(1.0));
        (open, close)
    }

    fn tick(&mut self) {
        if !self.visible {
            return;
        }
        let dt = self.tick_at.elapsed().as_secs_f32().min(0.1);
        self.tick_at = Instant::now();
        let target = self.spec.as_ref().map_or(0.0, |s| s.level);
        self.shown += (target - self.shown) * (1.0 - (-dt * 22.0 * self.speed()).exp());
        if self.hiding.is_none() && self.last.elapsed().as_secs_f32() > HOLD {
            self.hiding = Some(Instant::now());
        }
        if self.phases().1 >= 1.0 {
            self.hide_now();
            return;
        }
        self.frame();
    }

    fn frame(&mut self) {
        let _ = self.paint();
    }

    fn paint(&mut self) -> windows::core::Result<()> {
        let (open, close) = self.phases();
        let Some(spec) = self.spec.as_ref() else { return Ok(()) };
        let Some(surface) = self.surface.as_mut() else { return Ok(()) };
        let gpu = &self.gpu;
        let s = spec.scale;
        let alpha = ease_out(open, 3) * (1.0 - ease_out(close, 2));
        // Glisse depuis la barre en grandissant légèrement ; repart en se retirant.
        let rise = (1.0 - ease_out(open, 4)) * 10.0 * s + ease_out(close, 2) * 6.0 * s;
        let (dx, dy) = match spec.edge {
            Edge::Bottom => (0.0, rise),
            Edge::Top => (0.0, -rise),
            Edge::Left => (-rise, 0.0),
            Edge::Right => (rise, 0.0),
        };
        let k = 0.9 + 0.1 * ease_out(open, 3) - 0.04 * ease_out(close, 2);
        let r = self.panel;
        let (cx, cy) = r.center();
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: cx - k * cx + dx, M32: cy - k * cy + dy };

        surface.begin(gpu)?;
        let p = Painter::new(gpu)?;
        let dc = &gpu.dc;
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
        let accent = spec.accent.with_alpha(1.0);
        let radius = r.h / 2.0;
        p.shadow(r, radius, 1.1, 14.0 * s, 8);
        for i in 0..3 {
            let d = (i as f32 + 1.0) * 2.0 * s;
            p.stroke_rr(r.inflate(d), radius + d, accent.with_alpha(0.08 * (1.0 - i as f32 / 3.0)), 2.0 * s);
        }
        let base = if spec.light { spec.tint.lerp(WHITE, 0.35) } else { spec.tint.lerp(Rgba::new(0.0, 0.0, 0.0, 1.0), 0.45) };
        let style = GlassStyle {
            tint: base.with_alpha(1.0),
            accent,
            opacity: 0.93,
            intensity: spec.intensity.max(0.6),
            border: 1.0 * s,
            highlights: true,
            fill_base: true,
            fill_exact: true,
            light_theme: spec.light,
        };
        p.glass(r, radius, &style)?;
        let top = p.linear(r.x, 0.0, r.x + r.w, 0.0, &[(0.0, accent.with_alpha(0.0)), (0.5, accent.with_alpha(0.9)), (1.0, accent.with_alpha(0.0))])?;
        p.fill_rr_with(RectF::new(r.x + radius, r.y + 0.5 * s, r.w - 2.0 * radius, 1.5 * s), 0.0, &top);

        let level = self.shown.clamp(0.0, 1.0);
        let muted = spec.muted;
        // Haut-parleur, avec le nombre d'ondes du niveau.
        let glyph = if muted || spec.level <= 0.0 {
            '\u{E74F}'
        } else if spec.level < 0.34 {
            '\u{E993}'
        } else if spec.level < 0.67 {
            '\u{E994}'
        } else {
            '\u{E995}'
        };
        let icon = RectF::new(r.x + 14.0 * s, r.y, 30.0 * s, r.h);
        match spec.icon.as_ref() {
            Some(b) => {
                let is = 22.0 * s;
                let (ix, iy) = icon.center();
                if !muted {
                    p.glow(ix, iy, is * 0.9, accent.with_alpha(0.35))?;
                }
                p.bitmap(b, RectF::new(ix - is / 2.0, iy - is / 2.0, is, is), if muted { 0.5 } else { 1.0 });
            }
            None => p.text(&glyph.to_string(), &self.glyph_font, icon, spec.text.with_alpha(if muted { 0.55 } else { 0.95 })),
        }

        // Jauge néon : piste graduée, remplissage dégradé, tête lumineuse.
        let tx = icon.x + icon.w + 10.0 * s;
        let num_w = 46.0 * s;
        let tw = r.x + r.w - num_w - 12.0 * s - tx;
        let th = 6.0 * s;
        let ty = r.y + (r.h - th) / 2.0;
        let track = RectF::new(tx, ty, tw, th);
        p.fill_rr(track, th / 2.0, spec.text.with_alpha(0.12));
        for i in 1..10 {
            let x = tx + tw * i as f32 / 10.0;
            p.fill_rr(RectF::new(x - 0.5 * s, ty + th + 4.0 * s, 1.0 * s, 3.0 * s), 0.0, spec.text.with_alpha(0.16));
        }
        let fw = tw * level;
        let fill_col = if muted { spec.text.with_alpha(0.35) } else { accent };
        if fw > 0.5 {
            let fill = p.linear(tx, 0.0, tx + tw, 0.0, &[(0.0, fill_col.with_alpha(0.45)), (1.0, fill_col)])?;
            p.fill_rr_with(RectF::new(tx, ty, fw.max(th), th), th / 2.0, &fill);
        }
        let hx = tx + fw;
        let hy = ty + th / 2.0;
        if !muted {
            p.glow(hx, hy, 14.0 * s, accent.with_alpha(0.55))?;
        }
        p.fill_ellipse(hx, hy, 5.5 * s, 5.5 * s, WHITE.lerp(fill_col, 0.25).with_alpha(1.0));

        // Pourcentage.
        let txt = if muted { "Muet".to_string() } else { format!("{}", (level * 100.0).round() as i32) };
        p.text(&txt, &self.num_font, RectF::new(r.x + r.w - num_w - 8.0 * s, r.y, num_w, r.h), spec.text.with_alpha(0.95));

        unsafe {
            dc.PopLayer();
            dc.SetTransform(&Matrix3x2::identity());
        }
        surface.end(gpu)
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            with(|s| {
                if s.hwnd == hwnd {
                    s.tick();
                }
            });
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
