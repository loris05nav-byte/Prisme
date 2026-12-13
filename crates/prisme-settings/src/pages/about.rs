use crate::app::Settings;
use crate::{style, sys, widgets::*};
use eframe::egui::{RichText, Ui};
use prisme_win::paths;

pub fn show(s: &mut Settings, ui: &mut Ui) {
    page_header(ui, "À propos", "Prisme — dock et barre des tâches en verre liquide pour Windows.");
    card(ui, "", |ui| {
        ui.label(RichText::new(format!("Prisme {}", prisme_core::VERSION)).font(bold(20.0)));
        note(ui, "Rust natif · Direct2D · DirectComposition · flou par le compositeur Windows.");
        note(ui, "Licence MIT. Concept inspiré de Lucent Obsidian (Ayoub-Yone, MIT), sans reprise de son code ni de son identité graphique.");
        note(ui, &format!("Windows build {}", prisme_win::accent::windows_build()));
    });
    ui.add_space(12.0);
    card(ui, "Mise à jour", |ui| {
        note(ui, "Télécharge et installe la dernière version publiée sur GitHub. Vos réglages sont conservés ; le dock et cette fenêtre se ferment pendant l'installation, puis le dock redémarre.");
        ui.add_space(4.0);
        if primary_button(ui, "Mettre à jour Prisme").clicked() {
            match sys::run_update() {
                Ok(()) => s.notify("Mise à jour lancée…"),
                Err(e) => s.notify_error(&format!("Impossible de lancer la mise à jour : {e}")),
            }
        }
    });
    ui.add_space(12.0);
    card(ui, "Dossiers", |ui| {
        row(ui, "Paramètres", &s.store.root().display().to_string(), |ui| {
            if ui.button("Ouvrir").clicked() {
                sys::open_folder(s.store.root());
            }
        });
        row(ui, "Journal et état", &paths::state_dir().display().to_string(), |ui| {
            if ui.button("Ouvrir").clicked() {
                sys::open_folder(&paths::state_dir());
            }
        });
        if paths::is_portable() {
            badge(ui, "Mode portable", style::OK);
        }
    });
    ui.add_space(12.0);
    card(ui, "Récupération de la barre des tâches Windows", |ui| {
        note(ui, "1. Ctrl + Alt + Maj + R restaure immédiatement la barre.");
        note(ui, "2. Clic droit sur le dock → « Restaurer la barre des tâches Windows ».");
        note(ui, "3. Win + R, puis : prisme-dock.exe --restore-taskbar");
        note(ui, "4. La barre est aussi restaurée automatiquement à la fermeture, en cas d'erreur, de plantage ou au démarrage suivant.");
        ui.add_space(4.0);
        if primary_button(ui, "Restaurer la barre Windows maintenant").clicked() {
            prisme_win::taskbar::restore();
            s.draft.general.taskbar_mode = prisme_core::TaskbarMode::Keep;
            s.notify("Barre des tâches Windows restaurée.");
        }
    });
}
