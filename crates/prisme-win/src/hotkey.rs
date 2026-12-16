//! Win+A ouvre le panneau de Prisme à la place de celui de Windows.
//!
//! L'Explorateur réserve Win+A (`RegisterHotKey` échoue) : il faut un crochet clavier bas niveau.
//! Il s'exécute dans Prisme, rien n'est injecté ailleurs. Il ne regarde que Win+A : aucune autre
//! touche n'est retenue, enregistrée ou transmise. Il tourne sur son propre thread pour ne jamais
//! ralentir la frappe pendant une animation du dock.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT},
        WindowsAndMessaging::*,
    },
};

static HOST: AtomicIsize = AtomicIsize::new(0);
static MSG_ID: AtomicU32 = AtomicU32::new(0);
/// A est enfoncé : la répétition automatique ne rouvre pas le panneau.
static HELD: AtomicBool = AtomicBool::new(false);

/// Crochet actif ; il est retiré quand la valeur est détruite.
pub struct WinA {
    thread: u32,
}

impl WinA {
    /// Poste `msg` à `host` à chaque Win+A.
    pub fn start(host: HWND, msg: u32) -> Option<Self> {
        HOST.store(host.0 as isize, Ordering::Relaxed);
        MSG_ID.store(msg, Ordering::Relaxed);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let module = GetModuleHandleW(None).ok().map(|h| h.into());
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), module, 0);
            let mut m = MSG::default();
            // Crée la file de messages avant d'annoncer le thread : l'arrêt ne peut pas se perdre.
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
            let _ = tx.send(hook.is_ok().then(|| GetCurrentThreadId()));
            let Ok(hook) = hook else { return };
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {}
            let _ = UnhookWindowsHookEx(hook);
        });
        rx.recv().ok().flatten().map(|thread| WinA { thread })
    }
}

impl Drop for WinA {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

fn down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 }
}

unsafe extern "system" fn proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && unsafe { (*(lp.0 as *const KBDLLHOOKSTRUCT)).vkCode } == u32::from(b'A') {
        let press = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if !press {
            HELD.store(false, Ordering::Relaxed);
        } else if (down(VK_LWIN) || down(VK_RWIN)) && !down(VK_CONTROL) && !down(VK_MENU) && !down(VK_SHIFT) {
            if !HELD.swap(true, Ordering::Relaxed) {
                // Touche sans effet : Windows n'a pas vu le A, et ouvrirait le menu Démarrer au
                // relâchement de Win.
                crate::shell::send_keys(&[0xE8]);
                let host = HWND(HOST.load(Ordering::Relaxed) as *mut _);
                unsafe {
                    let _ = PostMessageW(Some(host), MSG_ID.load(Ordering::Relaxed), WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}
