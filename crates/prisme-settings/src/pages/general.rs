use crate::app::{Confirm, Settings};
use crate::{style, widgets::*};
use eframe::egui::{self, RichText, Ui};
use prisme_core::{Language, store::Store};

pub fn show(s: &mut Settings, ui: &mut Ui) {
    page_header(ui, "Général", "Démarrage, langue, sauvegardes, profils et réinitialisation.");
    card(ui, "Démarrage", |ui| {
        row(ui, "Démarrer avec Windows", "Lance le dock à l'ouverture de session (sans droits administrateur).", |ui| toggle(ui, &mut s.draft.general.autostart));
        row(ui, "Mode économie de ressources", "Aussi accessible depuis Accueil et Performances.", |ui| toggle(ui, &mut s.draft.performance.eco_mode));
    });
    ui.add_space(12.0);
    card(ui, "Mises à jour", |ui| {
        row(ui, "Mettre à jour automatiquement", "Prisme cherche une nouvelle version au démarrage puis toutes les 6 heures, et l'installe tout seul (le dock redémarre). Vos réglages sont conservés.", |ui| toggle(ui, &mut s.draft.general.auto_update));
    });
    ui.add_space(12.0);
    card(ui, "Langue", |ui| {
        row(ui, "Langue", "Pour l'instant, seule la date de l'horloge est traduite ; l'interface suivra.", |ui| {
            segmented(ui, &mut s.draft.general.language, &[(Language::Fr, "Français"), (Language::En, "English")])
        });
    });
    ui.add_space(12.0);

    card(ui, "Profils", |ui| {
        note(ui, "Un profil est une configuration complète (ex. « Travail », « Jeu »).");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut s.new_profile_name).hint_text("Nom du profil").desired_width(200.0));
            if primary_button(ui, "Enregistrer la configuration actuelle").clicked() {
                let name = s.new_profile_name.trim().to_string();
                match s.store.save_profile(&name, &s.draft) {
                    Ok(()) => {
                        s.profiles = s.store.list_profiles();
                        s.new_profile_name.clear();
                        s.notify(&format!("Profil « {name} » enregistré."));
                    }
                    Err(e) => s.notify_error(&e.to_string()),
                }
            }
        });
        for p in s.profiles.clone() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&p).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if danger_button(ui, "Supprimer").clicked() {
                        s.confirm = Some(Confirm::DeleteProfile(p.clone()));
                    }
                    if ui.button("Charger").clicked() {
                        s.confirm = Some(Confirm::LoadProfile(p.clone()));
                    }
                });
            });
        }
        if s.profiles.is_empty() {
            note(ui, "Aucun profil enregistré.");
        }
    });
    ui.add_space(12.0);

    card(ui, "Sauvegarde", |ui| {
        note(ui, "Les paramètres sont enregistrés automatiquement et conservés après redémarrage. Une copie de secours est tenue à jour.");
        ui.horizontal(|ui| {
            if ui.button("Exporter la configuration…").clicked() {
                if let Some(path) = rfd::FileDialog::new().set_file_name("prisme-config.toml").add_filter("Configuration Prisme", &["toml"]).save_file() {
                    match Store::export_config(&s.draft, &path) {
                        Ok(()) => s.notify("Configuration exportée."),
                        Err(e) => s.notify_error(&e.to_string()),
                    }
                }
            }
            if ui.button("Importer une configuration…").clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("Configuration Prisme", &["toml"]).pick_file() {
                    match Store::import_config(&path) {
                        Ok(c) => {
                            s.draft = c;
                            s.notify("Configuration importée.");
                        }
                        Err(e) => s.notify_error(&format!("Fichier illisible : {e}")),
                    }
                }
            }
            if ui.button("Ouvrir le dossier des paramètres").clicked() {
                crate::sys::open_folder(s.store.root());
            }
        });
    });
    ui.add_space(12.0);

    card(ui, "Réinitialisation", |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Restaurer les valeurs par défaut").clicked() {
                s.confirm = Some(Confirm::ResetAll);
            }
            for (label, key) in [("Apparence", "appearance"), ("Barre des tâches", "dock"), ("Performances", "performance"), ("Applications", "pinned"), ("Écrans", "monitors"), ("Général", "general")] {
                if ui.button(format!("Réinitialiser : {label}")).clicked() {
                    s.confirm = Some(Confirm::ResetSection(key));
                }
            }
        });
        ui.add_space(6.0);
        if danger_button(ui, "Réinitialiser complètement Prisme").clicked() {
            s.confirm = Some(Confirm::ResetSoftware);
        }
        ui.label(RichText::new("Supprime aussi les profils et thèmes personnels.").small().color(style::TEXT_DIM));
    });
}
