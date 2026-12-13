//! Pages des modules pas encore développés : elles décrivent ce qui arrive,
//! sans afficher de réglage qui n'aurait aucun effet.

use crate::widgets::*;
use eframe::egui::Ui;

fn planned(ui: &mut Ui, title: &str, subtitle: &str, step: &str, items: &[&str]) {
    page_header(ui, title, subtitle);
    card(ui, &format!("Module prévu — {step}"), |ui| {
        for i in items {
            note(ui, &format!("• {i}"));
        }
        ui.add_space(6.0);
        note(ui, "Aucun réglage n'est affiché tant que la fonction n'existe pas réellement.");
    });
}

pub fn widgets(ui: &mut Ui) {
    planned(ui, "Widgets", "Calendrier, météo, statistiques, batterie, réseau, presse-papiers…", "étape 5", &[
        "Activer, désactiver, déplacer, redimensionner et configurer chaque widget.",
        "Chargement à la demande : un widget inactif ne consomme rien.",
        "Météo en option (seule fonction réseau), le reste fonctionne hors ligne.",
    ]);
}

pub fn music(ui: &mut Ui) {
    planned(ui, "Musique", "Lecteur intégré basé sur les contrôles multimédias de Windows.", "étape 4", &[
        "Lecture / pause, piste précédente / suivante, pochette, titre, artiste, progression.",
        "Lecteur détachable et redimensionnable.",
        "Paroles synchronisées en option (réseau facultatif).",
    ]);
}

pub fn audio(ui: &mut Ui) {
    planned(ui, "Audio", "Volume de chaque application.", "étape 3", &[
        "Détection des applications qui produisent du son, volume et sourdine individuels.",
        "Liste et choix des périphériques audio, accès rapide aux paramètres de son.",
    ]);
}

pub fn files(ui: &mut Ui) {
    planned(ui, "Fichiers", "File Shelf et historique du presse-papiers.", "étape 6", &[
        "Zone de dépôt de fichiers (raccourcis, jamais de copie), ouverture, organisation.",
        "Historique local du presse-papiers : recherche, épinglage, limite, désactivation totale.",
        "Contenus marqués comme sensibles par les gestionnaires de mots de passe ignorés.",
    ]);
}

pub fn extensions(ui: &mut Ui) {
    planned(ui, "Extensions", "Ajouter des modules sans réécrire Prisme.", "après l'étape 6", &[
        "Les modules (widgets, audio, musique) seront activables individuellement ici.",
        "Un module désactivé n'est pas chargé en mémoire.",
    ]);
}
