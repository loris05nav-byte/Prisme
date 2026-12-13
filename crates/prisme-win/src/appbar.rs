//! Réservation d'espace (« appbar ») : les fenêtres maximisées s'arrêtent au bord du dock.

use prisme_core::Edge;
use windows::Win32::{
    Foundation::{HWND, RECT},
    UI::Shell::{ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage},
};

fn data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() }
}

/// Enregistre la fenêtre comme barre d'application. `callback` = message reçu lors des changements.
pub fn register(hwnd: HWND, callback: u32) -> bool {
    let mut d = data(hwnd);
    d.uCallbackMessage = callback;
    unsafe { SHAppBarMessage(ABM_NEW, &mut d) != 0 }
}

pub fn unregister(hwnd: HWND) {
    let mut d = data(hwnd);
    unsafe {
        SHAppBarMessage(ABM_REMOVE, &mut d);
    }
}

/// Réserve `thickness` pixels physiques le long de `edge` sur l'écran `monitor` (coordonnées écran).
pub fn reserve(hwnd: HWND, edge: Edge, monitor: RECT, thickness: i32) {
    let mut d = data(hwnd);
    d.uEdge = match edge {
        Edge::Bottom => ABE_BOTTOM,
        Edge::Top => ABE_TOP,
        Edge::Left => ABE_LEFT,
        Edge::Right => ABE_RIGHT,
    };
    d.rc = monitor;
    match edge {
        Edge::Bottom => d.rc.top = d.rc.bottom - thickness,
        Edge::Top => d.rc.bottom = d.rc.top + thickness,
        Edge::Left => d.rc.right = d.rc.left + thickness,
        Edge::Right => d.rc.left = d.rc.right - thickness,
    }
    unsafe {
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        // Windows peut avoir déplacé le rectangle (autre barre déjà présente) : on garde l'épaisseur.
        match edge {
            Edge::Bottom => d.rc.top = d.rc.bottom - thickness,
            Edge::Top => d.rc.bottom = d.rc.top + thickness,
            Edge::Left => d.rc.right = d.rc.left + thickness,
            Edge::Right => d.rc.left = d.rc.right - thickness,
        }
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
}
