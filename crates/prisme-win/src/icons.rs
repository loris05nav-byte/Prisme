//! Extraction d'icônes en pixels BGRA prémultipliés, prêts pour le GPU.
//! Le dock les convertit une seule fois en texture puis les garde en cache.

use crate::util::hstring;
use windows::Win32::{
    Foundation::SIZE,
    Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW,
        HBITMAP, HGDIOBJ, SelectObject,
    },
    UI::{
        Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY},
        WindowsAndMessaging::{DI_NORMAL, DrawIconEx, HICON},
    },
};

#[derive(Clone, Debug)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    /// BGRA 8 bits, alpha prémultiplié, lignes de haut en bas.
    pub pixels: Vec<u8>,
}

/// Icône d'un fichier, exécutable ou raccourci, à la taille demandée (en pixels physiques).
/// Nécessite COM initialisé sur le thread appelant.
pub fn from_path(path: &str, size: u32) -> Option<IconImage> {
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&hstring(path), None).ok()?;
        let hbmp = factory.GetImage(SIZE { cx: size as i32, cy: size as i32 }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let img = bitmap_pixels(hbmp);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        img
    }
}

fn bitmap_pixels(hbmp: HBITMAP) -> Option<IconImage> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(HGDIOBJ(hbmp.0), size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut _)) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth.max(1) as u32, bm.bmHeight.unsigned_abs().max(1));
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, hbmp, 0, h, Some(pixels.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if lines == 0 {
            return None;
        }
        fix_alpha(&mut pixels);
        Some(IconImage { width: w, height: h, pixels })
    }
}

/// Icône Windows (HICON) rendue dans une image 32 bits de la taille demandée.
pub fn from_hicon(icon: HICON, size: u32) -> Option<IconImage> {
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = CreateCompatibleDC(None);
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(dib) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, HGDIOBJ(dib.0));
        let ok = DrawIconEx(dc, 0, 0, icon, size as i32, size as i32, 0, None, DI_NORMAL).is_ok();
        let len = (size * size * 4) as usize;
        let mut pixels = std::slice::from_raw_parts(bits as *const u8, len).to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(dc);
        if !ok {
            return None;
        }
        // Anciennes icônes sans canal alpha : tout pixel coloré devient opaque.
        if pixels.chunks_exact(4).all(|p| p[3] == 0) {
            for p in pixels.chunks_exact_mut(4) {
                if p[0] | p[1] | p[2] != 0 {
                    p[3] = 255;
                }
            }
        }
        fix_alpha(&mut pixels);
        Some(IconImage { width: size, height: size, pixels })
    }
}

/// Garantit un alpha prémultiplié (Direct2D l'exige) : si une composante dépasse l'alpha,
/// l'image n'était pas prémultipliée.
pub fn fix_alpha(px: &mut [u8]) {
    let straight = px.chunks_exact(4).any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3]);
    if straight {
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
    }
}
