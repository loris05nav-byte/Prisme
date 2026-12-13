//! Une page par entrée du menu latéral.

mod about;
mod appearance;
mod apps;
mod displays;
mod gaming;
mod general;
mod home;
mod performance;
mod shortcuts;
mod taskbar;
mod upcoming;

use crate::app::{Page, Settings};
use eframe::egui::Ui;

pub fn show(s: &mut Settings, ui: &mut Ui) {
    match s.page {
        Page::Home => home::show(s, ui),
        Page::Appearance => appearance::show(s, ui),
        Page::Taskbar => taskbar::show(s, ui),
        Page::Apps => apps::show(s, ui),
        Page::Widgets => upcoming::widgets(ui),
        Page::Music => upcoming::music(ui),
        Page::Audio => upcoming::audio(ui),
        Page::Files => upcoming::files(ui),
        Page::Gaming => gaming::show(s, ui),
        Page::Displays => displays::show(s, ui),
        Page::Shortcuts => shortcuts::show(s, ui),
        Page::Performance => performance::show(s, ui),
        Page::Extensions => upcoming::extensions(ui),
        Page::General => general::show(s, ui),
        Page::About => about::show(s, ui),
    }
}
