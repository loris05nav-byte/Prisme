//! Applications de la zone de notification, d'après ce que Windows en retient
//! (HKCU\Control Panel\NotifyIconSettings) : nom, image et programme. Lecture seule.
//!
//! shortcut: Windows ne dit pas quelles icônes sont affichées en ce moment ; on garde celles
//! dont le programme tourne. Une appli qui retire son icône sans quitter reste donc listée.

use crate::icons::IconImage;
use std::collections::HashSet;
use windows::Win32::{
    Foundation::{CloseHandle, ERROR_SUCCESS},
    Graphics::Imaging::*,
    System::{
        Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
        Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
        Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, REG_ROUTINE_FLAGS, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW},
    },
    UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
};
use windows::core::{GUID, PCWSTR, PWSTR, w};

pub struct NotifyApp {
    pub name: String,
    /// Chemin complet du programme.
    pub exe: String,
    pub image: Option<IconImage>,
}

/// Applications de la zone de notification dont le programme tourne, sans les composants
/// de Windows (dossier Windows). Images à `px` pixels.
pub fn running(px: u32) -> Vec<NotifyApp> {
    let live = running_paths();
    let windir = crate::shell::expand("%WINDIR%").to_lowercase();
    let mut seen = HashSet::new();
    let mut out: Vec<NotifyApp> = Vec::new();
    for (path, tip, png) in entries() {
        let Some(exe) = resolve(&path) else { continue };
        let key = exe.to_lowercase();
        if (!windir.is_empty() && key.starts_with(&windir)) || !live.contains(&key) {
            continue;
        }
        let name = tip.lines().next().unwrap_or("").chars().filter(|c| !matches!(c, '\u{202A}'..='\u{202E}')).collect::<String>().trim().to_string();
        // Même programme déclaré plusieurs fois : on garde l'entrée qui a un nom.
        if let Some(i) = out.iter().position(|a| a.exe.to_lowercase() == key) {
            if out[i].name.is_empty() && !name.is_empty() {
                out[i].name = name;
            }
            continue;
        }
        if !seen.insert(key) {
            continue;
        }
        let image = png.and_then(|b| decode_png(&b, px));
        out.push(NotifyApp { name, exe, image });
    }
    for a in &mut out {
        if a.name.is_empty() {
            let stem = std::path::Path::new(&a.exe).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            // « WhatsApp.Root » → « WhatsApp ».
            let base = stem.split('.').next().unwrap_or(&stem);
            let mut c = base.chars();
            a.name = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
        }
    }
    out
}

/// (chemin enregistré, info-bulle, image PNG) de chaque icône connue de Windows.
fn entries() -> Vec<(String, String, Option<Vec<u8>>)> {
    let mut out = Vec::new();
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Control Panel\\NotifyIconSettings"), Some(0), KEY_READ, &mut root) != ERROR_SUCCESS {
            return out;
        }
        let mut i = 0u32;
        loop {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            i += 1;
            let sub: Vec<u16> = name[..len as usize].iter().copied().chain(Some(0)).collect();
            let sub = PCWSTR(sub.as_ptr());
            let text = |v: PCWSTR| value(root, sub, v, RRF_RT_REG_SZ).map(|b| wide_to_string(&b)).unwrap_or_default();
            let path = text(w!("ExecutablePath"));
            if path.is_empty() {
                continue;
            }
            let tip = text(w!("InitialTooltip"));
            let png = value(root, sub, w!("IconSnapshot"), RRF_RT_REG_BINARY).filter(|b| b.starts_with(b"\x89PNG"));
            out.push((path, tip, png));
        }
        let _ = RegCloseKey(root);
    }
    out
}

fn value(root: HKEY, sub: PCWSTR, name: PCWSTR, flags: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    unsafe {
        let mut size = 0u32;
        if RegGetValueW(root, sub, name, flags, None, None, Some(&mut size)) != ERROR_SUCCESS || size == 0 || size > 1 << 20 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if RegGetValueW(root, sub, name, flags, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) != ERROR_SUCCESS {
            return None;
        }
        buf.truncate(size as usize);
        Some(buf)
    }
}

fn wide_to_string(b: &[u8]) -> String {
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&w)
}

/// Windows écrit les dossiers de programmes sous forme d'identifiant ({GUID}\reste).
fn resolve(path: &str) -> Option<String> {
    let Some(rest) = path.strip_prefix('{') else { return Some(path.to_string()) };
    let (id, tail) = rest.split_once('}')?;
    let folder: &GUID = match id.to_ascii_uppercase().as_str() {
        "6D809377-6AF0-444B-8957-A3773F02200E" => &FOLDERID_ProgramFiles,
        "7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E" => &FOLDERID_ProgramFilesX86,
        // Dossiers de Windows : composants système, jamais listés.
        _ => return None,
    };
    unsafe {
        let p = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None).ok()?;
        let base = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        Some(format!("{}{}", base?, tail))
    }
}

/// Chemins (en minuscules) des programmes qui tournent.
fn running_paths() -> HashSet<String> {
    let mut out = HashSet::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                if let Some(p) = crate::windows_list::exe_of_pid(e.th32ProcessID) {
                    out.insert(p.to_lowercase());
                }
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Ferme de force tous les processus de ce programme (jamais Prisme ni un composant de Windows).
/// Renvoie le nombre de processus arrêtés.
pub fn force_quit(exe: &str) -> usize {
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    let key = exe.to_lowercase();
    let windir = crate::shell::expand("%WINDIR%").to_lowercase();
    if key.is_empty() || (!windir.is_empty() && key.starts_with(&windir)) {
        return 0;
    }
    let me = std::process::id();
    let mut n = 0;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return 0 };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let pid = e.th32ProcessID;
                if pid != me && crate::windows_list::exe_of_pid(pid).is_some_and(|p| p.to_lowercase() == key) {
                    if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                        if TerminateProcess(h, 1).is_ok() {
                            n += 1;
                        }
                        let _ = CloseHandle(h);
                    }
                }
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    n
}

/// Image PNG → BGRA prémultiplié `px`×`px` (décodeur d'images de Windows).
fn decode_png(png: &[u8], px: u32) -> Option<IconImage> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let s = f.CreateStream().ok()?;
        s.InitializeFromMemory(png).ok()?;
        let dec = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let sc = f.CreateBitmapScaler().ok()?;
        sc.Initialize(&conv, px, px, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        let mut pixels = vec![0u8; (px * px * 4) as usize];
        sc.CopyPixels(std::ptr::null(), px * 4, &mut pixels).ok()?;
        Some(IconImage { width: px, height: px, pixels })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_program_folders_and_skips_windows_ones() {
        assert_eq!(resolve(r"C:\Apps\x.exe").as_deref(), Some(r"C:\Apps\x.exe"));
        assert!(resolve(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\Taskmgr.exe").is_none());
        let p = resolve(r"{6D809377-6AF0-444B-8957-A3773F02200E}\App\a.exe").unwrap();
        assert!(p.to_lowercase().ends_with(r"\app\a.exe") && !p.starts_with('{'));
    }

    /// Liste réelle de la machine : `cargo test -p prisme-win -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn list_this_machine() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        for a in running(32) {
            println!("{} | image={} | {}", a.name, a.image.is_some(), a.exe);
        }
    }
}
