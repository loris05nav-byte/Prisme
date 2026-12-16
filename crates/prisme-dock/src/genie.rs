//! Animation « aspirateur » des fenêtres, depuis le dock.
//!
//! Réduction : l'image de la fenêtre est capturée juste avant, puis découpée en fines bandes
//! qui s'étranglent et filent dans l'icône, le côté du dock d'abord, en accélérant.
//! Réouverture : l'écran est figé, la fenêtre est rouverte dessous et capturée, puis son image
//! (en bandes) jaillit de l'icône jusqu'à sa place.
//! L'animation de Windows est coupée pour cette fenêtre le temps de la nôtre.
//!
//! Chaque animation est jouée d'un trait (~0,45 s, à la cadence de l'écran) : le dock attend.

use prisme_core::{Edge, Rgba};
use prisme_render::{Gpu, Painter, RectF, Surface};
use prisme_win::{capture, windows_list};
use std::{cell::RefCell, time::Instant};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::{
        Direct2D::ID2D1Bitmap1,
        Dwm::{DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE, DwmFlush, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties},
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
use windows::core::w;

pub struct Spec {
    /// Icône de l'appli dans le dock (écran).
    pub icon: RectF,
    pub edge: Edge,
    /// Écran du dock.
    pub monitor: RECT,
    pub speed: f32,
    pub accent: Rgba,
    /// Fenêtre du dock juste au-dessus de l'animation : la fenêtre disparaît sous la barre.
    pub below: HWND,
}

const MINIMIZE: f32 = 0.42;
const RESTORE: f32 = 0.46;
const APPEAR: f32 = 0.36;
/// Bandes de l'image capturée : ~4 px chacune, pour un entonnoir sans marches visibles.
fn strips(edge: Edge, win: RectF) -> usize {
    let len = if edge.is_vertical() { win.w } else { win.h };
    ((len / 4.0) as usize).clamp(64, 320)
}

struct Overlay {
    hwnd: HWND,
    surface: Surface,
    rect: RECT,
}

thread_local! {
    static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) };
}

fn instance() -> windows::Win32::Foundation::HINSTANCE {
    unsafe { GetModuleHandleW(None).map(|h| h.into()).unwrap_or_default() }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// Fenêtre plein écran transparente aux clics, réutilisée d'une animation à l'autre.
fn take_overlay(gpu: &Gpu, rect: RECT) -> Option<Overlay> {
    let (w, h) = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
    if let Some(mut o) = OVERLAY.with(|m| m.borrow_mut().take()) {
        if o.rect != rect {
            o.surface.resize(gpu, w, h).ok()?;
            o.rect = rect;
        }
        return Some(o);
    }
    let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc_), hInstance: instance(), lpszClassName: w!("Prisme.Genie"), ..Default::default() };
    unsafe { RegisterClassExW(&wc) };
    let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP;
    let hwnd = unsafe { CreateWindowExW(ex, w!("Prisme.Genie"), w!("Prisme Genie"), WS_POPUP, rect.left, rect.top, w as i32, h as i32, None, None, Some(instance()), None).ok()? };
    match Surface::new(gpu, hwnd, w, h) {
        Ok(surface) => Some(Overlay { hwnd, surface, rect }),
        Err(_) => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            None
        }
    }
}

fn show(o: &Overlay, below: HWND) {
    let r = o.rect;
    unsafe {
        // Juste sous la barre (elle-même au premier plan) : la fenêtre file sous le verre.
        let _ = SetWindowPos(o.hwnd, Some(below), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

/// Repasse au-dessus de tout : une fenêtre qui naît peut être placée par Windows au-dessus
/// même des fenêtres « toujours au premier plan ».
fn raise(o: &Overlay) {
    unsafe {
        let _ = SetWindowPos(o.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

fn put_back(o: Overlay) {
    unsafe {
        let _ = ShowWindow(o.hwnd, SW_HIDE);
    }
    OVERLAY.with(|m| *m.borrow_mut() = Some(o));
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Côté opposé au dock, côté du dock, et intervalle en travers, d'un rectangle.
fn ends(edge: Edge, r: RectF) -> (f32, f32, f32, f32) {
    match edge {
        Edge::Bottom => (r.y, r.y + r.h, r.x, r.x + r.w),
        Edge::Top => (r.y + r.h, r.y, r.x, r.x + r.w),
        Edge::Right => (r.x, r.x + r.w, r.y, r.y + r.h),
        Edge::Left => (r.x + r.w, r.x, r.y, r.y + r.h),
    }
}

/// Rectangle à partir d'un intervalle le long de l'axe d'aspiration et d'un intervalle en travers.
fn rect(edge: Edge, along: (f32, f32), across: (f32, f32)) -> RectF {
    let (a0, a1) = (along.0.min(along.1), along.0.max(along.1));
    if edge.is_vertical() { RectF::new(a0, across.0, a1 - a0, across.1 - across.0) } else { RectF::new(across.0, a0, across.1 - across.0, a1 - a0) }
}

/// Bande `j` sur `n` de la fenêtre `win`, à l'avancement `p` (0 = fenêtre, 1 = dans l'icône) :
/// (bande source le long de l'axe, en fractions côté opposé → côté dock ; destination ; opacité).
/// Le côté du dock est aspiré d'abord : il s'étrangle à la largeur de l'icône puis file en
/// accélérant, et le reste de la fenêtre suit en entonnoir.
fn strip(edge: Edge, win: RectF, icon: RectF, p: f32, j: usize, n: usize) -> ((f32, f32), RectF, f32) {
    const LEAD: f32 = 1.2;
    let (wf, wn, wa0, wa1) = ends(edge, win);
    let (if_, in_, ia0, ia1) = ends(edge, icon);
    let bound = |v: f32| {
        let q = (p * (1.0 + LEAD) - (1.0 - v) * LEAD).clamp(0.0, 1.0);
        let squeeze = smooth(q * 1.6);
        let travel = q * q;
        (lerp(lerp(wf, wn, v), lerp(if_, in_, v), travel), lerp(wa0, ia0, squeeze), lerp(wa1, ia1, squeeze), q)
    };
    let (v0, v1) = (j as f32 / n as f32, (j + 1) as f32 / n as f32);
    let (b0, b1) = (bound(v0), bound(v1));
    // Recouvrement d'un pixel : pas de fente entre deux bandes.
    let along = if b1.0 >= b0.0 { (b0.0 - 0.5, b1.0 + 0.5) } else { (b0.0 + 0.5, b1.0 - 0.5) };
    let dst = rect(edge, along, ((b0.1 + b1.1) / 2.0, (b0.2 + b1.2) / 2.0));
    // Une bande arrivée dans l'icône s'y éteint.
    let alpha = 1.0 - smooth(((b0.3 + b1.3) / 2.0 - 0.82) / 0.18);
    ((v0, v1), dst, alpha)
}

/// Partie de `win` (écran) correspondant à la bande `f` (fractions côté opposé → côté dock).
fn band(edge: Edge, win: RectF, f: (f32, f32)) -> RectF {
    let (far, near, a0, a1) = ends(edge, win);
    rect(edge, (lerp(far, near, f.0), lerp(far, near, f.1)), (a0, a1))
}

fn to_rect(r: RECT) -> RectF {
    RectF::new(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
}

/// L'image `bmp` de la fenêtre `win` (écran), découpée en bandes à l'avancement `p`.
fn paint_strips(pa: &Painter, bmp: &ID2D1Bitmap1, win: RectF, spec: &Spec, p: f32, origin: (f32, f32)) {
    let n = strips(spec.edge, win);
    for j in 0..n {
        let (f, dst, a) = strip(spec.edge, win, spec.icon, p, j, n);
        if a <= 0.0 || dst.w < 0.1 || dst.h < 0.1 {
            continue;
        }
        let src = band(spec.edge, win, f).offset(-win.x, -win.y);
        pa.bitmap_part(bmp, dst.offset(-origin.0, -origin.1), src, a);
    }
}

/// Éclat de l'icône : quand la fenêtre y entre, ou quand elle en jaillit.
fn flash(p: &Painter, spec: &Spec, origin: (f32, f32), k: f32) {
    if k <= 0.01 {
        return;
    }
    let (cx, cy) = spec.icon.center();
    let r = spec.icon.w.max(spec.icon.h) * (0.7 + 0.6 * k);
    let _ = p.glow(cx - origin.0, cy - origin.1, r, spec.accent.with_alpha(0.55 * k));
}

/// Fenêtre capturée et affichée par-dessus elle-même, prête à être aspirée.
pub struct Suck {
    o: Overlay,
    bmp: ID2D1Bitmap1,
    win: RectF,
    hwnd: HWND,
    spec: Spec,
}

fn suck_frame(gpu: &Gpu, s: &mut Suck, p: f32, glow: f32) -> windows::core::Result<()> {
    let origin = (s.spec.monitor.left as f32, s.spec.monitor.top as f32);
    s.o.surface.begin(gpu)?;
    let pa = Painter::new(gpu)?;
    paint_strips(&pa, &s.bmp, s.win, &s.spec, p, origin);
    flash(&pa, &s.spec, origin, glow);
    s.o.surface.end(gpu)
}

/// Capture la fenêtre et l'affiche exactement à sa place : elle peut alors disparaître.
pub fn grab(gpu: &Gpu, hwnd: HWND, spec: Spec) -> Option<Suck> {
    let fr = windows_list::frame_bounds(hwnd)?;
    let m = spec.monitor;
    let vis = RECT { left: fr.left.max(m.left), top: fr.top.max(m.top), right: fr.right.min(m.right), bottom: fr.bottom.min(m.bottom) };
    let img = capture::screen(vis)?;
    let bmp = gpu.bitmap(img.width, img.height, &img.pixels).ok()?;
    let o = take_overlay(gpu, m)?;
    let mut s = Suck { o, bmp, win: to_rect(vis), hwnd, spec };
    if suck_frame(gpu, &mut s, 0.0, 0.0).is_err() {
        put_back(s.o);
        return None;
    }
    show(&s.o, s.spec.below);
    flush(1);
    windows_list::set_transitions(hwnd, false);
    Some(s)
}

/// Comme `grab`, pour une fenêtre déjà réduite (par son bouton « – ») : l'image que Windows
/// garde d'elle est reposée à sa place `full` le temps de la capturer.
pub fn grab_minimized(gpu: &Gpu, hwnd: HWND, spec: Spec, full: RECT, vis: RECT) -> Option<Suck> {
    let m = spec.monitor;
    let vis = RECT { left: vis.left.max(m.left), top: vis.top.max(m.top), right: vis.right.min(m.right), bottom: vis.bottom.min(m.bottom) };
    if vis.right - vis.left < 40 || vis.bottom - vis.top < 40 {
        return None;
    }
    let mut o = take_overlay(gpu, m)?;
    // Image vide : seule la vignette de la fenêtre s'affiche.
    let thumb = o.surface.begin(gpu).and_then(|_| o.surface.end(gpu)).and_then(|_| unsafe { DwmRegisterThumbnail(o.hwnd, hwnd) });
    let Ok(thumb) = thumb else {
        put_back(o);
        return None;
    };
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE,
        rcDestination: RECT { left: full.left - m.left, top: full.top - m.top, right: full.right - m.left, bottom: full.bottom - m.top },
        opacity: 255,
        fVisible: true.into(),
        ..Default::default()
    };
    unsafe {
        let _ = DwmUpdateThumbnailProperties(thumb, &props);
    }
    show(&o, spec.below);
    flush(2);
    let bmp = capture::screen(vis).and_then(|i| gpu.bitmap(i.width, i.height, &i.pixels).ok());
    let Some(bmp) = bmp else {
        unsafe {
            let _ = DwmUnregisterThumbnail(thumb);
        }
        put_back(o);
        return None;
    };
    let mut s = Suck { o, bmp, win: to_rect(vis), hwnd, spec };
    // L'image capturée remplace la vignette sans que rien ne bouge.
    let _ = suck_frame(gpu, &mut s, 0.0, 0.0);
    flush(1);
    unsafe {
        let _ = DwmUnregisterThumbnail(thumb);
    }
    Some(s)
}

/// Aspire dans l'icône la fenêtre capturée par `grab`, une fois réduite.
pub fn suck(gpu: &Gpu, mut s: Suck) {
    // Réduite par l'appli elle-même : on attend qu'elle le soit vraiment (sinon, on renonce).
    for _ in 0..6 {
        if unsafe { IsIconic(s.hwnd) }.as_bool() {
            break;
        }
        flush(1);
    }
    if unsafe { IsIconic(s.hwnd) }.as_bool() {
        let start = Instant::now();
        loop {
            let t = (start.elapsed().as_secs_f32() * s.spec.speed.clamp(0.25, 3.0) / MINIMIZE).min(1.0);
            // L'aspiration accélère jusqu'à l'icône, qui s'illumine en l'avalant.
            let glow = smooth((t - 0.55) / 0.3) * (1.0 - smooth((t - 0.85) / 0.15));
            let _ = suck_frame(gpu, &mut s, t * t, glow);
            flush(1);
            if t >= 1.0 {
                break;
            }
        }
    }
    windows_list::set_transitions(s.hwnd, true);
    put_back(s.o);
}

/// Réduit la fenêtre en l'aspirant dans l'icône. `false` : rien n'a été fait (à réduire normalement).
pub fn minimize(gpu: &Gpu, hwnd: HWND, spec: Spec) -> bool {
    let Some(s) = grab(gpu, hwnd, spec) else { return false };
    windows_list::minimize(hwnd);
    suck(gpu, s);
    true
}

/// Rouvre une fenêtre réduite en la faisant jaillir de l'icône. `false` : fenêtre non réduite,
/// ou animation impossible (à activer normalement).
pub fn restore(gpu: &Gpu, hwnd: HWND, spec: &Spec) -> bool {
    if !unsafe { IsIconic(hwnd) }.as_bool() {
        return false;
    }
    let m = spec.monitor;
    // L'écran figé masque la fenêtre rouverte (et son ombre) le temps qu'elle sorte de l'icône.
    let Some(img) = capture::screen(m) else { return false };
    let Ok(bg) = gpu.bitmap(img.width, img.height, &img.pixels) else { return false };
    let Some(mut o) = take_overlay(gpu, m) else { return false };
    let origin = (m.left as f32, m.top as f32);
    let full = RectF::new(0.0, 0.0, img.width as f32, img.height as f32);
    let draw = |o: &mut Overlay, clip: RectF, shot: Option<(&ID2D1Bitmap1, RectF)>, p: f32, glow: f32| -> windows::core::Result<()> {
        o.surface.begin(gpu)?;
        let pa = Painter::new(gpu)?;
        pa.bitmap_part(&bg, clip, clip, 1.0);
        if let Some((bmp, win)) = shot {
            paint_strips(&pa, bmp, win, spec, p, origin);
        }
        flash(&pa, spec, origin, glow);
        o.surface.end(gpu)
    };
    if draw(&mut o, full, None, 0.0, 0.0).is_err() {
        put_back(o);
        return false;
    }
    show(&o, spec.below);
    flush(1);
    windows_list::set_transitions(hwnd, false);
    windows_list::activate(hwnd);
    // La restauration peut être asynchrone : on attend que la fenêtre ait repris sa place.
    for _ in 0..30 {
        if !unsafe { IsIconic(hwnd) }.as_bool() {
            break;
        }
        flush(1);
    }
    let vis = windows_list::frame_bounds(hwnd)
        .filter(|_| !unsafe { IsIconic(hwnd) }.as_bool())
        .map(|fr| RECT { left: fr.left.max(m.left), top: fr.top.max(m.top), right: fr.right.min(m.right), bottom: fr.bottom.min(m.bottom) });
    // Image nette de la fenêtre rouverte, prise sous l'écran figé : l'effet s'exclut de la capture
    // le temps d'une image (il reste affiché à l'écran).
    flush(2);
    let shot = vis.and_then(|v| {
        unsafe {
            let _ = SetWindowDisplayAffinity(o.hwnd, WDA_EXCLUDEFROMCAPTURE);
        }
        flush(1);
        let img = capture::screen(v);
        unsafe {
            let _ = SetWindowDisplayAffinity(o.hwnd, WDA_NONE);
        }
        let bmp = gpu.bitmap(img.as_ref()?.width, img.as_ref()?.height, &img.as_ref()?.pixels).ok()?;
        Some((bmp, to_rect(v)))
    });
    if let Some((bmp, win)) = shot.as_ref() {
        // Fond figé sur la fenêtre et son ombre seulement : le reste de l'écran reste vivant.
        let c = win.inflate(64.0).offset(-origin.0, -origin.1);
        let (x0, y0) = (c.x.max(0.0), c.y.max(0.0));
        let clip = RectF::new(x0, y0, (c.x + c.w).min(full.w) - x0, (c.y + c.h).min(full.h) - y0);
        let start = Instant::now();
        loop {
            let t = (start.elapsed().as_secs_f32() * spec.speed.clamp(0.25, 3.0) / RESTORE).min(1.0);
            // Expulsion : très rapide au départ, puis la fenêtre se pose.
            let glow = 1.0 - smooth(t / 0.35);
            let _ = draw(&mut o, clip, Some((bmp, *win)), (1.0 - t).powi(3), glow);
            flush(1);
            if t >= 1.0 {
                break;
            }
        }
    }
    windows_list::set_transitions(hwnd, true);
    put_back(o);
    true
}

fn flush(n: usize) {
    for _ in 0..n {
        unsafe {
            let _ = DwmFlush();
        }
    }
}

/// Apparition d'une nouvelle fenêtre : un voile holographique la couvre, un faisceau la balaie
/// depuis le côté du dock et la révèle, des crochets de visée se referment sur ses coins.
/// La fenêtre est déjà affichée dessous : rien n'est capturé, rien n'est caché à l'appli.
pub fn appear(gpu: &Gpu, hwnd: HWND, spec: &Spec) {
    let m = spec.monitor;
    let origin = (m.left as f32, m.top as f32);
    // Relu à chaque image : l'appli peut encore se placer pendant l'effet.
    let bounds = || {
        let fr = windows_list::frame_bounds(hwnd)?;
        let v = RECT { left: fr.left.max(m.left), top: fr.top.max(m.top), right: fr.right.min(m.right), bottom: fr.bottom.min(m.bottom) };
        // Petite fenêtre, ou plein écran (jeu, vidéo) : pas d'effet.
        (v.right - v.left >= 160 && v.bottom - v.top >= 120 && v != m).then(|| to_rect(v).offset(-origin.0, -origin.1))
    };
    let Some(mut win) = bounds() else { return };
    let Some(mut o) = take_overlay(gpu, m) else { return };
    // L'animation d'ouverture de Windows dessine la fenêtre au-dessus de tout : on la coupe.
    windows_list::set_transitions(hwnd, false);
    let white = Rgba::new(1.0, 1.0, 1.0, 1.0);
    let veil = Rgba::new(0.02, 0.025, 0.04, 1.0).lerp(spec.accent, 0.14);
    let bright = spec.accent.lerp(white, 0.4);
    let edge = spec.edge;
    let frame = |o: &mut Overlay, win: RectF, t: f32| -> windows::core::Result<()> {
        o.surface.begin(gpu)?;
        let pa = Painter::new(gpu)?;
        let (far, near, a0, a1) = ends(edge, win);
        // Le faisceau part du côté du dock et remonte la fenêtre.
        let line = lerp(near, far, smooth((t - 0.06) / 0.8));
        let dir = if far < near { 1.0 } else { -1.0 };
        if (line - far).abs() > 0.5 {
            pa.fill_rr(rect(edge, (far, line), (a0, a1)), 0.0, veil.with_alpha(0.94));
            // Lignes de balayage du voile, comme un hologramme pas encore projeté.
            let mut v = far;
            while (line - v) * dir > 1.0 {
                pa.fill_rr(rect(edge, (v, v + dir), (a0, a1)), 0.0, spec.accent.with_alpha(0.08));
                v += 5.0 * dir;
            }
        }
        let k = 1.0 - smooth((t - 0.8) / 0.2);
        pa.beam(rect(edge, (line - 3.0, line + 3.0), (a0, a1)), spec.accent, k)?;
        // Crochets de visée : ils arrivent d'un peu plus large et se referment sur les coins.
        let ba = smooth(t / 0.12) * (1.0 - smooth((t - 0.72) / 0.28));
        if ba > 0.01 {
            let sc = 1.06 - 0.06 * smooth(t / 0.4);
            let (cx, cy) = win.center();
            let (hw, hh) = (win.w / 2.0 * sc, win.h / 2.0 * sc);
            let len = (win.w.min(win.h) * 0.09).clamp(14.0, 44.0);
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let (x, y) = (cx + sx * hw, cy + sy * hh);
                pa.line(x, y, x - sx * len, y, bright.with_alpha(ba), 3.0);
                pa.line(x, y, x, y - sy * len, bright.with_alpha(ba), 3.0);
            }
        }
        // Éclair bref quand la fenêtre est entièrement là.
        let flash = smooth((t - 0.78) / 0.1) * (1.0 - smooth((t - 0.88) / 0.12));
        if flash > 0.01 {
            pa.fill_rr(win, 0.0, bright.with_alpha(0.10 * flash));
        }
        o.surface.end(gpu)
    };
    if frame(&mut o, win, 0.0).is_err() {
        windows_list::set_transitions(hwnd, true);
        put_back(o);
        return;
    }
    show(&o, spec.below);
    raise(&o);
    let start = Instant::now();
    loop {
        let t = (start.elapsed().as_secs_f32() * spec.speed.clamp(0.25, 3.0) / APPEAR).min(1.0);
        win = bounds().unwrap_or(win);
        raise(&o);
        let _ = frame(&mut o, win, t);
        unsafe {
            let _ = DwmFlush();
        }
        if t >= 1.0 {
            break;
        }
    }
    windows_list::set_transitions(hwnd, true);
    put_back(o);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_go_from_window_to_icon() {
        let win = RectF::new(100.0, 100.0, 800.0, 600.0);
        let icon = RectF::new(400.0, 1000.0, 48.0, 48.0);
        for e in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            // Au départ : les bandes recouvrent exactement la fenêtre, opaques.
            let (_, first, a) = strip(e, win, icon, 0.0, 0, 8);
            assert!(a > 0.99);
            let all: Vec<RectF> = (0..8).map(|j| strip(e, win, icon, 0.0, j, 8).1).collect();
            let (x0, y0) = (all.iter().map(|r| r.x).fold(f32::MAX, f32::min), all.iter().map(|r| r.y).fold(f32::MAX, f32::min));
            assert!((x0 - 99.5).abs() < 1.0 && (y0 - 99.5).abs() < 1.0, "{e:?} {first:?}");
            // À la fin : tout est dans l'icône et éteint.
            for j in 0..8 {
                let (_, r, a) = strip(e, win, icon, 1.0, j, 8);
                assert!(a < 0.01);
                assert!(r.x >= icon.x - 1.0 && r.x + r.w <= icon.x + icon.w + 1.0, "{e:?} {r:?}");
            }
        }
    }
}
