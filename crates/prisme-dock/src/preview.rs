//! Aperçu des fenêtres d'une appli, au survol prolongé de son icône.
//!
//! Les miniatures sont celles de Windows (DWM) : le vrai contenu des fenêtres, en direct, composé
//! par le GPU, sans capture d'écran. Prisme dessine autour une carte de verre dans le thème du dock,
//! percée à l'emplacement exact des miniatures pour qu'elles restent visibles quel que soit l'ordre
//! de composition. Clic : la fenêtre passe au premier plan ; × ou clic du milieu : elle se ferme.

use prisme_core::{Edge, Rgba};
use prisme_render::{Gpu, GlassStyle, Painter, RectF, Surface, text_format, text_format_leading};
use prisme_win::windows_list;
use std::{cell::RefCell, mem::ManuallyDrop, time::Instant};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
        Dwm::*,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
use windows::core::w;
use windows_numerics::Matrix3x2;

pub struct Win {
    pub hwnd: isize,
    pub title: String,
    pub minimized: bool,
}

pub struct Spec {
    /// (dock, élément) survolé : un même aperçu n'est pas reconstruit.
    pub key: (usize, usize),
    pub windows: Vec<Win>,
    pub icon: Option<ID2D1Bitmap1>,
    /// Milieu du bord de la barre, au-dessus de l'icône (écran).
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

const OPEN: f32 = 0.22;
const CLOSE: f32 = 0.14;
/// Délai de grâce : le temps d'aller de l'icône à l'aperçu sans qu'il disparaisse.
const GRACE: f32 = 0.30;
const TIMER: usize = 1;
const DANGER: Rgba = Rgba::new(1.0, 0.36, 0.42, 1.0);
const WHITE: Rgba = Rgba::new(1.0, 1.0, 1.0, 1.0);
const MAX_WINDOWS: usize = 6;

struct Thumb {
    hwnd: HWND,
    title: String,
    /// Miniature DWM (`None` : fenêtre réduite, l'icône la remplace).
    id: Option<isize>,
    slot: RectF,
    img: RectF,
    close: RectF,
}

struct State {
    hwnd: HWND,
    gpu: Gpu,
    surface: Option<Surface>,
    title_font: IDWriteTextFormat,
    glyph_font: IDWriteTextFormat,
    spec: Option<Spec>,
    thumbs: Vec<Thumb>,
    panel: RectF,
    win: (i32, i32, i32, i32),
    opened: Instant,
    /// Changement d'appli pendant l'aperçu : fondu court du contenu.
    swapped: Option<Instant>,
    hiding: Option<Instant>,
    visible: bool,
    /// Le dock survole toujours l'icône.
    dock_hover: bool,
    outside_since: Option<Instant>,
    hover: Option<usize>,
    hover_close: bool,
    /// Glisser-déposer : case survolée et depuis quand (la fenêtre passe devant après un instant).
    drop: Option<(usize, Instant)>,
}

thread_local! {
    static PREVIEW: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    PREVIEW.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn ease_out(t: f32, pow: i32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(pow)
}

fn instance() -> windows::Win32::Foundation::HINSTANCE {
    unsafe { GetModuleHandleW(None).map(|h| h.into()).unwrap_or_default() }
}

/// L'aperçu est affiché (ou en train d'apparaître).
pub fn visible() -> bool {
    with(|s| s.visible && s.hiding.is_none()).unwrap_or(false)
}

/// Affiche l'aperçu de cette appli, ou le garde s'il est déjà le bon.
pub fn show(gpu: &Gpu, spec: Spec) {
    if spec.windows.is_empty() {
        return;
    }
    if PREVIEW.with(|m| m.borrow().is_none()) {
        let Some(st) = create(gpu.clone(), spec.win11) else { return };
        PREVIEW.with(|m| *m.borrow_mut() = Some(st));
    }
    with(|s| {
        s.dock_hover = true;
        s.outside_since = None;
        let same = s.visible
            && s.hiding.is_none()
            && s.spec.as_ref().is_some_and(|o| o.key == spec.key && o.windows.iter().map(|w| w.hwnd).eq(spec.windows.iter().map(|w| w.hwnd)));
        if same {
            return;
        }
        let was_shown = s.visible && s.hiding.is_none();
        s.unregister();
        s.spec = Some(spec);
        if s.layout().is_none() {
            s.unregister();
            s.hide_now();
            return;
        }
        let now = Instant::now();
        if was_shown {
            s.swapped = Some(now);
        } else {
            s.opened = now;
            s.swapped = None;
        }
        s.hiding = None;
        s.hover = None;
        s.visible = true;
        s.frame();
        unsafe {
            let (x, y, w, h) = s.win;
            let _ = SetWindowPos(s.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetTimer(Some(s.hwnd), TIMER, 8, None);
        }
    });
}

/// Le dock ne survole plus l'icône : l'aperçu part après le délai de grâce, sauf si la souris y est.
pub fn release() {
    with(|s| s.dock_hover = false);
}

/// Disparition immédiate (menu ouvert, icône déplacée…), en fondu.
/// Sans fondu : avant une animation qui bloque le fil (effet aspirateur).
pub fn hide_now() {
    with(|s| {
        if s.visible {
            s.hide_now();
        }
    });
}

pub fn hide() {
    with(|s| {
        if s.visible && s.hiding.is_none() {
            s.hiding = Some(Instant::now());
        }
    });
}

fn create(gpu: Gpu, win11: bool) -> Option<State> {
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(proc_),
        hInstance: instance(),
        lpszClassName: w!("Prisme.Preview"),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) };
    let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
    let hwnd = unsafe { CreateWindowExW(ex, w!("Prisme.Preview"), w!("Prisme Preview"), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance()), None).ok()? };
    let ui = if win11 { "Segoe UI Variable Text" } else { "Segoe UI" };
    let glyphs = if win11 { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
    // Polices à l'échelle 1 : recréées à la bonne taille au premier affichage.
    let title_font = text_format_leading(&gpu, ui, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD).ok()?;
    let glyph_font = text_format(&gpu, glyphs, 10.0, DWRITE_FONT_WEIGHT_NORMAL).ok()?;
    let now = Instant::now();
    Some(State {
        hwnd,
        gpu,
        surface: None,
        title_font,
        glyph_font,
        spec: None,
        thumbs: Vec::new(),
        panel: RectF::default(),
        win: (0, 0, 1, 1),
        opened: now,
        swapped: None,
        hiding: None,
        visible: false,
        dock_hover: false,
        outside_since: None,
        hover: None,
        hover_close: false,
        drop: None,
    })
}

impl State {
    fn speed(&self) -> f32 {
        self.spec.as_ref().map_or(1.0, |s| s.speed.clamp(0.25, 3.0))
    }

    fn unregister(&mut self) {
        for t in self.thumbs.drain(..) {
            if let Some(id) = t.id {
                unsafe {
                    let _ = DwmUnregisterThumbnail(id);
                }
            }
        }
    }

    fn hide_now(&mut self) {
        self.unregister();
        self.visible = false;
        self.hiding = None;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Miniatures, tailles et position de la fenêtre.
    fn layout(&mut self) -> Option<()> {
        let spec = self.spec.as_ref()?;
        let s = spec.scale;
        // Police à l'échelle de l'écran du dock.
        let ui = if spec.win11 { "Segoe UI Variable Text" } else { "Segoe UI" };
        let glyphs = if spec.win11 { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
        self.title_font = text_format_leading(&self.gpu, ui, 12.0 * s, DWRITE_FONT_WEIGHT_SEMI_BOLD).ok()?;
        self.glyph_font = text_format(&self.gpu, glyphs, 9.0 * s, DWRITE_FONT_WEIGHT_NORMAL).ok()?;

        // Proportions de chaque fenêtre (miniature DWM enregistrée tout de suite).
        let mut raw = Vec::new();
        for wi in spec.windows.iter().take(MAX_WINDOWS) {
            let hwnd = HWND(wi.hwnd as _);
            let id = if wi.minimized { None } else { unsafe { DwmRegisterThumbnail(self.hwnd, hwnd).ok() } };
            let aspect = id
                .and_then(|id| unsafe { DwmQueryThumbnailSourceSize(id).ok() })
                .filter(|z| z.cx > 50 && z.cy > 50)
                .map_or(16.0 / 10.0, |z| z.cx as f32 / z.cy as f32);
            raw.push((hwnd, wi.title.clone(), id, aspect.clamp(0.5, 2.6)));
        }
        if raw.is_empty() {
            return None;
        }
        let pad = 10.0 * s;
        let gap = 8.0 * s;
        let title_h = 26.0 * s;
        let inner = 6.0 * s;
        let mon_w = (spec.monitor.right - spec.monitor.left) as f32 - 40.0 * s;
        let mut th = 128.0 * s;
        // Largeur de chaque case selon les proportions de la fenêtre, bornée.
        let widths = |th: f32| -> Vec<f32> { raw.iter().map(|r| (th * r.3).clamp(th * 1.17, th * 1.95)).collect() };
        let total = |ws: &[f32]| ws.iter().map(|w| w + 2.0 * inner).sum::<f32>() + gap * (ws.len() as f32 - 1.0) + 2.0 * pad;
        let mut ws = widths(th);
        if total(&ws) > mon_w {
            th *= mon_w / total(&ws);
            ws = widths(th);
        }
        let pw = total(&ws).round();
        let ph = (2.0 * pad + title_h + th + 2.0 * inner).round();

        // Placement contre la barre, centré sur l'icône, dans l'écran.
        let (ax, ay) = spec.anchor;
        let off = 10.0 * s;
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
        let margin = (28.0 * s).ceil();
        let (wx, wy) = ((px - margin).round() as i32, (py - margin).round() as i32);
        let (ww, wh) = ((pw + 2.0 * margin) as i32, (ph + 2.0 * margin) as i32);
        self.win = (wx, wy, ww, wh);
        self.panel = RectF::new(margin, margin, pw, ph);

        let mut x = margin + pad;
        let y = margin + pad;
        for ((hwnd, title, id, aspect), w) in raw.into_iter().zip(ws) {
            let slot = RectF::new(x, y, w + 2.0 * inner, title_h + th + 2.0 * inner);
            // Miniature ajustée dans sa case, proportions gardées.
            let (bw, bh) = (w, th);
            let (iw, ih) = if bw / bh > aspect { (bh * aspect, bh) } else { (bw, bw / aspect) };
            let img = RectF::new((x + inner + (bw - iw) / 2.0).round(), (y + inner + title_h + (bh - ih) / 2.0).round(), iw.round(), ih.round());
            let cs = 20.0 * s;
            let close = RectF::new(slot.x + slot.w - inner - cs, y + inner + (title_h - cs) / 2.0 - 2.0 * s, cs, cs);
            self.thumbs.push(Thumb { hwnd, title, id, slot, img, close });
            x += slot.w + gap;
        }
        match self.surface.as_mut() {
            Some(sf) => sf.resize(&self.gpu, ww as u32, wh as u32).ok()?,
            None => self.surface = Some(Surface::new(&self.gpu, self.hwnd, ww as u32, wh as u32).ok()?),
        }
        Some(())
    }

    /// (apparition, fondu du contenu, disparition) dans 0..=1.
    fn phases(&self) -> (f32, f32, f32) {
        let sp = self.speed();
        let open = (self.opened.elapsed().as_secs_f32() * sp / OPEN).min(1.0);
        let swap = self.swapped.map_or(1.0, |t| (t.elapsed().as_secs_f32() * sp / OPEN).min(1.0));
        let close = self.hiding.map_or(0.0, |t| (t.elapsed().as_secs_f32() * sp / CLOSE).min(1.0));
        (open, swap, close)
    }

    fn tick(&mut self) {
        if !self.visible {
            return;
        }
        // Souris sur l'aperçu, ou le dock survole l'icône : il reste ; sinon il part après la grâce.
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let (lx, ly) = ((pt.x - self.win.0) as f32, (pt.y - self.win.1) as f32);
        let inside = self.panel.inflate(4.0).contains(lx, ly);
        if self.dock_hover || inside {
            self.outside_since = None;
        } else if self.outside_since.get_or_insert_with(Instant::now).elapsed().as_secs_f32() > GRACE {
            self.outside_since = None;
            if self.hiding.is_none() {
                self.hiding = Some(Instant::now());
            }
        }
        let hover = if inside { self.thumbs.iter().position(|t| t.slot.contains(lx, ly)) } else { None };
        let hover_close = hover.is_some_and(|i| self.thumbs[i].close.inflate(3.0).contains(lx, ly));
        // Glisser-déposer au-dessus d'une miniature : sa fenêtre passe devant pour y déposer.
        let held = unsafe {
            use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
            let vk = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
            GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0
        };
        match (held, hover) {
            (true, Some(i)) => match self.drop {
                Some((d, t)) if d == i => {
                    if t.elapsed().as_secs_f32() >= 0.55 && self.hiding.is_none() {
                        windows_list::activate(self.thumbs[i].hwnd);
                        self.hiding = Some(Instant::now());
                        self.dock_hover = false;
                        self.drop = None;
                    }
                }
                _ => self.drop = Some((i, Instant::now())),
            },
            _ => self.drop = None,
        }
        let changed = hover != self.hover || hover_close != self.hover_close;
        self.hover = hover;
        self.hover_close = hover_close;
        let (open, swap, close) = self.phases();
        if close >= 1.0 {
            self.hide_now();
            return;
        }
        if changed || open < 1.0 || swap < 1.0 || self.hiding.is_some() {
            self.frame();
        }
    }

    /// Une image : carte de verre + miniatures DWM placées au même endroit.
    fn frame(&mut self) {
        let (open, swap, close) = self.phases();
        let Some(spec) = self.spec.as_ref() else { return };
        let s = spec.scale;
        let alpha = ease_out(open, 3) * (1.0 - ease_out(close, 2));
        let content = alpha * ease_out(swap, 3);
        // Glisse depuis la barre.
        let rise = (1.0 - ease_out(open, 4)) * 12.0 * s + ease_out(close, 2) * 6.0 * s;
        let (dx, dy) = match spec.edge {
            Edge::Bottom => (0.0, rise),
            Edge::Top => (0.0, -rise),
            Edge::Left => (-rise, 0.0),
            Edge::Right => (rise, 0.0),
        };
        for t in &self.thumbs {
            let Some(id) = t.id else { continue };
            let r = t.img.offset(dx, dy);
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT { left: r.x as i32, top: r.y as i32, right: (r.x + r.w) as i32, bottom: (r.y + r.h) as i32 },
                opacity: (content * 255.0).round() as u8,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(id, &props);
            }
        }
        let _ = self.paint(alpha, content, dx, dy);
    }

    fn paint(&mut self, alpha: f32, content: f32, dx: f32, dy: f32) -> windows::core::Result<()> {
        let Some(spec) = self.spec.as_ref() else { return Ok(()) };
        let Some(surface) = self.surface.as_mut() else { return Ok(()) };
        let gpu = &self.gpu;
        let s = spec.scale;
        surface.begin(gpu)?;
        let p = Painter::new(gpu)?;
        let dc = &gpu.dc;
        let shift = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: dx, M32: dy };

        // Carte percée aux miniatures (remplissage alterné) : elles restent visibles dessous.
        let r = self.panel;
        let radius = 14.0 * s;
        let mut geos: Vec<Option<ID2D1Geometry>> = Vec::new();
        unsafe {
            let big = D2D_RECT_F { left: -1e5, top: -1e5, right: 1e5, bottom: 1e5 };
            geos.push(Some(gpu.d2d_factory.CreateRectangleGeometry(&big)?.into()));
            for t in self.thumbs.iter().filter(|t| t.id.is_some()) {
                let h = D2D_RECT_F { left: t.img.x, top: t.img.y, right: t.img.x + t.img.w, bottom: t.img.y + t.img.h };
                geos.push(Some(gpu.d2d_factory.CreateRectangleGeometry(&h)?.into()));
            }
        }
        let mask: ID2D1Geometry = unsafe { gpu.d2d_factory.CreateGeometryGroup(D2D1_FILL_MODE_ALTERNATE, &geos)?.into() };
        let layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
            geometricMask: ManuallyDrop::new(Some(mask)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED,
            maskTransform: Matrix3x2::identity(),
            opacity: alpha,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            dc.SetTransform(&shift);
            dc.PushLayer(&layer, None::<&ID2D1Layer>);
        }
        let accent = spec.accent.with_alpha(1.0);
        p.shadow(r, radius, 1.1, 16.0 * s, 8);
        for i in 0..3 {
            let d = (i as f32 + 1.0) * 2.0 * s;
            p.stroke_rr(r.inflate(d), radius + d, accent.with_alpha(0.07 * (1.0 - i as f32 / 3.0)), 2.0 * s);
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

        for (i, t) in self.thumbs.iter().enumerate() {
            let hot = self.hover == Some(i);
            let sr = t.slot;
            if hot {
                p.glow(sr.x + sr.w / 2.0, sr.y + sr.h, sr.w * 0.55, accent.with_alpha(0.25 * content))?;
                p.fill_rr(sr, 10.0 * s, accent.with_alpha(0.16 * content));
                p.stroke_rr(sr.inflate(-0.5 * s), 9.5 * s, accent.with_alpha(0.65 * content), 1.2 * s);
            } else {
                p.fill_rr(sr, 10.0 * s, spec.text.with_alpha(0.05 * content));
            }
            // Titre, avec l'icône de l'appli.
            let is = 16.0 * s;
            let tx0 = sr.x + 8.0 * s;
            let ty = sr.y + 6.0 * s;
            let th = 26.0 * s;
            let mut tx = tx0;
            if let Some(b) = spec.icon.as_ref() {
                p.bitmap(b, RectF::new(tx, ty + (th - is) / 2.0, is, is), content);
                tx += is + 7.0 * s;
            }
            let right = if hot { t.close.x - 4.0 * s } else { sr.x + sr.w - 8.0 * s };
            let tc = spec.text.lerp(if spec.light { spec.text } else { WHITE }, if hot { 1.0 } else { 0.0 });
            p.text(&t.title, &self.title_font, RectF::new(tx, ty, (right - tx).max(0.0), th), tc.with_alpha(content * if hot { 1.0 } else { 0.85 }));
            if hot {
                let c = t.close;
                let (cx, cy) = c.center();
                if self.hover_close {
                    p.glow(cx, cy, c.w, DANGER.with_alpha(0.45 * content))?;
                    p.fill_ellipse(cx, cy, c.w / 2.0, c.h / 2.0, DANGER.with_alpha(0.95 * content));
                } else {
                    p.fill_ellipse(cx, cy, c.w / 2.0, c.h / 2.0, spec.text.with_alpha(0.14 * content));
                }
                p.text("\u{E8BB}", &self.glyph_font, c, WHITE.with_alpha(content));
            }
            // Fenêtre réduite : pas de miniature, l'icône de l'appli à la place.
            if t.id.is_none() {
                let ir = RectF::new(sr.x + 6.0 * s, sr.y + 6.0 * s + th, sr.w - 12.0 * s, sr.h - 12.0 * s - th);
                p.fill_rr(ir, 8.0 * s, spec.text.with_alpha(0.06 * content));
                if let Some(b) = spec.icon.as_ref() {
                    let z = 44.0 * s;
                    let (cx, cy) = ir.center();
                    p.bitmap(b, RectF::new(cx - z / 2.0, cy - z / 2.0, z, z), 0.85 * content);
                }
            }
        }
        unsafe {
            dc.PopLayer();
            dc.SetTransform(&Matrix3x2::identity());
        }
        surface.end(gpu)
    }

    fn click(&mut self, x: f32, y: f32, middle: bool) {
        let Some(t) = self.thumbs.iter().find(|t| t.slot.contains(x, y)) else { return };
        let hwnd = t.hwnd;
        if middle || t.close.inflate(3.0).contains(x, y) {
            windows_list::close(hwnd);
        } else {
            windows_list::activate(hwnd);
        }
        self.hiding = Some(Instant::now());
        self.dock_hover = false;
    }
}

fn client_xy(lp: LPARAM) -> (f32, f32) {
    ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32)
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = with(|s| {
        if s.hwnd != hwnd {
            return None;
        }
        match msg {
            WM_TIMER => {
                s.tick();
                Some(0)
            }
            WM_MOUSEMOVE => {
                s.tick();
                Some(0)
            }
            WM_LBUTTONUP | WM_MBUTTONUP => {
                let (x, y) = client_xy(lp);
                s.click(x, y, msg == WM_MBUTTONUP);
                Some(0)
            }
            WM_MOUSEACTIVATE => Some(MA_NOACTIVATE as isize),
            _ => None,
        }
    })
    .flatten();
    match handled {
        Some(r) => LRESULT(r),
        None => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
