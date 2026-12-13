//! Barre des tâches Windows : masquage réversible et restauration garantie.
//!
//! Principe : l'état d'origine est écrit sur disque *avant* toute modification. Tant que ce
//! fichier existe, la barre est considérée comme « modifiée par Prisme ». Il est relu :
//! - à la sortie normale du dock ;
//! - par le gardien (processus séparé) si le dock se termine anormalement ;
//! - au démarrage suivant de Prisme (après un plantage du PC, par exemple) ;
//! - par `prisme-dock.exe --restore-taskbar` (procédure manuelle de secours).

use crate::paths;
use prisme_core::TaskbarMode;
use std::{fs, path::PathBuf};
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    UI::{
        Shell::{ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage},
        WindowsAndMessaging::{FindWindowExW, FindWindowW, SW_HIDE, SW_SHOWNA, ShowWindow},
    },
};
use windows::core::w;

fn state_file() -> PathBuf {
    paths::state_dir().join("taskbar-original.txt")
}

/// Barre principale puis barres secondaires (autres écrans).
pub fn find_all() -> Vec<HWND> {
    let mut v = Vec::new();
    unsafe {
        if let Ok(h) = FindWindowW(w!("Shell_TrayWnd"), None) {
            if !h.is_invalid() {
                v.push(h);
            }
        }
        let mut after: Option<HWND> = None;
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), None) {
            if h.is_invalid() {
                break;
            }
            v.push(h);
            after = Some(h);
        }
    }
    v
}

fn abd() -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: find_all().first().copied().unwrap_or_default(),
        rc: RECT::default(),
        ..Default::default()
    }
}

/// État Windows actuel (masquage automatique, etc.).
pub fn get_state() -> u32 {
    let mut d = abd();
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) as u32 }
}

fn set_state(state: u32) {
    if get_state() == state {
        return; // un ABM_SETSTATE inutile fait réorganiser les icônes du bureau
    }
    let mut d = abd();
    d.lParam = LPARAM(state as isize);
    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut d);
    }
}

fn show_all(show: bool) {
    for h in find_all() {
        unsafe {
            let _ = ShowWindow(h, if show { SW_SHOWNA } else { SW_HIDE });
        }
    }
}

/// `true` si une modification de Prisme n'a pas encore été annulée.
pub fn is_modified() -> bool {
    state_file().exists()
}

fn remember_original() -> std::io::Result<()> {
    if is_modified() {
        return Ok(()); // l'original est déjà mémorisé : ne jamais l'écraser par un état modifié
    }
    fs::create_dir_all(paths::state_dir())?;
    prisme_core::store::write_atomic(&state_file(), &get_state().to_string())
}

/// Applique un mode. En cas d'échec d'écriture du fichier d'état, on refuse de toucher la barre.
pub fn apply(mode: TaskbarMode) {
    match mode {
        TaskbarMode::Keep => restore(),
        TaskbarMode::AutoHide | TaskbarMode::Hide => {
            if let Err(e) = remember_original() {
                paths::log(&format!("barre des tâches non modifiée : état d'origine non mémorisé ({e})"));
                return;
            }
            set_state(ABS_AUTOHIDE);
            show_all(mode == TaskbarMode::AutoHide);
            paths::log(&format!("barre des tâches : mode {mode:?} appliqué"));
        }
    }
}

/// Ré-applique le masquage (Explorer réaffiche parfois sa barre, par ex. après un redémarrage).
pub fn reenforce(mode: TaskbarMode) {
    if mode == TaskbarMode::Hide && is_modified() {
        show_all(false);
    }
}

/// Restaure la barre Windows telle qu'elle était. Sans danger si rien n'a été modifié.
pub fn restore() {
    let original = fs::read_to_string(state_file()).ok().and_then(|s| s.trim().parse::<u32>().ok());
    if let Some(state) = original {
        set_state(state);
    }
    show_all(true);
    if is_modified() {
        let _ = fs::remove_file(state_file());
        paths::log("barre des tâches restaurée");
    }
}
