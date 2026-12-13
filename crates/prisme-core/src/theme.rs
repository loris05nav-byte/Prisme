//! Thèmes : un thème est un jeu complet de réglages d'apparence, exportable en fichier `.prisme-theme`.

use crate::{color::Rgba, config::Appearance};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    #[serde(default)]
    pub author: String,
    pub appearance: Appearance,
}

fn preset(name: &str, accent: Rgba, tint: Rgba, text: Rgba, opacity: f32, intensity: f32, radius: f32) -> Theme {
    Theme {
        name: name.into(),
        author: "Prisme".into(),
        appearance: Appearance {
            theme: name.into(),
            accent,
            tint,
            text,
            opacity,
            blur: true,
            glass_intensity: intensity,
            border_width: 1.0,
            shadow: 0.5,
            corner_radius: radius,
            animations: true,
            animation_speed: 1.0,
        },
    }
}

/// Thèmes fournis avec le logiciel. Le premier est le thème par défaut.
pub fn builtin() -> Vec<Theme> {
    let white = Rgba::rgb8(0xF4, 0xF6, 0xFA);
    vec![
        preset("Nuit prismatique", Rgba::rgb8(0x7C, 0x9C, 0xFF), Rgba::rgb8(0x12, 0x14, 0x1C), white, 0.45, 0.65, 20.0),
        preset("Givre", Rgba::rgb8(0x5E, 0xC8, 0xF2), Rgba::rgb8(0xE8, 0xF0, 0xF8), Rgba::rgb8(0x12, 0x18, 0x22), 0.35, 0.8, 22.0),
        preset("Aurore", Rgba::rgb8(0xFF, 0x8A, 0x65), Rgba::rgb8(0x24, 0x14, 0x22), white, 0.5, 0.6, 18.0),
        preset("Graphite", Rgba::rgb8(0xB8, 0xBE, 0xC8), Rgba::rgb8(0x1A, 0x1A, 0x1C), white, 0.7, 0.35, 12.0),
        preset("Lagon", Rgba::rgb8(0x2E, 0xE6, 0xB0), Rgba::rgb8(0x0A, 0x24, 0x2A), white, 0.4, 0.7, 24.0),
    ]
}

impl Theme {
    pub fn to_toml(&self) -> Result<String, String> {
        toml::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn from_toml(s: &str) -> Result<Theme, String> {
        let mut t: Theme = toml::from_str(s).map_err(|e| format!("thème illisible : {e}"))?;
        if t.name.trim().is_empty() {
            return Err("le thème n'a pas de nom".into());
        }
        // Réutilise la validation de la configuration pour les bornes.
        let mut c = crate::Config { appearance: t.appearance.clone(), ..Default::default() };
        c.sanitize();
        t.appearance = c.appearance;
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_round_trip() {
        for t in builtin() {
            let s = t.to_toml().unwrap();
            assert_eq!(Theme::from_toml(&s).unwrap(), t);
        }
    }

    #[test]
    fn rejects_nameless_theme() {
        let mut t = builtin().remove(0);
        t.name = " ".into();
        assert!(Theme::from_toml(&t.to_toml().unwrap()).is_err());
    }
}
