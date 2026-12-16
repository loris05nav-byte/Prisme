//! Verre de fond géré par le compositeur Windows (DWM).
//!
//! Le flou est calculé par DWM sur le GPU, à partir de ce qu'il compose déjà : aucune capture
//! d'écran, aucun coût pour Prisme quand rien ne bouge. C'est la principale différence de
//! conception avec les docks qui recapturent le bureau plusieurs fois par seconde.

use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute},
    System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
};
use windows::core::{BOOL, s, w};


/// Type de verre demandé au compositeur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// Aucun effet (fenêtre transparente).
    None,
    /// Teinte translucide sans flou (très économique).
    Tint,
    /// Flou simple.
    Blur,
    /// Flou acrylique (flou + bruit + saturation), le plus proche d'un vrai verre.
    Acrylic,
}

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    gradient: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut core::ffi::c_void,
    size: usize,
}

type SetWca = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

/// Applique le verre à la fenêtre `hwnd`. `tint` est au format 0xAABBGGRR.
/// API non documentée mais stable depuis Windows 10 1803 ; en cas d'absence, renvoie `false`
/// et le dock se replie sur une teinte opaque dessinée par Prisme.
pub fn apply(hwnd: HWND, kind: Backdrop, tint: u32) -> bool {
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return false };
        let Some(f) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else { return false };
        let f: SetWca = std::mem::transmute(f);
        let state = match kind {
            Backdrop::None => 0,
            Backdrop::Tint => 2,
            // Windows 11 n'affiche plus le flou simple : il peint la fenêtre en noir.
            Backdrop::Blur if windows_build() < 22000 => 3,
            Backdrop::Blur | Backdrop::Acrylic => 4,
        };
        let mut policy = AccentPolicy { state, flags: 2, gradient: tint, animation: 0 };
        let mut data = CompositionData { attribute: 19, data: &mut policy as *mut _ as *mut _, size: size_of::<AccentPolicy>() };
        let ok = f(hwnd, &mut data).as_bool();
        // Windows 11 arrondit lui-même certaines fenêtres : on garde la main sur la forme.
        let pref = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const _, 4);
        ok
    }
}

/// Numéro de build de Windows (22000+ = Windows 11).
pub fn windows_build() -> u32 {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let mut buf = [0u16; 32];
    let mut size = (buf.len() * 2) as u32;
    unsafe {
        if RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
        .is_err()
        {
            return 0;
        }
    }
    crate::util::from_wide(&buf).parse().unwrap_or(0)
}
