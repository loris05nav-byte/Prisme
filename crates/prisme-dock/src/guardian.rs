//! Gardien : petit processus séparé (le même exécutable lancé avec `--guardian <pid>`).
//!
//! Il ne fait rien tant que le dock fonctionne (attente bloquante, 0 % CPU) et :
//! - restaure la barre Windows si le dock se termine sans l'avoir fait (plantage, arrêt forcé) ;
//! - restaure la barre si le dock ne répond plus pendant 10 secondes ;
//! - possède le raccourci d'urgence Ctrl+Alt+Maj+R, qui fonctionne même si le dock est figé.

use prisme_win::{paths, taskbar};
use std::time::Instant;
use windows::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE},
    UI::{
        Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey},
        WindowsAndMessaging::*,
    },
};
use windows::core::w;

pub const HOTKEY_EMERGENCY: i32 = 0x5052;

pub fn run(dock_pid: u32) {
    let Some(_lock) = prisme_win::process::SingleInstance::acquire("Local\\Prisme.Guardian") else { return };
    let Ok(dock) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, dock_pid) }) else {
        // Le dock a déjà disparu : on s'assure simplement que la barre est revenue.
        if taskbar::is_modified() {
            taskbar::restore();
        }
        return;
    };
    paths::log(&format!("gardien actif pour le dock {dock_pid}"));
    unsafe {
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Prisme.Guardian"), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).ok();
        let hotkey = RegisterHotKey(hwnd, HOTKEY_EMERGENCY, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, u32::from(b'R')).is_ok();
        if !hotkey {
            paths::log("gardien : raccourci d'urgence déjà pris par une autre application");
        }
        let mut hung_since: Option<Instant> = None;
        loop {
            let r = MsgWaitForMultipleObjects(Some(&[dock]), false, 5_000, QS_ALLINPUT);
            if r == WAIT_OBJECT_0 {
                // Le dock s'est terminé. Sortie propre = fichier d'état déjà supprimé.
                if taskbar::is_modified() {
                    paths::log("gardien : le dock s'est arrêté sans restaurer la barre, restauration");
                    taskbar::restore();
                }
                break;
            }
            if r == WAIT_TIMEOUT {
                // Vérification de vie du dock, toutes les 5 s seulement.
                let host = prisme_win::shell::find_class(crate::app::HOST_CLASS);
                let hung = host.is_some_and(|h| IsHungAppWindow(h).as_bool());
                match (hung, hung_since) {
                    (true, None) => hung_since = Some(Instant::now()),
                    (true, Some(t)) if t.elapsed().as_secs() >= 10 && taskbar::is_modified() => {
                        paths::log("gardien : le dock ne répond plus, restauration de la barre");
                        taskbar::restore();
                    }
                    (false, _) => hung_since = None,
                    _ => {}
                }
                continue;
            }
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_EMERGENCY {
                    paths::log("raccourci d'urgence : restauration de la barre Windows");
                    taskbar::restore();
                    prisme_win::shell::post_to_class(crate::app::HOST_CLASS, crate::app::WM_APP_TASKBAR_RESTORED, 0);
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let _ = CloseHandle(dock);
    }
}
