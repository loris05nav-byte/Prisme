//! Panneau rapide (Win+A) : tuiles, curseurs et pied de panneau, dans la fenêtre des menus.

use super::*;
use crate::items::volume_glyph;

const TILE_H: f32 = 78.0;
const GAP: f32 = 8.0;
const PAD: f32 = 12.0;
const COLS: usize = 3;
/// Largeur du panneau, à l'échelle 1.
pub const WIDTH: f32 = 352.0;
/// Après un geste, l'état lu par Windows est en retard : on garde le choix affiché.
const HOLD: f32 = 2.5;

pub struct Tile {
    pub id: usize,
    pub glyph: char,
    pub text: String,
    pub sub: String,
    pub on: bool,
    /// Interrupteur (le panneau reste ouvert) ; sinon le clic ferme et ouvre.
    pub toggle: bool,
    /// Flèche « › » vers la liste de Windows.
    pub more: Option<usize>,
}

/// Relit l'état pendant que le panneau est ouvert.
pub type Poll = Box<dyn Fn() -> Vec<Row>>;

/// Zone cliquable : indices de ligne et de tuile.
#[derive(Clone, Copy, PartialEq)]
pub enum Spot {
    Tile(usize, usize),
    More(usize, usize),
    Mute(usize),
    Track(usize),
    Output(usize),
    Gear(usize),
}

pub fn height(r: &Row) -> Option<f32> {
    match r {
        Row::Tiles(t) => Some(t.len().div_ceil(COLS) as f32 * (TILE_H + GAP) + 4.0),
        Row::Slider { .. } => Some(44.0),
        Row::Footer { .. } => Some(52.0),
        _ => None,
    }
}

#[derive(Default)]
pub struct Quick {
    /// Zone survolée ou choisie au clavier.
    spot: Option<Spot>,
    /// Curseur en cours de glissement (ligne).
    drag: Option<usize>,
    /// Valeur d'un curseur à appliquer tout de suite : (identifiant, valeur).
    live: Option<(usize, usize)>,
    touched: Option<Instant>,
    polled: Option<Instant>,
    /// Allumage de chaque tuile (0..1).
    tiles: Vec<Smooth>,
}

impl Quick {
    pub fn new(rows: &[Row]) -> Self {
        let tiles = rows.iter().filter_map(|r| if let Row::Tiles(t) = r { Some(t) } else { None }).flatten();
        Quick { tiles: tiles.map(|t| Smooth::new(t.on as u8 as f32, 14.0)).collect(), ..Default::default() }
    }

    pub fn step(&mut self, dt: f32, speed: f32) {
        for t in &mut self.tiles {
            t.step(dt, speed);
        }
    }

    pub fn animating(&self) -> bool {
        self.live.is_some() || self.tiles.iter().any(|t| !t.settled())
    }

    pub fn take_live(&mut self) -> Option<(usize, usize)> {
        self.live.take()
    }
}

impl State {
    fn tile_rect(&self, row: usize, k: usize) -> RectF {
        let sc = self.spec.scale;
        let w = (self.panel.w - 2.0 * PAD * sc - (COLS - 1) as f32 * GAP * sc) / COLS as f32;
        let (cx, cy) = ((k % COLS) as f32, (k / COLS) as f32);
        RectF::new(self.panel.x + PAD * sc + cx * (w + GAP * sc), self.panel.y + self.rows[row].0 + 2.0 * sc + cy * (TILE_H + GAP) * sc, w, TILE_H * sc)
    }

    /// Jauge d'un curseur ; le bouton de sortie audio prend la droite de la ligne.
    fn track(&self, row: usize, more: bool) -> RectF {
        let sc = self.spec.scale;
        let side = if more { 40.0 * sc } else { 0.0 };
        RectF::new(self.panel.x + PAD * sc, self.panel.y + self.rows[row].0 + 4.0 * sc, self.panel.w - 2.0 * PAD * sc - side, 36.0 * sc)
    }

    fn spot_rect(&self, s: Spot) -> RectF {
        let sc = self.spec.scale;
        match s {
            Spot::Tile(r, k) => self.tile_rect(r, k),
            Spot::More(r, k) => {
                let t = self.tile_rect(r, k);
                RectF::new(t.x + t.w - 34.0 * sc, t.y + 4.0 * sc, 30.0 * sc, 36.0 * sc)
            }
            Spot::Mute(r) | Spot::Track(r) | Spot::Output(r) => {
                let t = self.track(r, matches!(&self.spec.rows[r], Row::Slider { more: Some(_), .. }));
                match s {
                    Spot::Mute(_) => RectF::new(t.x, t.y, t.h, t.h),
                    Spot::Output(_) => RectF::new(t.x + t.w + 6.0 * sc, t.y + 1.0 * sc, 34.0 * sc, 34.0 * sc),
                    _ => t,
                }
            }
            Spot::Gear(r) => {
                let (top, h) = self.rows[r];
                let d = 34.0 * sc;
                RectF::new(self.panel.x + self.panel.w - PAD * sc - d, self.panel.y + top + (h - d) / 2.0, d, d)
            }
        }
    }

    /// Zones dans l'ordre du clavier. Une zone posée sur une autre vient après elle.
    fn spots(&self) -> Vec<Spot> {
        let mut out = Vec::new();
        for (r, row) in self.spec.rows.iter().enumerate() {
            match row {
                Row::Tiles(t) => {
                    for (k, t) in t.iter().enumerate() {
                        out.push(Spot::Tile(r, k));
                        if t.more.is_some() {
                            out.push(Spot::More(r, k));
                        }
                    }
                }
                Row::Slider { mute, more, .. } => {
                    out.push(Spot::Track(r));
                    if mute.is_some() {
                        out.push(Spot::Mute(r));
                    }
                    if more.is_some() {
                        out.push(Spot::Output(r));
                    }
                }
                Row::Footer { .. } => out.push(Spot::Gear(r)),
                _ => {}
            }
        }
        out
    }

    pub fn is_quick(&self) -> bool {
        self.spec.poll.is_some()
    }

    fn spot_at(&self, x: f32, y: f32) -> Option<Spot> {
        self.spots().into_iter().rev().find(|&s| self.spot_rect(s).contains(x, y))
    }

    pub fn quick_hover(&mut self, at: Option<(f32, f32)>) {
        if !self.is_quick() {
            return;
        }
        if let (Some(row), Some((x, _))) = (self.quick.drag, at) {
            self.slide_to(row, x);
            return;
        }
        let s = at.and_then(|(x, y)| self.spot_at(x, y));
        if s != self.quick.spot {
            self.quick.spot = s;
            self.dirty = true;
        }
    }

    /// Appui : prend le curseur visé. `true` si la souris doit être capturée.
    pub fn quick_press(&mut self, x: f32, y: f32) -> bool {
        if let (true, Some(Spot::Track(row))) = (self.is_quick(), self.spot_at(x, y)) {
            self.quick.drag = Some(row);
            self.slide_to(row, x);
            return true;
        }
        false
    }

    pub fn quick_release(&mut self, x: f32, y: f32) {
        if self.is_quick() && self.quick.drag.take().is_none() {
            self.quick.spot = self.spot_at(x, y);
            self.quick_choose();
        }
    }

    fn slide_to(&mut self, row: usize, x: f32) {
        let t = self.spot_rect(Spot::Track(row));
        // La pastille de tête reste dans la jauge : 0 à gauche du glyphe, 100 au bord droit.
        let (a, b) = (t.x + t.h, t.x + t.w - t.h * 0.5);
        self.set_level(row, (x - a) / (b - a));
    }

    fn set_level(&mut self, row: usize, v: f32) {
        let v = (v.clamp(0.0, 1.0) * 100.0).round();
        if let Row::Slider { id, level, muted, glyph, mute, .. } = &mut self.spec.rows[row] {
            if *level == v as u8 && !*muted {
                return;
            }
            (*level, *muted) = (v as u8, false);
            if mute.is_some() {
                *glyph = volume_glyph(*level, false);
            }
            self.quick.live = Some((*id, v as usize));
            self.quick.touched = Some(Instant::now());
            self.anims[row].set(v / 100.0);
        }
    }

    /// Molette : curseur survolé, sinon le volume (dernier curseur).
    pub fn quick_wheel(&mut self, delta: i32) {
        let row = match self.quick.spot {
            Some(Spot::Track(r) | Spot::Mute(r) | Spot::Output(r)) => Some(r),
            _ => self.spec.rows.iter().rposition(|r| matches!(r, Row::Slider { .. })),
        };
        if let Some((r, Row::Slider { level, .. })) = row.map(|r| (r, &self.spec.rows[r])) {
            self.set_level(r, *level as f32 / 100.0 + delta.signum() as f32 * 0.02);
        }
    }

    /// Clavier : `dx`/`dy` (flèches) ; `None` : zone suivante (Tab). Renvoie `false` hors panneau.
    pub fn quick_key(&mut self, dir: Option<(i32, i32)>) -> bool {
        if !self.is_quick() {
            return false;
        }
        self.dirty = true;
        let spots = self.spots();
        let Some(cur) = self.quick.spot.filter(|s| spots.contains(s)) else {
            self.quick.spot = spots.first().copied();
            return true;
        };
        let i = spots.iter().position(|&s| s == cur).unwrap_or(0);
        self.quick.spot = match (dir, cur) {
            (None, _) => Some(spots[(i + 1) % spots.len()]),
            (Some((dx, 0)), Spot::Track(r)) => {
                if let Row::Slider { level, .. } = &self.spec.rows[r] {
                    self.set_level(r, *level as f32 / 100.0 + dx as f32 * 0.05);
                }
                return true;
            }
            (Some((dx, 0)), _) => Some(spots[(i as i32 + dx).clamp(0, spots.len() as i32 - 1) as usize]),
            (Some((_, dy)), _) => {
                // Zone la plus proche au-dessus ou au-dessous.
                let (x, y) = self.spot_rect(cur).center();
                let far = |s: &Spot| {
                    let (a, b) = self.spot_rect(*s).center();
                    ((b - y) * dy as f32, (a - x).abs())
                };
                let min = 20.0 * self.spec.scale;
                spots.iter().copied().filter(|s| far(s).0 > min).min_by(|a, b| {
                    let k = |s: &Spot| far(s).0 * 2.0 + far(s).1;
                    k(a).total_cmp(&k(b))
                }).or(Some(cur))
            }
        };
        true
    }

    pub fn quick_choose(&mut self) {
        let Some(spot) = self.quick.spot.filter(|_| self.closing.is_none()) else { return };
        let now = Instant::now();
        let mut done = None;
        match spot {
            Spot::Tile(r, k) => {
                let base = self.tile_base(r);
                if let Row::Tiles(t) = &mut self.spec.rows[r] {
                    let t = &mut t[k];
                    if t.toggle {
                        t.on = !t.on;
                        self.quick.tiles[base + k].set(t.on as u8 as f32);
                        self.pending.push((now, t.id, t.on as usize));
                        self.quick.touched = Some(now);
                    } else {
                        done = Some(t.id);
                    }
                }
            }
            Spot::More(r, k) => {
                if let Row::Tiles(t) = &self.spec.rows[r] {
                    done = t[k].more;
                }
            }
            Spot::Mute(r) | Spot::Track(r) => {
                if let Row::Slider { mute: Some(id), muted, glyph, level, .. } = &mut self.spec.rows[r] {
                    *muted = !*muted;
                    *glyph = volume_glyph(*level, *muted);
                    self.pending.push((now, *id, *muted as usize));
                    self.quick.touched = Some(now);
                }
            }
            Spot::Output(r) => {
                if let Row::Slider { more, .. } = &self.spec.rows[r] {
                    done = *more;
                }
            }
            Spot::Gear(r) => {
                if let Row::Footer { id, .. } = &self.spec.rows[r] {
                    done = Some(*id);
                }
            }
        }
        self.dirty = true;
        if let Some(id) = done {
            self.finish(id);
        }
    }

    /// Rang de la première tuile de la ligne parmi toutes les tuiles.
    fn tile_base(&self, row: usize) -> usize {
        self.spec.rows[..row].iter().map(|r| if let Row::Tiles(t) = r { t.len() } else { 0 }).sum()
    }

    /// Reprend l'état de Windows deux fois par seconde, sauf juste après un geste.
    pub fn quick_poll(&mut self) {
        let recent = |t: Option<Instant>, d: f32| t.is_some_and(|t| t.elapsed().as_secs_f32() < d);
        if self.quick.drag.is_some() || self.closing.is_some() || recent(self.quick.touched, HOLD) || recent(self.quick.polled, 0.5) {
            return;
        }
        let Some(poll) = &self.spec.poll else { return };
        self.quick.polled = Some(Instant::now());
        let rows = poll();
        // Une ligne de plus ou de moins changerait la hauteur : ce sera à la prochaine ouverture.
        let same = rows.len() == self.spec.rows.len() && rows.iter().zip(&self.spec.rows).all(|(a, b)| std::mem::discriminant(a) == std::mem::discriminant(b));
        if !same {
            return;
        }
        let mut k = 0;
        for (i, r) in rows.iter().enumerate() {
            match r {
                Row::Tiles(t) => {
                    for t in t {
                        if let Some(a) = self.quick.tiles.get_mut(k) {
                            a.set(t.on as u8 as f32);
                        }
                        k += 1;
                    }
                }
                Row::Slider { level, .. } => self.anims[i].set(*level as f32 / 100.0),
                _ => {}
            }
        }
        self.spec.rows = rows;
        self.dirty = true;
    }

    /// Texte et glyphe lisibles sur un aplat d'accent.
    fn on_accent(&self) -> Rgba {
        if self.spec.accent.luminance() > 0.55 { Rgba::new(0.07, 0.07, 0.10, 1.0) } else { WHITE }
    }

    pub fn paint_quick(&self, p: &Painter, i: usize, y: f32, h: f32, a: f32) -> windows::core::Result<()> {
        let sc = self.spec.scale;
        let accent = self.spec.accent.with_alpha(1.0);
        let text = self.spec.text;
        let on = self.on_accent();
        match &self.spec.rows[i] {
            Row::Tiles(tiles) => {
                let base = self.tile_base(i);
                for (k, t) in tiles.iter().enumerate() {
                    let lit = self.quick.tiles.get(base + k).map_or(0.0, |s| s.value.clamp(0.0, 1.0));
                    let r = self.tile_rect(i, k).offset(0.0, (1.0 - a) * 10.0 * sc);
                    let hot = self.quick.spot == Some(Spot::Tile(i, k));
                    let rad = 16.0 * sc;
                    // Verre éteint, aplat d'accent allumé.
                    p.fill_rr(r, rad, text.with_alpha((0.07 + if hot { 0.06 } else { 0.0 }) * a));
                    if lit > 0.01 {
                        let g = p.linear(r.x, r.y, r.x + r.w, r.y + r.h, &[(0.0, accent.lerp(WHITE, 0.14).with_alpha(lit * a)), (1.0, accent.with_alpha(0.78 * lit * a))])?;
                        p.fill_rr_with(r, rad, &g);
                    }
                    // Reflet sur l'arête haute, plus clair au survol.
                    let edge = p.linear(0.0, r.y, 0.0, r.y + r.h, &[(0.0, WHITE.with_alpha((0.26 + if hot { 0.3 } else { 0.0 }) * a)), (0.55, WHITE.with_alpha(0.03 * a))])?;
                    p.stroke_rr_with(r.inflate(-0.5 * sc), rad - 0.5 * sc, &edge, 1.0 * sc);
                    if hot {
                        p.stroke_rr(r.inflate(1.0 * sc), rad + 1.0 * sc, accent.with_alpha(0.75 * a), 1.2 * sc);
                    }
                    let ink = text.lerp(on, lit);
                    p.text(&t.glyph.to_string(), &self.fonts.big, RectF::new(r.x + 9.0 * sc, r.y + 8.0 * sc, 28.0 * sc, 28.0 * sc), ink.with_alpha(a));
                    if t.more.is_some() {
                        let m = self.spot_rect(Spot::More(i, k)).offset(0.0, (1.0 - a) * 10.0 * sc);
                        if self.quick.spot == Some(Spot::More(i, k)) {
                            p.fill_rr(m.inflate(-2.0 * sc), 10.0 * sc, ink.with_alpha(0.20 * a));
                        }
                        p.text("\u{E76C}", &self.fonts.tiny, m, ink.with_alpha(0.85 * a));
                    } else if t.toggle {
                        // Voyant : plein et lumineux quand la fonction est active.
                        let (dx, dy) = (r.x + r.w - 16.0 * sc, r.y + 18.0 * sc);
                        p.fill_ellipse(dx, dy, 3.2 * sc, 3.2 * sc, text.with_alpha(0.25).lerp(on, lit).with_alpha((0.3 + 0.7 * lit) * a));
                    }
                    let (tx, tw) = (r.x + 12.0 * sc, r.w - 20.0 * sc);
                    let one = t.sub.is_empty();
                    p.text(&t.text, &self.fonts.strong, RectF::new(tx, r.y + if one { 46.0 } else { 38.0 } * sc, tw, 18.0 * sc), ink.with_alpha(a));
                    p.text(&t.sub, &self.fonts.small, RectF::new(tx, r.y + 54.0 * sc, tw, 16.0 * sc), ink.with_alpha(0.75 * a));
                }
            }
            Row::Slider { glyph, level, muted, mute, more, .. } => {
                let t = self.track(i, more.is_some());
                let rad = t.h / 2.0;
                let v = self.anims[i].value.clamp(0.0, 1.0);
                let hot = matches!(self.quick.spot, Some(Spot::Track(r) | Spot::Mute(r)) if r == i) || self.quick.drag == Some(i);
                p.fill_rr(t, rad, text.with_alpha(0.08 * a));
                let dim = if *muted { 0.35 } else { 1.0 };
                // Le remplissage part du glyphe : à 0 il reste une pastille ronde.
                let f = RectF::new(t.x, t.y, t.h + (t.w - t.h) * v, t.h);
                let g = p.linear(t.x, 0.0, f.x + f.w, 0.0, &[(0.0, accent.with_alpha(0.60 * dim * a)), (1.0, accent.lerp(WHITE, 0.12).with_alpha(dim * a))])?;
                p.fill_rr_with(f, rad, &g);
                // Graduations en points dans la partie vide.
                for k in 1..10 {
                    let x = t.x + t.h * 0.5 + (t.w - t.h) * k as f32 / 10.0;
                    if x > f.x + f.w + 4.0 * sc && x < t.x + t.w - 44.0 * sc {
                        p.fill_ellipse(x, t.y + rad, 1.2 * sc, 1.2 * sc, text.with_alpha(0.28 * a));
                    }
                }
                p.stroke_rr(t.inflate(-0.5 * sc), rad, if hot { accent.with_alpha(0.8 * a) } else { WHITE.with_alpha(0.10 * a) }, 1.0 * sc);
                if v > 0.02 {
                    p.fill_rr(RectF::new(f.x + f.w - 11.0 * sc, t.y + 11.0 * sc, 3.0 * sc, t.h - 22.0 * sc), 1.5 * sc, on.with_alpha(0.75 * a));
                }
                let gr = RectF::new(t.x, t.y, t.h, t.h);
                if mute.is_some() && self.quick.spot == Some(Spot::Mute(i)) {
                    p.fill_ellipse(t.x + rad, t.y + rad, rad - 4.0 * sc, rad - 4.0 * sc, on.with_alpha(0.22 * a));
                }
                p.text(&glyph.to_string(), &self.fonts.big, gr, if *muted { text } else { on }.with_alpha(a));
                let label = if *muted { "—".to_string() } else { level.to_string() };
                let lr = RectF::new(t.x + t.w - 46.0 * sc, t.y, 40.0 * sc, t.h);
                let over = f.x + f.w > lr.x + 14.0 * sc;
                if !over {
                    p.text(&label, &self.fonts.value, lr, text.with_alpha(0.9 * a));
                } else {
                    p.text(&label, &self.fonts.value, lr.offset(-10.0 * sc, 0.0), on.with_alpha(a));
                }
                if more.is_some() {
                    self.round_button(p, Spot::Output(i), "\u{E7F5}", a);
                }
            }
            Row::Footer { battery, charging, text: label, sub, .. } => {
                let r = self.panel;
                let mut tx = r.x + PAD * sc + 4.0 * sc;
                if let Some(b) = battery {
                    // Cadran à points : un point pour 5 %.
                    let (cx, cy, rad) = (r.x + PAD * sc + 18.0 * sc, y + h / 2.0, 16.0 * sc);
                    let low = *b <= 20 && !*charging;
                    let c = if low { DANGER } else { accent };
                    for k in 0..20 {
                        let an = k as f32 / 20.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                        let full = (k as f32 + 0.5) * 5.0 <= *b as f32 * ease_out(a, 2);
                        let (x, y) = (cx + an.cos() * rad, cy + an.sin() * rad);
                        p.fill_ellipse(x, y, 1.7 * sc, 1.7 * sc, if full { c.lerp(WHITE, 0.15).with_alpha(a) } else { text.with_alpha(0.22 * a) });
                    }
                    p.text(if *charging { "\u{E945}" } else { "\u{E83F}" }, &self.fonts.tiny, RectF::new(cx - 10.0 * sc, cy - 10.0 * sc, 20.0 * sc, 20.0 * sc), text.with_alpha(a));
                    tx = cx + rad + 12.0 * sc;
                }
                p.text(label, &self.fonts.strong, RectF::new(tx, y + 9.0 * sc, 190.0 * sc, 18.0 * sc), text.with_alpha(a));
                p.text(sub, &self.fonts.small, RectF::new(tx, y + 26.0 * sc, 190.0 * sc, 16.0 * sc), text.with_alpha(0.65 * a));
                self.round_button(p, Spot::Gear(i), "\u{E713}", a);
            }
            _ => {}
        }
        Ok(())
    }

    fn round_button(&self, p: &Painter, s: Spot, glyph: &str, a: f32) {
        let r = self.spot_rect(s);
        let hot = self.quick.spot == Some(s);
        let sc = self.spec.scale;
        p.fill_rr(r, r.h / 2.0, self.spec.text.with_alpha(if hot { 0.18 } else { 0.08 } * a));
        p.stroke_rr(r.inflate(-0.5 * sc), r.h / 2.0, if hot { self.spec.accent.with_alpha(0.8 * a) } else { WHITE.with_alpha(0.12 * a) }, 1.0 * sc);
        p.text(glyph, &self.fonts.glyph, r, self.spec.text.with_alpha(a));
    }
}
