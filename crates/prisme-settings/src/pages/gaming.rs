use crate::app::Settings;
use crate::widgets::*;
use eframe::egui::Ui;

pub fn show(s: &mut Settings, ui: &mut Ui) {
    page_header(ui, "Gaming", "Le dock s'efface devant vos jeux, sans jamais interagir avec eux.");
    card(ui, "Plein écran", |ui| {
        row(ui, "Masquer le dock en plein écran", "Détection par Windows (notification appbar) et par la fenêtre active. Le dock revient dès le retour au bureau.", |ui| {
            toggle(ui, &mut s.draft.dock.hide_on_fullscreen)
        });
        note(ui, "Quand le dock est masqué, il ne dessine plus rien : aucune consommation GPU.");
    });
    ui.add_space(12.0);
    card(ui, "Garanties", |ui| {
        note(ui, "• Aucune injection de code dans les jeux, aucune lecture de leur mémoire.");
        note(ui, "• Aucune superposition (overlay) au-dessus des jeux.");
    });
    ui.add_space(12.0);
    card(ui, "À venir", |ui| {
        note(ui, "Suspension automatique des widgets et priorité basse (EcoQoS) pendant les sessions de jeu : arrivera avec le module Widgets.");
    });
}
