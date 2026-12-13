//! Prisme — application de paramètres.
//!
//! Processus séparé du dock, lancé seulement à la demande : quand elle est fermée,
//! elle ne consomme rien. Elle lit et écrit `config.toml` ; le dock applique les
//! changements dès que le fichier est enregistré.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod pages;
#[cfg(windows)]
mod preview;
#[cfg(windows)]
mod style;
#[cfg(windows)]
mod sys;
#[cfg(windows)]
mod widgets;

#[cfg(not(windows))]
fn main() {
    eprintln!("Les paramètres de Prisme ne fonctionnent que sous Windows 10/11.");
}

#[cfg(windows)]
fn main() -> eframe::Result {
    if !sys::single_instance() {
        return Ok(());
    }
    unsafe {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(sys::WINDOW_TITLE)
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([880.0, 560.0])
            .with_icon(std::sync::Arc::new(style::app_icon())),
        ..Default::default()
    };
    eframe::run_native(sys::WINDOW_TITLE, options, Box::new(|cc| Ok(Box::new(app::Settings::new(cc)))))
}
