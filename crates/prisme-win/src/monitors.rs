//! Écrans : rectangle, zone de travail, DPI et nom de périphérique.

use crate::util::from_wide;
use windows::Win32::{
    Foundation::{LPARAM, POINT, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromPoint},
    UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
};
use windows::core::BOOL;

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub handle: isize,
    pub device: String,
    pub rect: RECT,
    pub work: RECT,
    pub dpi: u32,
    pub primary: bool,
}

impl Monitor {
    pub fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }
    pub fn hmonitor(&self) -> HMONITOR {
        HMONITOR(self.handle as _)
    }
}

pub fn info(h: HMONITOR) -> Option<Monitor> {
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    unsafe {
        if !GetMonitorInfoW(h, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
            return None;
        }
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        Some(Monitor {
            handle: h.0 as isize,
            device: from_wide(&mi.szDevice),
            rect: mi.monitorInfo.rcMonitor,
            work: mi.monitorInfo.rcWork,
            dpi: dx.max(96),
            primary: mi.monitorInfo.dwFlags & 1 != 0,
        })
    }
}

pub fn all() -> Vec<Monitor> {
    unsafe extern "system" fn each(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let v = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
        v.push(h);
        true.into()
    }
    let mut hs: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut hs as *mut _ as isize));
    }
    let mut v: Vec<Monitor> = hs.into_iter().filter_map(info).collect();
    v.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
    v
}

pub fn at_point(x: i32, y: i32) -> Option<Monitor> {
    info(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
}
