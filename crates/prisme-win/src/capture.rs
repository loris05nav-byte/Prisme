//! Capture d'une zone de l'écran telle qu'elle est affichée (GDI), pour les animations de fenêtre.

use crate::icons::IconImage;
use windows::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HGDIOBJ, ReleaseDC, SRCCOPY,
        SelectObject,
    },
};

/// Pixels de l'écran dans `r` (coordonnées écran), opaques.
pub fn screen(r: RECT) -> Option<IconImage> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut out = None;
        if let Ok(dib) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(dc, HGDIOBJ(dib.0));
            if BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY).is_ok() && !bits.is_null() {
                let mut pixels = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
                // GDI laisse l'alpha à 0 : l'image capturée est opaque.
                pixels.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
                out = Some(IconImage { width: w as u32, height: h as u32, pixels });
            }
            SelectObject(dc, old);
            let _ = DeleteObject(HGDIOBJ(dib.0));
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        out
    }
}
