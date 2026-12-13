//! Lancement d'applications et de fichiers via le Shell Windows.

use crate::util::{Wide, hstring};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::Environment::ExpandEnvironmentStringsW,
    UI::{
        Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_LWIN},
        Shell::ShellExecuteW,
        WindowsAndMessaging::{SW_SHOWNORMAL},
    },
};
use windows::core::{PCWSTR, w};

/// Développe les variables %VAR% d'un chemin.
pub fn expand(path: &str) -> String {
    if !path.contains('%') {
        return path.to_string();
    }
    let src = Wide::new(path);
    let mut buf = vec![0u16; 2048];
    let n = unsafe { ExpandEnvironmentStringsW(src.pcwstr(), Some(&mut buf)) } as usize;
    if n == 0 || n > buf.len() {
        return path.to_string();
    }
    String::from_utf16_lossy(&buf[..n.saturating_sub(1)])
}

/// Ouvre un programme, un document ou un dossier. Renvoie une erreur lisible en cas d'échec.
pub fn open(path: &str, args: &str) -> Result<(), String> {
    let p = expand(path);
    let a = hstring(args);
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &hstring(&p),
            if args.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) },
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute renvoie une valeur > 32 en cas de succès.
    if r.0 as isize > 32 { Ok(()) } else { Err(format!("impossible d'ouvrir « {p} » (code {})", r.0 as isize)) }
}

/// Ouvre l'application avec des fichiers (glisser-déposer de fichiers sur une icône).
pub fn open_with(app: &str, files: &[String]) -> Result<(), String> {
    let args = files.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(" ");
    open(app, &args)
}

/// Affiche le fichier dans l'Explorateur (sélectionné).
pub fn reveal(path: &str) -> Result<(), String> {
    open("explorer.exe", &format!("/select,\"{}\"", expand(path)))
}

/// Ouvre le menu Démarrer de Windows (équivalent de la touche Windows).
pub fn open_start_menu() {
    let key = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(VK_LWIN.0), dwFlags: flags, ..Default::default() } },
    };
    unsafe {
        SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
    }
}

/// Ouvre une page des Paramètres Windows (ex. "ms-settings:sound").
pub fn open_settings_uri(uri: &str) -> Result<(), String> {
    open(uri, "")
}

/// Envoie un message à une fenêtre identifiée par sa classe (communication entre composants Prisme).
pub fn post_to_class(class: &str, msg: u32, wparam: usize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
    unsafe {
        match FindWindowW(&hstring(class), None) {
            Ok(h) if !h.is_invalid() => PostMessageW(Some(h), msg, WPARAM(wparam), LPARAM(0)).is_ok(),
            _ => false,
        }
    }
}

pub fn find_class(class: &str) -> Option<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    unsafe { FindWindowW(&hstring(class), None).ok().filter(|h| !h.is_invalid()) }
}

/// Cible d'un raccourci .lnk (chemin de l'exécutable), si elle est lisible.
pub fn resolve_shortcut(lnk: &str) -> Option<String> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::Interface;
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&hstring(lnk), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let s = crate::util::from_wide(&buf);
        (!s.is_empty()).then(|| expand(&s))
    }
}

/// Envoie une combinaison de touches (ex. Win+N pour le calendrier de Windows 11).
pub fn send_keys(keys: &[u16]) {
    let mut inputs = Vec::with_capacity(keys.len() * 2);
    let key = |vk: u16, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), dwFlags: flags, ..Default::default() } },
    };
    for &k in keys {
        inputs.push(key(k, KEYBD_EVENT_FLAGS(0)));
    }
    for &k in keys.iter().rev() {
        inputs.push(key(k, KEYEVENTF_KEYUP));
    }
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}
