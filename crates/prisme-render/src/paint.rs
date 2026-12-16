//! Peinture du verre et des éléments du dock avec Direct2D.

use crate::gpu::Gpu;
use prisme_core::Rgba;
use std::mem::ManuallyDrop;
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    DirectWrite::*,
};
use windows::core::{HSTRING, Interface, Result};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn inflate(self, d: f32) -> Self {
        Self::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }
    pub fn offset(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn center(self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
    fn d2d(self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

pub fn color(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}

fn rr(r: RectF, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }
}

const WHITE: Rgba = Rgba::new(1.0, 1.0, 1.0, 1.0);
const BLACK: Rgba = Rgba::new(0.0, 0.0, 0.0, 1.0);

/// Paramètres visuels du verre.
#[derive(Clone, Copy, Debug)]
pub struct GlassStyle {
    pub tint: Rgba,
    pub accent: Rgba,
    /// Opacité de la teinte (utilisée seulement si le compositeur ne fournit pas le fond).
    pub opacity: f32,
    /// Intensité des reflets et du contour, 0..=1.
    pub intensity: f32,
    pub border: f32,
    /// Reflets spéculaires et lignes de lumière (qualité Élevée et Ultra).
    pub highlights: bool,
    /// Le fond doit être peint par Prisme (le compositeur n'a pas accepté le verre).
    pub fill_base: bool,
    /// Teinte peinte exactement à `opacity` (sinon au moins 0,6 pour rester lisible sans flou).
    pub fill_exact: bool,
    pub light_theme: bool,
}

pub struct Painter<'a> {
    pub gpu: &'a Gpu,
    brush: ID2D1SolidColorBrush,
}

impl<'a> Painter<'a> {
    pub fn new(gpu: &'a Gpu) -> Result<Self> {
        let brush = unsafe { gpu.dc.CreateSolidColorBrush(&color(WHITE), None)? };
        Ok(Self { gpu, brush })
    }

    fn rt(&self) -> &ID2D1RenderTarget {
        &self.gpu.dc
    }

    fn solid(&self, c: Rgba) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(c)) };
        &self.brush
    }

    pub fn fill_rr(&self, r: RectF, radius: f32, c: Rgba) {
        unsafe { self.rt().FillRoundedRectangle(&rr(r, radius), self.solid(c)) }
    }

    /// Rectangle arrondi rempli avec un pinceau quelconque (dégradé…).
    pub fn fill_rr_with(&self, r: RectF, radius: f32, brush: &ID2D1Brush) {
        unsafe { self.rt().FillRoundedRectangle(&rr(r, radius), brush) }
    }

    /// Halo lumineux circulaire (dégradé radial de `c` vers transparent).
    pub fn glow(&self, cx: f32, cy: f32, radius: f32, c: Rgba) -> Result<()> {
        let b = self.radial(cx, cy, radius, radius, &[(0.0, c), (0.6, c.with_alpha(c.a * 0.3)), (1.0, c.with_alpha(0.0))])?;
        let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: radius, radiusY: radius };
        unsafe { self.rt().FillEllipse(&e, &b) };
        Ok(())
    }

    pub fn stroke_rr(&self, r: RectF, radius: f32, c: Rgba, width: f32) {
        unsafe { self.rt().DrawRoundedRectangle(&rr(r, radius), self.solid(c), width, None) }
    }

    pub fn stroke_rr_with(&self, r: RectF, radius: f32, brush: &ID2D1Brush, width: f32) {
        unsafe { self.rt().DrawRoundedRectangle(&rr(r, radius), brush, width, None) }
    }

    pub fn fill_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, c: Rgba) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: rx, radiusY: ry };
        unsafe { self.rt().FillEllipse(&e, self.solid(c)) }
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgba, width: f32) {
        unsafe { self.rt().DrawLine(Vector2 { X: x0, Y: y0 }, Vector2 { X: x1, Y: y1 }, self.solid(c), width, None) }
    }

    fn stops(&self, stops: &[(f32, Rgba)]) -> Result<ID2D1GradientStopCollection> {
        let s: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: color(*c) }).collect();
        unsafe { self.rt().CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
    }

    pub fn linear(&self, x0: f32, y0: f32, x1: f32, y1: f32, stops: &[(f32, Rgba)]) -> Result<ID2D1LinearGradientBrush> {
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: x0, Y: y0 }, endPoint: Vector2 { X: x1, Y: y1 } };
        unsafe { self.rt().CreateLinearGradientBrush(&props, None, &self.stops(stops)?) }
    }

    pub fn radial(&self, cx: f32, cy: f32, rx: f32, ry: f32, stops: &[(f32, Rgba)]) -> Result<ID2D1RadialGradientBrush> {
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2 { X: cx, Y: cy },
            gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
            radiusX: rx,
            radiusY: ry,
        };
        unsafe { self.rt().CreateRadialGradientBrush(&props, None, &self.stops(stops)?) }
    }

    /// Faisceau lumineux (repère d'insertion) : halo diffus, corps en dégradé qui s'éteint aux
    /// extrémités, cœur presque blanc et deux points de lumière aux bouts. Orienté selon le
    /// plus grand côté de `r`. `k` (0..=1) règle l'intensité (apparition, pulsation).
    pub fn beam(&self, r: RectF, c: Rgba, k: f32) -> Result<()> {
        let k = k.clamp(0.0, 1.0);
        let vertical = r.h >= r.w;
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (len, thick) = if vertical { (r.h, r.w) } else { (r.w, r.h) };
        let (gx, gy) = if vertical { (thick * 5.0, len * 0.62) } else { (len * 0.62, thick * 5.0) };
        let halo = self.radial(cx, cy, gx, gy, &[(0.0, c.with_alpha(0.42 * k)), (0.55, c.with_alpha(0.14 * k)), (1.0, c.with_alpha(0.0))])?;
        let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: gx, radiusY: gy };
        let along = |x: f32, y: f32| if vertical { (cx, y) } else { (x, cy) };
        let (a0, a1) = (along(r.x, r.y), along(r.x + r.w, r.y + r.h));
        let body = self.linear(a0.0, a0.1, a1.0, a1.1, &[(0.0, c.with_alpha(0.0)), (0.5, c.with_alpha(k)), (1.0, c.with_alpha(0.0))])?;
        let white = Rgba::new(1.0, 1.0, 1.0, 1.0);
        let core = self.linear(a0.0, a0.1, a1.0, a1.1, &[(0.0, white.with_alpha(0.0)), (0.5, white.with_alpha(0.9 * k)), (1.0, white.with_alpha(0.0))])?;
        let inner = if vertical { RectF::new(cx - thick * 0.18, r.y, thick * 0.36, r.h) } else { RectF::new(r.x, cy - thick * 0.18, r.w, thick * 0.36) };
        unsafe {
            self.rt().FillEllipse(&e, &halo);
            self.rt().FillRoundedRectangle(&rr(r, thick / 2.0), &body);
            self.rt().FillRoundedRectangle(&rr(inner, thick * 0.18), &core);
        }
        let cap = thick * 0.9;
        let (e0, e1) = if vertical { ((cx, r.y), (cx, r.y + r.h)) } else { ((r.x, cy), (r.x + r.w, cy)) };
        self.fill_ellipse(e0.0, e0.1, cap, cap, c.with_alpha(0.85 * k));
        self.fill_ellipse(e1.0, e1.1, cap, cap, c.with_alpha(0.85 * k));
        Ok(())
    }

    /// Restreint le dessin à un rectangle arrondi (les reflets ne débordent pas du verre).
    pub fn push_clip_rr(&self, r: RectF, radius: f32) -> Result<()> {
        unsafe {
            let geo: ID2D1Geometry = self.gpu.d2d_factory.CreateRoundedRectangleGeometry(&rr(r, radius))?.cast()?;
            let params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: r.inflate(1.0).d2d(),
                geometricMask: ManuallyDrop::new(Some(geo)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            self.gpu.dc.PushLayer(&params, None);
            // Libère la référence détenue par la structure (Direct2D a pris la sienne).
            let _ = ManuallyDrop::into_inner(params.geometricMask);
        }
        Ok(())
    }

    pub fn pop_clip(&self) {
        unsafe { self.gpu.dc.PopLayer() }
    }

    /// Ombre douce autour d'un rectangle arrondi, dessinée en anneaux concentriques
    /// à l'extérieur uniquement (le verre n'est jamais assombri).
    pub fn shadow(&self, r: RectF, radius: f32, strength: f32, spread: f32, steps: u32) {
        if strength <= 0.0 || steps == 0 {
            return;
        }
        let step = spread / steps as f32;
        for i in 0..steps {
            let k = (i as f32 + 0.5) * step;
            let fade = 1.0 - i as f32 / steps as f32;
            let a = strength * 0.16 * fade * fade;
            self.stroke_rr(r.inflate(k).offset(0.0, k * 0.35), radius + k, BLACK.with_alpha(a), step + 0.6);
        }
    }

    /// Panneau de verre : teinte éventuelle, voile, reflet spéculaire, contour lumineux et
    /// liseré intérieur. Le flou lui-même est fourni par le compositeur sous ce dessin.
    pub fn glass(&self, r: RectF, radius: f32, s: &GlassStyle) -> Result<()> {
        let i = s.intensity.clamp(0.0, 1.0);
        if s.fill_base {
            self.fill_rr(r, radius, s.tint.with_alpha(if s.fill_exact { s.opacity } else { s.opacity.max(0.6) }));
        }
        let veil_top = if s.light_theme { 0.22 } else { 0.10 } * (0.4 + i);
        let veil = self.linear(r.x, r.y, r.x, r.y + r.h, &[
            (0.0, WHITE.with_alpha(veil_top)),
            (0.5, WHITE.with_alpha(veil_top * 0.25)),
            (1.0, WHITE.with_alpha(0.0)),
        ])?;
        unsafe { self.rt().FillRoundedRectangle(&rr(r, radius), &veil) };

        if s.highlights {
            self.push_clip_rr(r, radius)?;
            // Reflet spéculaire : ellipse lumineuse décentrée vers le haut.
            let (cx, _) = r.center();
            let spec = self.radial(cx - r.w * 0.12, r.y - r.h * 0.15, r.w * 0.55, r.h * 0.9, &[
                (0.0, WHITE.with_alpha(0.16 * i)),
                (0.6, WHITE.with_alpha(0.04 * i)),
                (1.0, WHITE.with_alpha(0.0)),
            ])?;
            unsafe { self.rt().FillRectangle(&r.d2d(), &spec) };
            // Caustique : lueur d'accent qui remonte du bas, comme la lumière traversant un prisme.
            let caustic = self.radial(cx + r.w * 0.18, r.y + r.h * 1.05, r.w * 0.45, r.h * 0.7, &[
                (0.0, s.accent.with_alpha(0.22 * i)),
                (1.0, s.accent.with_alpha(0.0)),
            ])?;
            unsafe { self.rt().FillRectangle(&r.d2d(), &caustic) };
            self.pop_clip();
        }

        // Contour lumineux : clair en haut (lumière incidente), teinté d'accent en bas.
        if s.border > 0.0 {
            let half = s.border / 2.0;
            let rim = self.linear(r.x, r.y, r.x, r.y + r.h, &[
                (0.0, WHITE.with_alpha(0.18 + 0.45 * i)),
                (0.45, WHITE.with_alpha(0.08 + 0.06 * i)),
                (1.0, s.accent.with_alpha(0.10 + 0.30 * i)),
            ])?;
            unsafe { self.rt().DrawRoundedRectangle(&rr(r.inflate(-half), radius - half), &rim, s.border, None) };
            // Liseré intérieur sombre : donne l'épaisseur du verre.
            let inner = s.border + 0.5;
            self.stroke_rr(r.inflate(-inner), radius - inner, BLACK.with_alpha(if s.light_theme { 0.06 } else { 0.16 }), 1.0);
        }
        Ok(())
    }

    /// Partie `src` (pixels de l'image) dessinée dans `r`.
    pub fn bitmap_part(&self, bmp: &ID2D1Bitmap1, r: RectF, src: RectF, opacity: f32) {
        unsafe {
            self.gpu.dc.DrawBitmap(bmp, Some(&r.d2d()), opacity, D2D1_INTERPOLATION_MODE_LINEAR, Some(&src.d2d()), None);
        }
    }

    pub fn bitmap(&self, bmp: &ID2D1Bitmap1, r: RectF, opacity: f32) {
        unsafe {
            self.gpu.dc.DrawBitmap(bmp, Some(&r.d2d()), opacity, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        }
    }

    pub fn text(&self, s: &str, format: &IDWriteTextFormat, r: RectF, c: Rgba) {
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            self.rt().DrawText(&w, format, &r.d2d(), self.solid(c), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// Largeur du texte en pixels pour un format donné.
    pub fn measure(&self, s: &str, format: &IDWriteTextFormat) -> f32 {
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            match self.gpu.dwrite.CreateTextLayout(&w, format, 10_000.0, 1_000.0) {
                Ok(l) => {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    if l.GetMetrics(&mut m).is_ok() { m.widthIncludingTrailingWhitespace } else { 0.0 }
                }
                Err(_) => 0.0,
            }
        }
    }
}

/// Format de texte centré (horizontalement et verticalement).
pub fn text_format(gpu: &Gpu, family: &str, size: f32, weight: DWRITE_FONT_WEIGHT) -> Result<IDWriteTextFormat> {
    unsafe {
        let f = gpu.dwrite.CreateTextFormat(
            &HSTRING::from(family),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &HSTRING::from("fr-FR"),
        )?;
        f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(f)
    }
}

/// Format aligné à gauche, centré verticalement, tronqué par « … ».
pub fn text_format_leading(gpu: &Gpu, family: &str, size: f32, weight: DWRITE_FONT_WEIGHT) -> Result<IDWriteTextFormat> {
    let f = text_format(gpu, family, size, weight)?;
    unsafe {
        f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        let sign = gpu.dwrite.CreateEllipsisTrimmingSign(&f)?;
        let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        f.SetTrimming(&trim, &sign)?;
    }
    Ok(f)
}

impl Painter<'_> {
    /// Remplit un polygone (coordonnées en pixels) avec un pinceau quelconque.
    pub fn fill_polygon(&self, pts: &[(f32, f32)], brush: &ID2D1Brush) -> Result<()> {
        if pts.len() < 3 {
            return Ok(());
        }
        unsafe {
            let path = self.gpu.d2d_factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(Vector2 { X: pts[0].0, Y: pts[0].1 }, D2D1_FIGURE_BEGIN_FILLED);
            for p in &pts[1..] {
                sink.AddLine(Vector2 { X: p.0, Y: p.1 });
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.rt().FillGeometry(&path, brush, None);
        }
        Ok(())
    }

    pub fn stroke_polygon(&self, pts: &[(f32, f32)], c: Rgba, width: f32) {
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            self.line(a.0, a.1, b.0, b.1, c, width);
        }
    }
}
