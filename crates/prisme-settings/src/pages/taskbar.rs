use crate::app::{Confirm, Settings};
use crate::{preview, style, widgets::*};
use eframe::egui::Ui;
use prisme_core::{Align, Edge, FloatWhen, TaskbarMode, Visibility};

pub fn show(s: &mut Settings, ui: &mut Ui) {
    page_header(ui, "Barre des tâches", "Position, dimensions et comportement du dock.");
    s.ensure_pinned_icons(ui.ctx());
    card(ui, "Prévisualisation", |ui| {
        preview::dock_preview(ui, &s.draft, &s.icons, 220.0);
        note(ui, if s.live { "Les changements sont appliqués au dock en temps réel." } else { "Désactivez « Appliquer immédiatement » pour essayer ici avant d'appliquer, ou utilisez Appliquer / Annuler en haut." });
    });
    ui.add_space(12.0);

    let d = &mut s.draft.dock;
    card(ui, "Position et comportement", |ui| {
        row(ui, "Bord de l'écran", "", |ui| segmented(ui, &mut d.edge, &[(Edge::Bottom, "Bas"), (Edge::Top, "Haut"), (Edge::Left, "Gauche"), (Edge::Right, "Droite")]));
        row(ui, "Visibilité", "Masqué : le dock réapparaît quand la souris touche le bord.", |ui| segmented(ui, &mut d.visibility, &[(Visibility::Always, "Toujours visible"), (Visibility::AutoHide, "Masquage automatique")]));
        row(ui, "Pleine largeur", "La barre s'étend d'un bord à l'autre de l'écran.", |ui| toggle(ui, &mut d.full_width));
        ui.add_enabled_ui(d.full_width, |ui| {
            row(ui, "Alignement des icônes", "Avec la pleine largeur. Gauche : comme Windows 10.", |ui| segmented(ui, &mut d.align, &[(Align::Left, "Gauche"), (Align::Center, "Centre"), (Align::Right, "Droite")]))
        });
        row(ui, "Barre flottante", "La barre se détache du bord, s'arrondit et devient plus transparente (animé).", |ui| {
            segmented(ui, &mut d.float_when, &[(FloatWhen::Never, "Jamais"), (FloatWhen::AppOpen, "App ouverte"), (FloatWhen::NotMaximized, "Sauf app agrandie")])
        });
        ui.add_enabled_ui(d.float_when != FloatWhen::Never, |ui| {
            row(ui, "Cacher la barre flottante", "Elle glisse sous le bord et revient quand la souris touche le bas de l'écran. Sans effet si l'espace est réservé.", |ui| toggle(ui, &mut d.float_autohide));
            row(ui, "Largeur flottante", "0 = juste la place des icônes, 1 = toute la largeur.", |ui| slider(ui, &mut d.float_width, 0.0..=1.0, "", 2));
            row(ui, "Écart flottant", "Distance au bord en mode flottant.", |ui| slider(ui, &mut d.float_margin, 0.0..=60.0, " px", 0));
            row(ui, "Arrondi flottant", "", |ui| slider(ui, &mut d.float_radius, 0.0..=40.0, " px", 0));
            row(ui, "Opacité flottante", "Plus bas = plus transparent.", |ui| slider(ui, &mut d.float_opacity, 0.0..=1.0, "", 2));
        });
        row(ui, "Agrandir les applications", "Chaque nouvelle fenêtre s'ouvre en plein écran (agrandie).", |ui| toggle(ui, &mut d.maximize_apps));
        row(ui, "Effet d'apparition", "Une nouvelle fenêtre est révélée par un faisceau lumineux qui la balaie depuis la barre.", |ui| toggle(ui, &mut d.appear));
        row(ui, "Effet aspirateur", "Réduire ou rouvrir une appli depuis la barre : la fenêtre est aspirée dans son icône, ou en jaillit.", |ui| toggle(ui, &mut d.genie));
        row(ui, "Wi-Fi, son et batterie", "Icônes d'état dans la barre ; un clic ouvre le centre de contrôle.", |ui| toggle(ui, &mut d.status_icons));
        row(ui, "Centre de contrôle avec Win+A", "Win+A ouvre le panneau du thème. Désactivé : celui de Windows.", |ui| toggle(ui, &mut d.quick_panel));
        row(ui, "Icônes cachées", "Bouton ⌃ avec les applis de la zone de notification (Discord, OneDrive…).", |ui| toggle(ui, &mut d.tray));
        row(ui, "Volume à la molette", "Molette sur la barre : monte ou baisse le son de l'appareil.", |ui| toggle(ui, &mut d.wheel_volume));
        ui.add_enabled_ui(d.wheel_volume, |ui| row(ui, "Volume par appli", "Molette sur l'icône d'une appli qui joue du son : seulement son volume.", |ui| toggle(ui, &mut d.app_volume)));
        row(ui, "Masquer en plein écran", "Jeux, vidéos et présentations.", |ui| toggle(ui, &mut d.hide_on_fullscreen));
        ui.add_enabled_ui(d.visibility == Visibility::Always, |ui| {
            row(ui, "Réserver l'espace", "Les fenêtres maximisées s'arrêtent au bord du dock (toujours le cas sans barre flottante).", |ui| toggle(ui, &mut d.reserve_space));
        });
    });
    ui.add_space(12.0);
    card(ui, "Dimensions", |ui| {
        row(ui, "Taille des icônes", "", |ui| slider(ui, &mut d.icon_size, 16.0..=128.0, " px", 0));
        row(ui, "Agrandissement au survol", "1 = désactivé.", |ui| slider(ui, &mut d.magnification, 1.0..=2.5, "×", 2));
        row(ui, "Espacement", "Entre deux icônes.", |ui| slider(ui, &mut d.spacing, 0.0..=40.0, " px", 0));
        row(ui, "Marge intérieure", "Entre le bord du verre et les icônes.", |ui| slider(ui, &mut d.padding, 0.0..=40.0, " px", 0));
        row(ui, "Distance au bord", "Écart entre le dock et le bord de l'écran.", |ui| slider(ui, &mut d.margin, 0.0..=200.0, " px", 0));
        row(ui, "Arrondi", "", |ui| slider(ui, &mut s.draft.appearance.corner_radius, 0.0..=40.0, " px", 0));
        row(ui, "Opacité", "", |ui| slider(ui, &mut s.draft.appearance.opacity, 0.0..=1.0, "", 2));
    });
    ui.add_space(12.0);
    card(ui, "Éléments affichés", |ui| {
        row(ui, "Bouton Démarrer", "Ouvre le menu Démarrer de Windows.", |ui| toggle(ui, &mut d.show_start_button));
        row(ui, "Importer les épinglés de Windows", "Les applications épinglées à la barre Windows sont ajoutées au dock (une seule fois chacune).", |ui| toggle(ui, &mut d.import_windows_pins));
        row(ui, "Applications ouvertes", "Affiche aussi les applications non épinglées.", |ui| toggle(ui, &mut d.show_running));
        row(ui, "Horloge", "", |ui| toggle(ui, &mut d.show_clock));
        ui.add_enabled_ui(d.show_clock, |ui| row(ui, "Calendrier Prisme", "Clic sur l'horloge : calendrier du thème. Désactivé : panneau de Windows.", |ui| toggle(ui, &mut d.calendar)));
        ui.add_enabled_ui(d.show_clock, |ui| row(ui, "Afficher les secondes", "Un rafraîchissement par seconde au lieu d'un par minute.", |ui| toggle(ui, &mut d.clock_seconds)));
        row(ui, "Bouton Paramètres", "", |ui| toggle(ui, &mut d.show_settings_button));
    });
    ui.add_space(12.0);
    card(ui, "Lecteur de musique", |ui| {
        row(ui, "Lecteur dans la barre", "Apparaît quand une appli joue de la musique ou une vidéo (Spotify, navigateur…). Pas sur un bord gauche ou droit.", |ui| toggle(ui, &mut d.media_player));
        row(ui, "Couleur de la pochette", "La transparence de la barre prend la couleur de la musique en cours. 0 = désactivé.", |ui| slider(ui, &mut d.media_tint, 0.0..=1.0, "", 2));
        ui.add_enabled_ui(d.media_player, |ui| {
            row(ui, "Titre et artiste", "À côté de la pochette, avec la barre de progression.", |ui| toggle(ui, &mut d.media_title));
            ui.add_enabled_ui(d.media_title, |ui| row(ui, "Largeur du titre", "", |ui| slider(ui, &mut d.media_width, 60.0..=320.0, " px", 0)));
            row(ui, "Logo de l'application", "En petit sous la pochette.", |ui| toggle(ui, &mut d.media_source));
            row(ui, "Halo au rythme du son", "Le halo de la pochette bat avec la musique (~30 images/s pendant la lecture).", |ui| toggle(ui, &mut d.audio_glow));
            note(ui, "Clic sur la pochette : lecture/pause · ⏮ ⏭ : morceau précédent/suivant · ⟲ : répéter le morceau en boucle · clic sur le titre : ouvre l'appli. La couleur suit la couleur d'accent (page Apparence).");
        });
    });
    ui.add_space(12.0);
    card(ui, "Barre des tâches Windows", |ui| {
        row(ui, "Traitement", "Par sécurité, « Garder » est le réglage par défaut.", |ui| {
            segmented(ui, &mut s.draft.general.taskbar_mode, &[(TaskbarMode::Keep, "Garder"), (TaskbarMode::AutoHide, "Masquage auto"), (TaskbarMode::Hide, "Masquer")])
        });
        if s.draft.general.taskbar_mode != TaskbarMode::Keep {
            ui.label(eframe::egui::RichText::new("En cas de problème : Ctrl + Alt + Maj + R restaure immédiatement la barre Windows.").color(style::WARN));
        }
        ui.horizontal(|ui| {
            if ui.button("Restaurer la barre Windows maintenant").clicked() {
                prisme_win::taskbar::restore();
                s.draft.general.taskbar_mode = TaskbarMode::Keep;
                s.notify("Barre des tâches Windows restaurée.");
            }
        });
    });
    ui.add_space(12.0);
    if danger_button(ui, "Réinitialiser la barre des tâches").clicked() {
        s.confirm = Some(Confirm::ResetSection("dock"));
    }
}
