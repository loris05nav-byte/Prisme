//! Modèle de configuration complet. Chaque champ a une valeur par défaut : un fichier ancien
//! ou partiel se charge toujours, les champs manquants prennent leur valeur par défaut.

use crate::color::Rgba;
use serde::{Deserialize, Serialize};

/// Version du schéma de configuration (pour les migrations futures).
pub const CONFIG_SCHEMA: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub schema: u32,
    /// Raccourcis de la barre Windows déjà importés (noms de fichier .lnk, en minuscules) :
    /// une application retirée du dock n'y revient pas.
    pub imported_pins: Vec<String>,
    pub general: General,
    pub appearance: Appearance,
    pub dock: DockSettings,
    pub performance: Performance,
    pub pinned: Vec<PinnedApp>,
    /// Réglages propres à un écran (identifié par son nom de périphérique Windows, ex. `\\.\DISPLAY2`).
    pub monitors: Vec<MonitorOverride>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema: CONFIG_SCHEMA,
            imported_pins: Vec::new(),
            general: General::default(),
            appearance: Appearance::default(),
            dock: DockSettings::default(),
            performance: Performance::default(),
            pinned: default_pins(),
            monitors: Vec::new(),
        }
    }
}

fn default_pins() -> Vec<PinnedApp> {
    vec![
        PinnedApp::new("Explorateur de fichiers", r"%WINDIR%\explorer.exe"),
        PinnedApp::new("Microsoft Edge", r"%ProgramFiles(x86)%\Microsoft\Edge\Application\msedge.exe"),
        PinnedApp::new("Gestionnaire des tâches", r"%WINDIR%\System32\Taskmgr.exe"),
    ]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub autostart: bool,
    pub language: Language,
    /// Installe seul les nouvelles versions publiées (vérifiées au démarrage puis toutes les 6 h).
    pub auto_update: bool,
    pub notifications: bool,
    /// Ce que Prisme fait de la barre des tâches Windows.
    pub taskbar_mode: TaskbarMode,
}

impl Default for General {
    fn default() -> Self {
        Self {
            autostart: false,
            language: Language::Fr,
            auto_update: true,
            notifications: true,
            taskbar_mode: TaskbarMode::Keep,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    Fr,
    En,
}

/// Traitement de la barre des tâches Windows. `Keep` est le défaut : on ne touche à rien.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskbarMode {
    /// La barre Windows reste telle quelle.
    Keep,
    /// La barre Windows passe en masquage automatique (réglage Windows standard).
    AutoHide,
    /// La barre Windows est cachée tant que Prisme tourne, puis restaurée.
    Hide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Edge {
    Bottom,
    Top,
    Left,
    Right,
}

impl Edge {
    pub fn is_vertical(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

/// Alignement des icônes dans une barre pleine largeur.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Quand la barre passe en mode flottant (détachée du bord, arrondie, plus transparente).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FloatWhen {
    /// Jamais : barre toujours collée au bord.
    Never,
    /// Dès qu'une application est ouverte sur l'écran.
    AppOpen,
    /// Sauf quand une application est agrandie : la barre redevient alors plate.
    NotMaximized,
}

/// Visibilité du dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Visibility {
    /// Toujours visible.
    Always,
    /// Se cache quand la souris s'éloigne, réapparaît au bord de l'écran.
    AutoHide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Quality {
    Eco,
    Low,
    Medium,
    High,
    Ultra,
}

impl Quality {
    pub const ALL: [Quality; 5] = [Quality::Ultra, Quality::High, Quality::Medium, Quality::Low, Quality::Eco];

    pub fn label(self) -> &'static str {
        match self {
            Quality::Ultra => "Ultra",
            Quality::High => "Élevé",
            Quality::Medium => "Moyen",
            Quality::Low => "Faible",
            Quality::Eco => "Économie",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// Nom du thème d'origine (informatif : les valeurs ci-dessous font foi).
    pub theme: String,
    /// Couleur d'accent : indicateurs, sélection, contours lumineux.
    pub accent: Rgba,
    /// Teinte du verre.
    pub tint: Rgba,
    /// Couleur du texte (horloge, étiquettes).
    pub text: Rgba,
    /// Opacité de la teinte du verre, 0 = transparent, 1 = opaque.
    pub opacity: f32,
    /// Flou de l'arrière-plan (désactivé automatiquement en qualité Faible et Économie).
    pub blur: bool,
    /// Intensité des reflets et du contour lumineux, 0..=1.
    pub glass_intensity: f32,
    /// Épaisseur du contour en pixels logiques.
    pub border_width: f32,
    /// Ombre portée, 0..=1.
    pub shadow: f32,
    /// Rayon des coins en pixels logiques.
    pub corner_radius: f32,
    pub animations: bool,
    /// Multiplicateur de vitesse des animations (1 = normal).
    pub animation_speed: f32,
}

impl Default for Appearance {
    fn default() -> Self {
        crate::theme::builtin()[0].appearance.clone()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockSettings {
    pub enabled: bool,
    pub edge: Edge,
    pub visibility: Visibility,
    /// Masque le dock quand une application est en plein écran (jeux, vidéos).
    pub hide_on_fullscreen: bool,
    /// Réserve l'espace du dock : les fenêtres maximisées ne passent pas dessous.
    pub reserve_space: bool,
    /// Barre de verre étirée sur toute la largeur de l'écran (comme la barre Windows).
    pub full_width: bool,
    /// Alignement des icônes quand `full_width` est actif.
    pub align: Align,
    /// Quand la barre devient « flottante » ; transition animée.
    pub float_when: FloatWhen,
    /// Écart au bord en mode flottant (px).
    pub float_margin: f32,
    /// Arrondi des coins en mode flottant (px).
    pub float_radius: f32,
    /// Opacité du verre en mode flottant (0..=1).
    pub float_opacity: f32,
    /// Largeur de la barre flottante, en part de la pleine largeur (0 = juste le contenu).
    pub float_width: f32,
    /// En mode flottant, la barre se cache et réapparaît quand la souris touche le bord.
    pub float_autohide: bool,
    /// Ajoute au dock les applications épinglées à la barre des tâches Windows.
    pub import_windows_pins: bool,
    /// Agrandit automatiquement chaque nouvelle fenêtre d'application.
    pub maximize_apps: bool,
    /// Molette sur la barre : monte ou baisse le volume de l'appareil.
    pub wheel_volume: bool,
    /// Bouton ⌃ : les applis de la zone de notification (Discord, OneDrive…) dans un menu du thème.
    pub tray: bool,
    /// Icônes réseau, volume et batterie ; un clic ouvre le panneau rapide.
    pub status_icons: bool,
    /// Win+A ouvre le panneau rapide du thème (sinon, celui de Windows).
    pub quick_panel: bool,
    /// Clic sur l'horloge : calendrier du thème (sinon, le panneau de Windows).
    pub calendar: bool,
    /// Molette sur l'icône d'une appli qui joue du son : volume de cette appli seulement.
    pub app_volume: bool,
    /// Le halo du lecteur de musique bat au rythme du son.
    pub audio_glow: bool,
    /// Réduire ou rouvrir une appli depuis le dock : la fenêtre est aspirée dans son icône
    /// (ou en jaillit), à la place de l'animation de Windows.
    pub genie: bool,
    /// Une nouvelle fenêtre d'appli est révélée par un faisceau qui la balaie depuis le dock.
    pub appear: bool,
    /// Lecteur de musique dans la barre (média en cours de Windows).
    pub media_player: bool,
    /// Titre et artiste à côté de la pochette.
    pub media_title: bool,
    /// Petit logo de l'application source sous la pochette.
    pub media_source: bool,
    /// Largeur de la zone titre/artiste (px).
    pub media_width: f32,
    /// Intensité de la couleur de la pochette dans le verre de la barre (0 = désactivé).
    pub media_tint: f32,
    /// Taille des icônes en pixels logiques.
    pub icon_size: f32,
    /// Agrandissement au survol (1 = désactivé, 2 = double).
    pub magnification: f32,
    /// Espace entre deux icônes.
    pub spacing: f32,
    /// Marge intérieure du dock.
    pub padding: f32,
    /// Distance entre le dock et le bord de l'écran.
    pub margin: f32,
    pub show_start_button: bool,
    pub show_running: bool,
    pub show_clock: bool,
    pub show_settings_button: bool,
    pub clock_seconds: bool,
}

impl DockSettings {
    /// L'espace de la barre est réservé : demandé, ou barre jamais flottante (collée au bord,
    /// les fenêtres agrandies s'arrêtent au-dessus comme avec la barre Windows).
    pub fn reserves(&self) -> bool {
        self.reserve_space || self.float_when == FloatWhen::Never
    }
}

impl Default for DockSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            edge: Edge::Bottom,
            visibility: Visibility::Always,
            hide_on_fullscreen: true,
            reserve_space: false,
            full_width: false,
            align: Align::Center,
            float_when: FloatWhen::Never,
            float_margin: 10.0,
            float_radius: 18.0,
            float_opacity: 0.3,
            float_width: 0.0,
            float_autohide: true,
            import_windows_pins: true,
            maximize_apps: false,
            wheel_volume: true,
            tray: false,
            status_icons: true,
            quick_panel: true,
            calendar: true,
            app_volume: true,
            audio_glow: true,
            genie: true,
            appear: true,
            media_player: true,
            media_title: true,
            media_source: true,
            media_width: 150.0,
            media_tint: 0.6,
            icon_size: 44.0,
            magnification: 1.5,
            spacing: 8.0,
            padding: 8.0,
            margin: 8.0,
            show_start_button: true,
            show_running: true,
            show_clock: true,
            show_settings_button: true,
            clock_seconds: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Performance {
    pub quality: Quality,
    /// Baisse la qualité automatiquement sur batterie ou machine peu puissante.
    pub auto_quality: bool,
    /// Mode économie : pas de flou, pas d'animations avancées, rafraîchissements espacés.
    pub eco_mode: bool,
    /// Fréquence maximale des animations (images par seconde).
    pub max_fps: u32,
}

impl Default for Performance {
    fn default() -> Self {
        Self { quality: Quality::High, auto_quality: true, eco_mode: false, max_fps: 60 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PinnedApp {
    pub name: String,
    /// Chemin de l'exécutable ou du raccourci. Les variables `%VAR%` sont développées.
    pub path: String,
    pub args: String,
    /// Icône personnalisée (fichier .ico, .exe ou .png), sinon celle de l'application.
    pub icon: Option<String>,
}

impl Default for PinnedApp {
    fn default() -> Self {
        Self { name: String::new(), path: String::new(), args: String::new(), icon: None }
    }
}

impl PinnedApp {
    pub fn new(name: &str, path: &str) -> Self {
        Self { name: name.into(), path: path.into(), ..Default::default() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorOverride {
    pub device: String,
    pub enabled: bool,
    pub edge: Option<Edge>,
    pub icon_size: Option<f32>,
}

impl Default for MonitorOverride {
    fn default() -> Self {
        Self { device: String::new(), enabled: true, edge: None, icon_size: None }
    }
}

/// Paramètres effectivement appliqués à un écran donné, après fusion des surcharges
/// et des contraintes de qualité.
#[derive(Clone, Debug, PartialEq)]
pub struct Effective {
    pub enabled: bool,
    pub edge: Edge,
    pub icon_size: f32,
    pub magnification: f32,
    pub blur: bool,
    pub animations: bool,
    pub highlights: bool,
    pub shadow: f32,
    pub max_fps: u32,
    pub quality: Quality,
}

impl Config {
    /// Ramène chaque valeur numérique dans une plage sûre (un fichier modifié à la main
    /// ne doit jamais produire un dock invisible ou géant).
    pub fn sanitize(&mut self) {
        let a = &mut self.appearance;
        a.opacity = clampf(a.opacity, 0.0, 1.0, 0.55);
        a.glass_intensity = clampf(a.glass_intensity, 0.0, 1.0, 0.6);
        a.border_width = clampf(a.border_width, 0.0, 4.0, 1.0);
        a.shadow = clampf(a.shadow, 0.0, 1.0, 0.5);
        a.corner_radius = clampf(a.corner_radius, 0.0, 40.0, 18.0);
        a.animation_speed = clampf(a.animation_speed, 0.25, 3.0, 1.0);
        let d = &mut self.dock;
        d.icon_size = clampf(d.icon_size, 16.0, 128.0, 44.0);
        d.magnification = clampf(d.magnification, 1.0, 2.5, 1.5);
        d.spacing = clampf(d.spacing, 0.0, 40.0, 8.0);
        d.float_margin = clampf(d.float_margin, 0.0, 60.0, 10.0);
        d.float_radius = clampf(d.float_radius, 0.0, 40.0, 18.0);
        d.float_opacity = clampf(d.float_opacity, 0.0, 1.0, 0.3);
        d.float_width = clampf(d.float_width, 0.0, 1.0, 0.0);
        d.media_width = clampf(d.media_width, 60.0, 320.0, 150.0);
        d.media_tint = clampf(d.media_tint, 0.0, 1.0, 0.6);
        d.padding = clampf(d.padding, 0.0, 40.0, 8.0);
        d.margin = clampf(d.margin, 0.0, 200.0, 8.0);
        self.performance.max_fps = self.performance.max_fps.clamp(15, 240);
        for m in &mut self.monitors {
            if let Some(s) = m.icon_size.as_mut() {
                *s = clampf(*s, 16.0, 128.0, 44.0);
            }
        }
        self.pinned.retain(|p| !p.path.trim().is_empty());
        self.schema = CONFIG_SCHEMA;
    }

    /// Qualité réellement appliquée (le mode économie l'emporte sur tout).
    pub fn quality(&self, on_battery: bool) -> Quality {
        if self.performance.eco_mode {
            Quality::Eco
        } else if self.performance.auto_quality && on_battery {
            self.performance.quality.min(Quality::Medium)
        } else {
            self.performance.quality
        }
    }

    pub fn effective(&self, device: &str, on_battery: bool) -> Effective {
        let o = self.monitors.iter().find(|m| m.device.eq_ignore_ascii_case(device));
        let quality = self.quality(on_battery);
        let animations = self.appearance.animations && quality >= Quality::Medium;
        Effective {
            enabled: self.dock.enabled && o.is_none_or(|m| m.enabled),
            edge: o.and_then(|m| m.edge).unwrap_or(self.dock.edge),
            icon_size: o.and_then(|m| m.icon_size).unwrap_or(self.dock.icon_size),
            magnification: if animations { self.dock.magnification } else { 1.0 },
            blur: self.appearance.blur && quality >= Quality::Medium,
            animations,
            highlights: quality >= Quality::High,
            shadow: if quality >= Quality::Medium { self.appearance.shadow } else { 0.0 },
            max_fps: match quality {
                Quality::Eco => 30,
                Quality::Low => 30.min(self.performance.max_fps),
                _ => self.performance.max_fps,
            },
            quality,
        }
    }
}

fn clampf(v: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { fallback }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_file_uses_defaults() {
        let c: Config = toml::from_str("[dock]\nicon_size = 60.0\n").unwrap();
        assert_eq!(c.dock.icon_size, 60.0);
        assert_eq!(c.dock.edge, Edge::Bottom);
        assert_eq!(c.general.taskbar_mode, TaskbarMode::Keep);
    }

    #[test]
    fn sanitize_clamps_and_drops_empty_pins() {
        let mut c = Config::default();
        c.dock.icon_size = 9000.0;
        c.appearance.opacity = f32::NAN;
        c.pinned.push(PinnedApp::new("vide", "  "));
        c.sanitize();
        assert_eq!(c.dock.icon_size, 128.0);
        assert_eq!(c.appearance.opacity, 0.55);
        assert!(c.pinned.iter().all(|p| !p.path.trim().is_empty()));
    }

    #[test]
    fn eco_mode_disables_effects() {
        let mut c = Config::default();
        c.performance.eco_mode = true;
        let e = c.effective(r"\\.\DISPLAY1", false);
        assert_eq!(e.quality, Quality::Eco);
        assert!(!e.blur && !e.animations && !e.highlights);
        assert_eq!(e.magnification, 1.0);
    }

    #[test]
    fn battery_caps_quality() {
        let mut c = Config::default();
        c.performance.quality = Quality::Ultra;
        assert_eq!(c.quality(true), Quality::Medium);
        assert_eq!(c.quality(false), Quality::Ultra);
    }

    #[test]
    fn monitor_override_applies() {
        let mut c = Config::default();
        c.monitors.push(MonitorOverride { device: r"\\.\DISPLAY2".into(), edge: Some(Edge::Left), ..Default::default() });
        assert_eq!(c.effective(r"\\.\display2", false).edge, Edge::Left);
        assert_eq!(c.effective(r"\\.\DISPLAY1", false).edge, Edge::Bottom);
    }
}
