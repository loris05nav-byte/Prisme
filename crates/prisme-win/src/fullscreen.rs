//! Détection d'une application en plein écran (jeu, vidéo, présentation), sans toucher au processus concerné.

use crate::windows_list::{class_name, pid_of};
use windows::Win32::{
    Foundation::{HWND, RECT},
    UI::{
        Shell::{QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState},
        WindowsAndMessaging::{GetForegroundWindow, GetWindowRect},
    },
};

/// Renvoie le rectangle de la fenêtre au premier plan si elle couvre entièrement l'écran `monitor`.
pub fn foreground_covers(monitor: RECT, own_pid: u32) -> bool {
    unsafe {
        let fg: HWND = GetForegroundWindow();
        if fg.is_invalid() || pid_of(fg) == own_pid {
            return false;
        }
        let class = class_name(fg);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        // Une fenêtre simplement agrandie (barre Windows masquée) n'est pas du plein écran.
        if windows::Win32::UI::WindowsAndMessaging::IsZoomed(fg).as_bool() {
            return false;
        }
        // Les applis à barre de titre maison (Discord, Spotify…) « s'agrandissent » en se
        // redimensionnant à la zone de travail, donc à tout l'écran quand rien n'est réservé :
        // elles gardent un cadre redimensionnable, contrairement aux jeux et vidéos plein écran.
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWL_STYLE, WS_THICKFRAME};
        if GetWindowLongPtrW(fg, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return false;
        }
        r.left <= monitor.left && r.top <= monitor.top && r.right >= monitor.right && r.bottom >= monitor.bottom
    }
}

/// Windows signale lui-même un jeu Direct3D plein écran exclusif ou le mode présentation.
pub fn system_busy() -> bool {
    unsafe { SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE || s == QUNS_BUSY) }
}
