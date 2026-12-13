//! État de l'application de paramètres : brouillon, application, navigation, confirmations.

use crate::{pages, style, sys, widgets};
use eframe::egui::{self, Color32, RichText, TextureHandle};
use prisme_core::{Config, store::Store, theme::Theme};
use std::{collections::HashMap, time::Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Appearance,
    Taskbar,
    Apps,
    Widgets,
    Music,
    Audio,
    Files,
    Gaming,
    Displays,
    Shortcuts,
    Performance,
    Extensions,
    General,
    About,
}

impl Page {
    pub const ALL: [Page; 15] = [
        Page::Home,
        Page::Appearance,
        Page::Taskbar,
        Page::Apps,
        Page::Widgets,
        Page::Music,
        Page::Audio,
        Page::Files,
        Page::Gaming,
        Page::Displays,
        Page::Shortcuts,
        Page::Performance,
        Page::Extensions,
        Page::General,
        Page::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Home => "Accueil",
            Page::Appearance => "Apparence",
            Page::Taskbar => "Barre des tâches",
            Page::Apps => "Applications",
            Page::Widgets => "Widgets",
            Page::Music => "Musique",
            Page::Audio => "Audio",
            Page::Files => "Fichiers",
            Page::Gaming => "Gaming",
            Page::Displays => "Écrans",
            Page::Shortcuts => "Raccourcis",
            Page::Performance => "Performances",
            Page::Extensions => "Extensions",
            Page::General => "Général",
            Page::About => "À propos",
        }
    }

    /// Glyphe de la police d'icônes Windows (Segoe MDL2 / Fluent Icons).
    pub fn glyph(self) -> &'static str {
        match self {
            Page::Home => "\u{E80F}",
            Page::Appearance => "\u{E790}",
            Page::Taskbar => "\u{E8A9}",
            Page::Apps => "\u{E71D}",
            Page::Widgets => "\u{ECA5}",
            Page::Music => "\u{E8D6}",
            Page::Audio => "\u{E767}",
            Page::Files => "\u{E8B7}",
            Page::Gaming => "\u{E7FC}",
            Page::Displays => "\u{E7F4}",
            Page::Shortcuts => "\u{E765}",
            Page::Performance => "\u{E9D9}",
            Page::Extensions => "\u{EA86}",
            Page::General => "\u{E713}",
            Page::About => "\u{E946}",
        }
    }
}

/// Action qui demande une confirmation explicite.
#[derive(Clone, Debug)]
pub enum Confirm {
    ResetAll,
    ResetSection(&'static str),
    ResetSoftware,
    DeleteProfile(String),
    DeleteTheme(String),
    LoadProfile(String),
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub until: Instant,
}

pub struct Settings {
    pub store: Store,
    /// Configuration telle qu'enregistrée sur disque (donc appliquée par le dock).
    pub saved: Config,
    /// Configuration en cours d'édition.
    pub draft: Config,
    /// Applique chaque modification immédiatement (sinon : boutons Appliquer / Annuler).
    pub live: bool,
    pub page: Page,
    pub toast: Option<Toast>,
    pub confirm: Option<Confirm>,
    pub icons: HashMap<String, TextureHandle>,
    icons_failed: std::collections::HashSet<String>,
    pub sampler: sys::Sampler,
    pub dock_pid: Option<u32>,
    pub guardian: bool,
    pub user_themes: Vec<Theme>,
    pub profiles: Vec<String>,
    pub new_theme_name: String,
    pub new_profile_name: String,
    pub monitors: Vec<prisme_win::monitors::Monitor>,
    dirty_since: Option<Instant>,
    disk_mtime: Option<std::time::SystemTime>,
    last_disk_check: Instant,
    titlebar_done: bool,
    accent_applied: Color32,
    pub on_battery: bool,
}

impl Settings {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        style::install_fonts(&cc.egui_ctx);
        let store = Store::new(prisme_win::paths::config_dir());
        let loaded = store.load();
        let accent = style::color(loaded.config.appearance.accent);
        style::apply(&cc.egui_ctx, accent);
        let mut s = Settings {
            user_themes: store.list_themes(),
            profiles: store.list_profiles(),
            disk_mtime: std::fs::metadata(store.config_path()).and_then(|m| m.modified()).ok(),
            store,
            saved: loaded.config.clone(),
            draft: loaded.config,
            live: true,
            page: Page::Home,
            toast: None,
            confirm: None,
            icons: HashMap::new(),
            icons_failed: Default::default(),
            sampler: sys::Sampler::new(),
            dock_pid: sys::dock_pid(),
            guardian: sys::guardian_running(),
            new_theme_name: String::new(),
            new_profile_name: String::new(),
            monitors: prisme_win::monitors::all(),
            dirty_since: None,
            last_disk_check: Instant::now(),
            titlebar_done: false,
            accent_applied: accent,
            on_battery: prisme_win::process::on_battery(),
        };
        if let Some(w) = loaded.warning {
            s.notify_error(&w);
        }
        s
    }

    pub fn notify(&mut self, text: &str) {
        self.toast = Some(Toast { text: text.into(), error: false, until: Instant::now() + std::time::Duration::from_secs(4) });
    }

    pub fn notify_error(&mut self, text: &str) {
        self.toast = Some(Toast { text: text.into(), error: true, until: Instant::now() + std::time::Duration::from_secs(7) });
    }

    pub fn dirty(&self) -> bool {
        self.draft != self.saved
    }

    /// Enregistre le brouillon : le dock l'applique dès l'écriture du fichier.
    pub fn apply(&mut self) {
        self.draft.sanitize();
        match self.store.save(&self.draft) {
            Ok(()) => {
                self.saved = self.draft.clone();
                self.disk_mtime = std::fs::metadata(self.store.config_path()).and_then(|m| m.modified()).ok();
                // Le démarrage automatique est appliqué par le dock ; s'il ne tourne pas, on le fait ici.
                if self.dock_pid.is_none() {
                    if let Ok(exe) = std::env::current_exe() {
                        let dock = exe.with_file_name("prisme-dock.exe");
                        if dock.exists() && prisme_win::autostart::is_enabled() != self.saved.general.autostart {
                            let _ = prisme_win::autostart::set(self.saved.general.autostart, &dock);
                        }
                    }
                }
            }
            Err(e) => self.notify_error(&format!("Enregistrement impossible : {e}")),
        }
    }

    pub fn revert(&mut self) {
        self.draft = self.saved.clone();
    }

    /// Icône d'application chargée une seule fois puis gardée en texture.
    pub fn ensure_icon(&mut self, ctx: &egui::Context, path: &str) {
        if path.is_empty() || self.icons.contains_key(path) || self.icons_failed.contains(path) {
            return;
        }
        match sys::icon_rgba(path, 64) {
            Some((w, h, px)) => {
                let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &px);
                let t = ctx.load_texture(format!("icon:{path}"), img, egui::TextureOptions::LINEAR);
                self.icons.insert(path.to_string(), t);
            }
            None => {
                self.icons_failed.insert(path.to_string());
            }
        }
    }

    pub fn ensure_pinned_icons(&mut self, ctx: &egui::Context) {
        let keys: Vec<String> = self.draft.pinned.iter().map(|p| p.icon.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| p.path.clone())).collect();
        for k in keys {
            self.ensure_icon(ctx, &k);
        }
    }

    pub fn forget_icon(&mut self, path: &str) {
        self.icons.remove(path);
        self.icons_failed.remove(path);
    }

    /// Le dock a pu modifier la configuration (icône déplacée, épinglage) : on recharge
    /// si aucune modification locale n'est en attente.
    fn check_disk(&mut self) {
        if self.last_disk_check.elapsed().as_secs_f32() < 2.0 {
            return;
        }
        self.last_disk_check = Instant::now();
        self.dock_pid = sys::dock_pid();
        self.guardian = sys::guardian_running();
        self.on_battery = prisme_win::process::on_battery();
        let m = std::fs::metadata(self.store.config_path()).and_then(|m| m.modified()).ok();
        if m != self.disk_mtime {
            self.disk_mtime = m;
            if !self.dirty() {
                let l = self.store.load();
                self.saved = l.config.clone();
                self.draft = l.config;
            }
        }
    }

    pub fn run_confirmed(&mut self, c: Confirm) {
        match c {
            Confirm::ResetAll => {
                let pinned = self.draft.pinned.clone();
                self.draft = Config::default();
                self.draft.pinned = pinned;
                self.notify("Valeurs par défaut restaurées (applications épinglées conservées).");
            }
            Confirm::ResetSection(s) => {
                let d = Config::default();
                match s {
                    "appearance" => self.draft.appearance = d.appearance,
                    "dock" => self.draft.dock = d.dock,
                    "performance" => self.draft.performance = d.performance,
                    "pinned" => self.draft.pinned = d.pinned,
                    "monitors" => self.draft.monitors = d.monitors,
                    "general" => self.draft.general = d.general,
                    _ => {}
                }
                self.notify("Catégorie réinitialisée.");
            }
            Confirm::ResetSoftware => {
                self.draft = Config::default();
                for p in self.store.list_profiles() {
                    let _ = self.store.delete_profile(&p);
                }
                for t in self.store.list_themes() {
                    let _ = self.store.delete_theme(&t.name);
                }
                self.profiles.clear();
                self.user_themes.clear();
                self.apply();
                self.notify("Prisme a été réinitialisé.");
            }
            Confirm::DeleteProfile(n) => {
                match self.store.delete_profile(&n) {
                    Ok(()) => self.notify(&format!("Profil « {n} » supprimé.")),
                    Err(e) => self.notify_error(&e.to_string()),
                }
                self.profiles = self.store.list_profiles();
            }
            Confirm::DeleteTheme(n) => {
                match self.store.delete_theme(&n) {
                    Ok(()) => self.notify(&format!("Thème « {n} » supprimé.")),
                    Err(e) => self.notify_error(&e.to_string()),
                }
                self.user_themes = self.store.list_themes();
            }
            Confirm::LoadProfile(n) => match self.store.load_profile(&n) {
                Ok(c) => {
                    self.draft = c;
                    self.notify(&format!("Profil « {n} » chargé."));
                }
                Err(e) => self.notify_error(&format!("Profil illisible : {e}")),
            },
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let accent = style::color(self.draft.appearance.accent);
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (r, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
            let c = r.center();
            ui.painter().add(egui::Shape::convex_polygon(
                vec![egui::pos2(c.x, c.y - 11.0), egui::pos2(c.x + 12.0, c.y + 9.0), egui::pos2(c.x - 12.0, c.y + 9.0)],
                accent,
                egui::Stroke::new(1.0, Color32::from_white_alpha(140)),
            ));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("Prisme").font(widgets::bold(19.0)));
                ui.label(RichText::new(format!("version {}", prisme_core::VERSION)).small().color(style::TEXT_DIM));
            });
        });
        ui.add_space(14.0);
        let icons = style::has_icon_font();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for p in Page::ALL {
                let selected = self.page == p;
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width() - 8.0, 36.0), egui::Sense::click());
                let painter = ui.painter();
                let t = ui.ctx().animate_bool_responsive(resp.id, selected || resp.hovered());
                if t > 0.0 {
                    let fill = if selected { accent.gamma_multiply(0.22) } else { Color32::from_white_alpha((14.0 * t) as u8) };
                    painter.rect_filled(rect.shrink2(egui::vec2(6.0, 1.0)), egui::CornerRadius::same(10), fill);
                }
                if selected {
                    let bar = egui::Rect::from_center_size(egui::pos2(rect.left() + 8.0, rect.center().y), egui::vec2(3.0, 16.0));
                    painter.rect_filled(bar, egui::CornerRadius::same(2), accent);
                }
                let color = if selected { style::TEXT } else { style::TEXT_DIM };
                if icons {
                    painter.text(egui::pos2(rect.left() + 28.0, rect.center().y), egui::Align2::CENTER_CENTER, p.glyph(), widgets::icon_font(16.0), color);
                }
                painter.text(egui::pos2(rect.left() + if icons { 50.0 } else { 20.0 }, rect.center().y), egui::Align2::LEFT_CENTER, p.label(), egui::FontId::proportional(14.5), color);
                if resp.clicked() {
                    self.page = p;
                }
            }
        });
    }

    fn apply_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Appliquer immédiatement").small().color(style::TEXT_DIM));
            widgets::toggle(ui, &mut self.live);
            if !self.live && self.dirty() {
                ui.add_space(12.0);
                widgets::badge(ui, "Modifications non appliquées", style::WARN);
                if widgets::primary_button(ui, "Appliquer").clicked() {
                    self.apply();
                    self.notify("Modifications appliquées.");
                }
                if ui.button("Annuler").clicked() {
                    self.revert();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match self.dock_pid {
                Some(_) => widgets::badge(ui, "Dock actif", style::OK),
                None => widgets::badge(ui, "Dock arrêté", style::DANGER),
            });
        });
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = self.confirm.clone() else { return };
        let (title, body) = match &c {
            Confirm::ResetAll => ("Restaurer les valeurs par défaut ?", "Tous les réglages reviennent à leur valeur d'origine. Les applications épinglées sont conservées."),
            Confirm::ResetSection(_) => ("Réinitialiser cette catégorie ?", "Les réglages de cette catégorie reviennent à leur valeur d'origine."),
            Confirm::ResetSoftware => ("Réinitialiser complètement Prisme ?", "Configuration, profils et thèmes personnels seront supprimés. Action définitive."),
            Confirm::DeleteProfile(_) => ("Supprimer ce profil ?", "Le fichier du profil sera supprimé."),
            Confirm::DeleteTheme(_) => ("Supprimer ce thème ?", "Le thème personnel sera supprimé."),
            Confirm::LoadProfile(_) => ("Charger ce profil ?", "Les réglages actuels seront remplacés par ceux du profil."),
        };
        let mut close = false;
        let mut ok = false;
        egui::Modal::new(egui::Id::unique("prisme-confirm")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new(title).font(widgets::bold(17.0)));
            ui.add_space(4.0);
            ui.label(RichText::new(body).color(style::TEXT_DIM));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let danger = matches!(c, Confirm::ResetSoftware | Confirm::DeleteProfile(_) | Confirm::DeleteTheme(_));
                let b = if danger { widgets::danger_button(ui, "Confirmer") } else { widgets::primary_button(ui, "Confirmer") };
                if b.clicked() {
                    ok = true;
                }
                if ui.button("Annuler").clicked() {
                    close = true;
                }
            });
        });
        if ok {
            self.confirm = None;
            self.run_confirmed(c);
        } else if close {
            self.confirm = None;
        }
    }

    fn toast(&mut self, ctx: &egui::Context) {
        let Some(t) = self.toast.as_ref() else { return };
        if Instant::now() > t.until {
            self.toast = None;
            return;
        }
        let color = if t.error { style::DANGER } else { style::OK };
        let text = t.text.clone();
        egui::Area::new(egui::Id::unique("prisme-toast")).anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-20.0, -20.0)).show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgb(0x1C, 0x20, 0x2C))
                .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.6)))
                .corner_radius(egui::CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(16, 10))
                .show(ui, |ui| ui.label(RichText::new(text).color(color)));
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.titlebar_done {
            self.titlebar_done = true;
            sys::style_title_bar();
        }
        let accent = style::color(self.draft.appearance.accent);
        if accent != self.accent_applied {
            self.accent_applied = accent;
            style::apply(&ctx, accent);
        }
        self.check_disk();
        style::paint_background(ui, accent);

        egui::Panel::left("nav")
            .exact_size(230.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(Color32::from_rgba_premultiplied(6, 8, 12, 120)).stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(10))))
            .show(ui, |ui| self.sidebar(ui));

        egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 16, bottom: 0 })).show(ui, |ui| {
            self.apply_bar(ui);
            ui.add_space(4.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(980.0);
                pages::show(self, ui);
                ui.add_space(30.0);
            });
        });

        self.confirm_dialog(&ctx);
        self.toast(&ctx);

        // Application en temps réel : écriture groupée 250 ms après la dernière modification.
        if self.live && self.dirty() {
            let since = *self.dirty_since.get_or_insert_with(Instant::now);
            if since.elapsed().as_millis() >= 250 && !ctx.input(|i| i.pointer.any_down()) {
                self.apply();
                self.dirty_since = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
        } else {
            self.dirty_since = None;
        }
        // Rafraîchissement lent seulement pour les mesures et le suivi du fichier.
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
}
