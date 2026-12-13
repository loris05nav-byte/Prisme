//! Repère du dock : `u` le long du bord (axe principal), `v` en s'éloignant du bord.
//! Toute la mise en page est écrite une seule fois dans ce repère, puis convertie
//! en coordonnées écran selon le bord choisi.

use prisme_core::Edge;
use windows::Win32::Foundation::RECT;

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub edge: Edge,
    /// Zone d'ancrage (écran ou zone de travail), en pixels physiques.
    pub area: RECT,
}

impl Frame {
    /// Longueur de l'axe principal.
    pub fn main_len(&self) -> f32 {
        if self.edge.is_vertical() { (self.area.bottom - self.area.top) as f32 } else { (self.area.right - self.area.left) as f32 }
    }

    pub fn to_screen(&self, u: f32, v: f32) -> (f32, f32) {
        let a = &self.area;
        match self.edge {
            Edge::Bottom => (a.left as f32 + u, a.bottom as f32 - v),
            Edge::Top => (a.left as f32 + u, a.top as f32 + v),
            Edge::Left => (a.left as f32 + v, a.top as f32 + u),
            Edge::Right => (a.right as f32 - v, a.top as f32 + u),
        }
    }

    pub fn from_screen(&self, x: f32, y: f32) -> (f32, f32) {
        let a = &self.area;
        match self.edge {
            Edge::Bottom => (x - a.left as f32, a.bottom as f32 - y),
            Edge::Top => (x - a.left as f32, y - a.top as f32),
            Edge::Left => (y - a.top as f32, x - a.left as f32),
            Edge::Right => (y - a.top as f32, a.right as f32 - x),
        }
    }

    /// Rectangle (u0..u1, v0..v1) du repère dock → rectangle écran (gauche, haut, largeur, hauteur).
    pub fn rect(&self, u0: f32, v0: f32, u1: f32, v1: f32) -> (f32, f32, f32, f32) {
        let (ax, ay) = self.to_screen(u0, v0);
        let (bx, by) = self.to_screen(u1, v1);
        (ax.min(bx), ay.min(by), (ax - bx).abs(), (ay - by).abs())
    }

    pub fn rect_i(&self, u0: f32, v0: f32, u1: f32, v1: f32) -> RECT {
        let (x, y, w, h) = self.rect(u0, v0, u1, v1);
        let (l, t) = (x.floor() as i32, y.floor() as i32);
        RECT { left: l, top: t, right: (x + w).ceil() as i32, bottom: (y + h).ceil() as i32 }
    }
}
