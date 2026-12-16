use crate::app::Settings;
use crate::{style, widgets::*};
use eframe::egui::{RichText, Ui};

pub fn show(_s: &mut Settings, ui: &mut Ui) {
    page_header(ui, "Raccourcis", "Raccourcis clavier et souris de Prisme.");
    card(ui, "Sécurité", |ui| {
        line(ui, "Ctrl + Alt + Maj + R", "Restaure immédiatement la barre des tâches Windows (fonctionne même si le dock est figé).");
    });
    ui.add_space(12.0);
    card(ui, "Clavier", |ui| {
        line(ui, "Win + A", "Centre de contrôle du thème : Wi-Fi, Bluetooth, luminosité, volume (réglable dans Barre des tâches).");
    });
    ui.add_space(12.0);
    card(ui, "Souris", |ui| {
        line(ui, "Clic", "Ouvre l'application, ou l'active / la réduit si elle est ouverte. Plusieurs fenêtres : passe à la suivante.");
        line(ui, "Clic du milieu", "Ouvre une nouvelle instance.");
        line(ui, "Clic droit", "Menu : fenêtres, épingler / retirer, emplacement du fichier, fermer.");
        line(ui, "Glisser une icône épinglée", "La déplace dans le dock.");
        line(ui, "Déposer un programme sur le dock", "L'épingle (aucune copie de fichier).");
        line(ui, "Déposer des fichiers sur une icône", "Les ouvre avec cette application.");
        line(ui, "Clic sur l'horloge", "Calendrier et notifications de Windows.");
    });
    ui.add_space(12.0);
    card(ui, "À venir", |ui| note(ui, "Raccourcis personnalisables (afficher/masquer le dock, ouvrir un widget, lecteur de musique)."));
}

fn line(ui: &mut Ui, keys: &str, what: &str) {
    ui.horizontal(|ui| {
        ui.add_sized([220.0, 22.0], eframe::egui::Label::new(RichText::new(keys).monospace().color(style::TEXT)));
        ui.label(RichText::new(what).color(style::TEXT_DIM));
    });
}
