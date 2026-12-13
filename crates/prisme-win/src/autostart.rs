//! Démarrage avec Windows : clé « Run » de l'utilisateur courant (aucun droit administrateur).

use crate::util::hstring;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW,
    RegSetValueExW,
};
use windows::core::w;

const VALUE: &str = "Prisme";

fn open(access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Option<HKEY> {
    let mut key = HKEY::default();
    unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"), None, access, &mut key).ok().ok()? };
    Some(key)
}

pub fn is_enabled() -> bool {
    let mut size = 0u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            &hstring(VALUE),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
        .is_ok()
    }
}

/// Active ou désactive le lancement de `exe` à l'ouverture de session.
pub fn set(enabled: bool, exe: &std::path::Path) -> Result<(), String> {
    let key = open(if enabled { KEY_SET_VALUE } else { KEY_SET_VALUE | KEY_QUERY_VALUE }).ok_or("registre inaccessible")?;
    let r = unsafe {
        if enabled {
            let cmd = format!("\"{}\" --autostart", exe.display());
            let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(key, &hstring(VALUE), None, REG_SZ, Some(bytes))
        } else {
            let r = RegDeleteValueW(key, &hstring(VALUE));
            if r.is_err() && !is_enabled() { windows::Win32::Foundation::ERROR_SUCCESS } else { r }
        }
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    r.ok().map_err(|e| e.message())
}
