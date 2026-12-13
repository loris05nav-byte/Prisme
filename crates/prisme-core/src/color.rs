use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Couleur RGBA en composantes 0..=1, sérialisée en "#RRGGBBAA" pour rester lisible dans le fichier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb8(r: u8, g: u8, b: u8) -> Self {
        Self::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
    }

    /// Couleur dominante d'une image BGRA : la teinte la plus présente en pondérant par la
    /// vivacité (le noir et le gris d'une pochette ne l'emportent pas), éclaircie pour rester
    /// visible à travers le verre. Image sans couleur : sa moyenne.
    pub fn dominant(bgra: &[u8]) -> Option<Rgba> {
        let mut bins = [[0.0f32; 4]; 12]; // poids, r, g, b
        let mut avg = [0.0f32; 3];
        let mut n = 0.0;
        for px in bgra.chunks_exact(4).filter(|p| p[3] > 127) {
            let (b, g, r) = (px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0);
            avg = [avg[0] + r, avg[1] + g, avg[2] + b];
            n += 1.0;
            let max = r.max(g).max(b);
            let d = max - r.min(g).min(b);
            if d < 0.15 || max < 0.2 {
                continue;
            }
            let hue = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
            let w = d * d;
            let bin = &mut bins[(hue * 2.0) as usize % 12];
            *bin = [bin[0] + w, bin[1] + r * w, bin[2] + g * w, bin[3] + b * w];
        }
        if n == 0.0 {
            return None;
        }
        let best = bins.iter().max_by(|a, b| a[0].total_cmp(&b[0]))?;
        // Moins de 1 % de pixels vraiment colorés : pochette considérée noir et blanc.
        let [r, g, b] = if best[0] > n * 0.002 { [best[1] / best[0], best[2] / best[0], best[3] / best[0]] } else { [avg[0] / n, avg[1] / n, avg[2] / n] };
        let k = 0.85 / r.max(g).max(b).max(0.05);
        let k = k.max(1.0);
        Some(Rgba::new((r * k).min(1.0), (g * k).min(1.0), (b * k).min(1.0), 1.0))
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self { a: a.clamp(0.0, 1.0), ..self }
    }

    /// Mélange linéaire vers `other` (t = 0 → self, t = 1 → other).
    pub fn lerp(self, other: Rgba, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self::new(
            self.r + (other.r - self.r) * t,
            self.g + (other.g - self.g) * t,
            self.b + (other.b - self.b) * t,
            self.a + (other.a - self.a) * t,
        )
    }

    pub fn to_hex(self) -> String {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02X}{:02X}{:02X}{:02X}", c(self.r), c(self.g), c(self.b), c(self.a))
    }

    /// Accepte "#RGB", "#RRGGBB" et "#RRGGBBAA".
    pub fn from_hex(s: &str) -> Option<Self> {
        let h = s.trim().strip_prefix('#')?;
        let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
        match h.len() {
            3 => {
                let n = |i: usize| u8::from_str_radix(h.get(i..i + 1)?, 16).ok().map(|v| v * 17);
                Some(Self::rgb8(n(0)?, n(1)?, n(2)?))
            }
            6 => Some(Self::rgb8(byte(0)?, byte(2)?, byte(4)?)),
            8 => Some(Self::rgb8(byte(0)?, byte(2)?, byte(4)?).with_alpha(byte(6)? as f32 / 255.0)),
            _ => None,
        }
    }

    /// Valeur 0xAABBGGRR attendue par l'API d'accentuation de DWM.
    pub fn to_abgr_u32(self) -> u32 {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        (c(self.a) << 24) | (c(self.b) << 16) | (c(self.g) << 8) | c(self.r)
    }

    /// Luminance relative approximative, utile pour choisir un texte clair ou sombre.
    pub fn luminance(self) -> f32 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }
}

impl Serialize for Rgba {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgba {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgba::from_hex(&s).ok_or_else(|| serde::de::Error::custom(format!("couleur invalide : {s}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        let c = Rgba::from_hex("#3A7BFFCC").unwrap();
        assert_eq!(c.to_hex(), "#3A7BFFCC");
        assert_eq!(Rgba::from_hex("#fff").unwrap().to_hex(), "#FFFFFFFF");
        assert!(Rgba::from_hex("123456").is_none());
        assert!(Rgba::from_hex("#12345").is_none());
    }

    #[test]
    fn dominant_prefers_vivid_hue_over_black() {
        // 3 pixels noirs, 1 rouge sombre, 1 vert moins présent en vivacité (ordre BGRA).
        let img = [0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 20, 20, 160, 255, 90, 120, 90, 255];
        let c = Rgba::dominant(&img).unwrap();
        assert!(c.r > 0.8 && c.g < 0.2 && c.b < 0.2, "{c:?}");
        let gray = Rgba::dominant(&[100, 100, 100, 255]).unwrap();
        assert!((gray.r - gray.b).abs() < 0.01 && gray.r > 0.8);
        assert!(Rgba::dominant(&[0, 0, 0, 0]).is_none());
    }

    #[test]
    fn abgr_layout() {
        assert_eq!(Rgba::new(1.0, 0.0, 0.0, 0.5).to_abgr_u32(), 0x8000_00FF);
    }
}
