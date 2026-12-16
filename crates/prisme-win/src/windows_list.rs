//! Fenêtres ouvertes « de la barre des tâches » et actions sur celles-ci.
//! Lecture via les API publiques de Windows uniquement (titre, style, processus propriétaire).

use crate::util::from_wide;
use windows::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, WPARAM},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    UI::{
        Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_MENU},
        WindowsAndMessaging::*,
    },
};
use windows::core::{BOOL, PWSTR};

#[derive(Clone, Debug, PartialEq)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    /// Chemin complet de l'exécutable, en minuscules (clé de regroupement).
    pub exe: String,
    pub pid: u32,
    pub minimized: bool,
}

impl WindowInfo {
    pub fn handle(&self) -> HWND {
        HWND(self.hwnd as _)
    }
}

pub fn exe_of_pid(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

pub fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut v as *mut u32 as *mut _, 4).is_ok() && v != 0 }
}

pub fn title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    from_wide(&buf[..n.max(0) as usize])
}

/// Même règle que la barre Windows : visible, non « cloaked », sans propriétaire
/// (ou forcée avec WS_EX_APPWINDOW), et pas une fenêtre d'outil.
pub fn is_taskbar_window(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || is_cloaked(hwnd) {
            return false;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let app = ex & WS_EX_APPWINDOW.0 != 0;
        if !app {
            if ex & WS_EX_TOOLWINDOW.0 != 0 || ex & WS_EX_NOACTIVATE.0 != 0 {
                return false;
            }
            if GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
                return false;
            }
        }
        GetWindowTextLengthW(hwnd) > 0
    }
}

/// Les applications du Store tournent dans ApplicationFrameHost : on retrouve le vrai processus
/// via la fenêtre enfant CoreWindow, quand elle existe.
fn resolve_uwp(hwnd: HWND, exe: String) -> String {
    if !exe.ends_with("applicationframehost.exe") {
        return exe;
    }
    struct Ctx {
        host: u32,
        found: Option<u32>,
    }
    unsafe extern "system" fn child(h: HWND, l: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(l.0 as *mut Ctx) };
        let pid = pid_of(h);
        if pid != ctx.host && class_name(h) == "Windows.UI.Core.CoreWindow" {
            ctx.found = Some(pid);
            return false.into();
        }
        true.into()
    }
    let mut ctx = Ctx { host: pid_of(hwnd), found: None };
    unsafe {
        let _ = EnumChildWindows(Some(hwnd), Some(child), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.found.and_then(exe_of_pid).map(|e| e.to_lowercase()).unwrap_or(exe)
}

pub fn describe(hwnd: HWND) -> Option<WindowInfo> {
    let pid = pid_of(hwnd);
    let exe = exe_of_pid(pid).unwrap_or_default().to_lowercase();
    Some(WindowInfo {
        hwnd: hwnd.0 as isize,
        title: title(hwnd),
        exe: resolve_uwp(hwnd, exe),
        pid,
        minimized: unsafe { IsIconic(hwnd).as_bool() },
    })
}

/// Liste les fenêtres de la barre des tâches, dans l'ordre Z (de la plus haute à la plus basse).
pub fn list(exclude_pid: u32) -> Vec<WindowInfo> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let v = unsafe { &mut *(l.0 as *mut Vec<HWND>) };
        if is_taskbar_window(h) {
            v.push(h);
        }
        true.into()
    }
    let mut hs: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut hs as *mut _ as isize));
    }
    hs.into_iter().filter(|h| pid_of(*h) != exclude_pid).filter_map(describe).collect()
}

pub fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

/// Met la fenêtre au premier plan (et la restaure si elle est réduite).
pub fn activate(hwnd: HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let done = || GetForegroundWindow() == hwnd;
        // Accepté par Windows : le passage au premier plan se termine de lui-même.
        if SetForegroundWindow(hwnd).as_bool() {
            return;
        }
        // Windows refuse souvent le premier plan à une autre appli que celle qui l'a :
        // on partage un instant la file d'entrée de la fenêtre active, ce qui lève le verrou.
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
        if done() {
            return;
        }
        // Dernier recours : un appui simulé sur Alt lève aussi le verrou
        // (technique documentée par Microsoft pour les lanceurs d'applications).
        let key = |flags: KEYBD_EVENT_FLAGS| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(VK_MENU.0), dwFlags: flags, ..Default::default() } },
        };
        SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(hwnd);
        if !done() {
            SwitchToThisWindow(hwnd, true);
        }
    }
}

/// Agrandit une fenêtre redimensionnable (bouton Agrandir présent) ; les boîtes de dialogue
/// et fenêtres de taille fixe sont laissées telles quelles.
pub fn maximize_if_resizable(hwnd: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    unsafe {
        // Fenêtre encore valide, affichée, prête (pas bloquée par une boîte modale ni figée).
        if !IsWindow(Some(hwnd)).as_bool()
            || !is_taskbar_window(hwnd)
            || !IsWindowEnabled(hwnd).as_bool()
            || IsHungAppWindow(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || IsZoomed(hwnd).as_bool()
        {
            return;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let resizable = style & WS_THICKFRAME.0 != 0 && style & WS_MAXIMIZEBOX.0 != 0;
        // Écrans de démarrage et lanceurs : fenêtres popup, jamais agrandies.
        if resizable && style & WS_POPUP.0 == 0 {
            // Asynchrone : ne bloque ni le dock ni l'appli qui démarre.
            let _ = ShowWindowAsync(hwnd, SW_MAXIMIZE);
        }
    }
}

/// Le bureau Windows (fond d'écran et icônes) : Progman ou WorkerW.
pub fn is_desktop(hwnd: HWND) -> bool {
    !hwnd.is_invalid() && matches!(class_name(hwnd).as_str(), "Progman" | "WorkerW")
}

pub fn is_maximized(hwnd: HWND) -> bool {
    unsafe { IsZoomed(hwnd).as_bool() }
}

pub fn is_minimized(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd).as_bool() }
}

/// `true` si la fenêtre est (surtout) sur l'écran donné.
pub fn on_monitor(hwnd: HWND, monitor: windows::Win32::Graphics::Gdi::HMONITOR) -> bool {
    unsafe { windows::Win32::Graphics::Gdi::MonitorFromWindow(hwnd, windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONULL) == monitor }
}

/// Contour visible d'une fenêtre (sans les bordures invisibles de redimensionnement).
pub fn frame_bounds(hwnd: HWND) -> Option<windows::Win32::Foundation::RECT> {
    use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    let mut r = windows::Win32::Foundation::RECT::default();
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<windows::Win32::Foundation::RECT>() as u32).ok()? };
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

/// Coupe (ou rétablit) les animations de Windows pour cette fenêtre (réduction, restauration).
pub fn set_transitions(hwnd: HWND, enabled: bool) {
    use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
    let off = windows::core::BOOL::from(!enabled);
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as *const _, size_of::<windows::core::BOOL>() as u32);
    }
}

/// Place qu'occupera une fenêtre réduite une fois rouverte, à l'écran : (rectangle complet,
/// partie visible sans les bords invisibles de redimensionnement).
pub fn restored_frame(hwnd: HWND) -> Option<(windows::Win32::Foundation::RECT, windows::Win32::Foundation::RECT)> {
    use windows::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
    };
    unsafe {
        let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(hwnd, &mut wp).ok()?;
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        // Fenêtre réduite : Windows prend l'écran de sa place d'avant.
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).ok().ok()?;
        let dpi = GetDpiForWindow(hwnd);
        let b = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        let w = mi.rcWork;
        if wp.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0 {
            return Some((RECT { left: w.left - b, top: w.top - b, right: w.right + b, bottom: w.bottom + b }, w));
        }
        // rcNormalPosition est relatif à la zone de travail.
        let (n, dx, dy) = (wp.rcNormalPosition, w.left - mi.rcMonitor.left, w.top - mi.rcMonitor.top);
        let full = RECT { left: n.left + dx, top: n.top + dy, right: n.right + dx, bottom: n.bottom + dy };
        // shortcut: bords invisibles estimés (1 px près) ; une appli sans bords standards en garde un liseré.
        let e = (b - 1).max(0);
        Some((full, RECT { left: full.left + e, top: full.top, right: full.right - e, bottom: full.bottom - e }))
    }
}

pub fn minimize(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
}

/// Demande poliment la fermeture (comme le bouton ×) : l'application peut proposer d'enregistrer.
pub fn close(hwnd: HWND) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// Icône déclarée par la fenêtre (avec délai maximal : une application figée ne bloque pas le dock).
pub fn window_icon(hwnd: HWND) -> Option<HICON> {
    unsafe {
        let mut out = 0usize;
        for kind in [ICON_BIG, ICON_SMALL2] {
            let r = SendMessageTimeoutW(hwnd, WM_GETICON, WPARAM(kind as usize), LPARAM(0), SMTO_ABORTIFHUNG, 100, Some(&mut out));
            if r.0 != 0 && out != 0 {
                return Some(HICON(out as _));
            }
        }
        let c = GetClassLongPtrW(hwnd, GCLP_HICON);
        (c != 0).then(|| HICON(c as _))
    }
}
