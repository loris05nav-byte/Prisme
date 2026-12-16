//! État global du dock, fenêtre hôte (messages système) et actions.
//!
//! Tout se passe sur un seul thread d'interface, piloté par les événements Windows :
//! aucune boucle de sondage, aucun thread qui tourne à vide.

use crate::dock::{Dock, Drag, Look, MediaPart, TIMER_ANIM, TIMER_HIDE};
use crate::items::{self, Kind};
use prisme_core::{Config, Edge, FloatWhen, PinnedApp, TaskbarMode, Visibility, store::Store};
use prisme_render::{Gpu, IconCache};
use prisme_win::media::{Command as MediaCmd, Media};
use prisme_win::quick::{Command, Net, Quick, Status};
use prisme_win::{appbar, autostart, fullscreen, monitors, paths, process, shell, taskbar, update, windows_list};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
        Controls::WM_MOUSELEAVE,
        Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP},
        WindowsAndMessaging::*,
    },
};
use windows::core::{PCWSTR, w};

pub const HOST_CLASS: &str = "Prisme.DockHost";
pub const WM_APP_RELOAD: u32 = WM_APP + 1;
pub const WM_APP_APPBAR: u32 = WM_APP + 2;
pub const WM_APP_TASKBAR_RESTORED: u32 = WM_APP + 3;
pub const WM_APP_QUIT: u32 = WM_APP + 4;
/// Le média en cours a changé (thread du lecteur de musique).
pub const WM_APP_MEDIA: u32 = WM_APP + 5;
/// Réseau, batterie ou volume ont changé.
const WM_APP_STATUS: u32 = WM_APP + 6;
/// Win+A.
const WM_APP_WIN_A: u32 = WM_APP + 7;

const TIMER_REFRESH: usize = 10;
const TIMER_CLOCK: usize = 11;
const TIMER_RELOAD: usize = 12;
/// Surveille l'agrandissement des fenêtres (aucun message Windows ne le signale, ~4 fois/s)
/// et la souris contre le bord pour le masquage automatique (~16 fois/s).
const TIMER_ZOOM: usize = 14;
const TIMER_DISPLAY: usize = 13;
const TIMER_UPDATE: usize = 15;
/// Survol prolongé d'une icône avant l'aperçu des fenêtres.
const TIMER_PREVIEW: usize = 16;
/// Halo du lecteur au rythme du son (~30 images/s pendant la lecture).
const TIMER_BEAT: usize = 17;
/// Suite de l'effet aspirateur d'une fenêtre réduite par son propre bouton « – ».
const TIMER_SUCK: usize = 18;
/// Remplace le panneau rapide de Windows par celui du thème.
const TIMER_SWAP: usize = 19;
const WINDOWS_PANEL: &str = "ControlCenterWindow";
const PREVIEW_DELAY: u32 = 550;
/// Survol pendant un glisser-déposer avant d'amener l'appli au premier plan (comme Windows).
const DROP_DELAY: f32 = 0.55;

const CMD_OPEN: usize = 1;
const CMD_PIN: usize = 2;
const CMD_UNPIN: usize = 3;
const CMD_REVEAL: usize = 4;
const CMD_CLOSE: usize = 5;
const CMD_SETTINGS: usize = 50;
const CMD_TASKMGR: usize = 51;
const CMD_RESTORE_TASKBAR: usize = 52;
const CMD_QUIT: usize = 53;
const CMD_DATETIME: usize = 54;
const CMD_NOTIFS: usize = 55;
const CMD_WINDOW: usize = 100;

pub struct App {
    pub store: Store,
    pub config: Config,
    pub gpu: Option<Gpu>,
    pub icons: IconCache,
    pub windows: Vec<windows_list::WindowInfo>,
    pub foreground: isize,
    pub docks: Vec<Dock>,
    pub host: HWND,
    pub own_pid: u32,
    pub on_battery: bool,
    pub win11: bool,
    shell_msg: u32,
    taskbar_created_msg: u32,
    resolved: HashMap<String, String>,
    /// Fenêtres déjà vues (`None` avant la première liste).
    seen_windows: Option<HashSet<isize>>,
    sucking: Option<crate::genie::Suck>,
    /// Dernière fenêtre aspirée depuis un clic sur le dock : Windows en reparle ensuite.
    dock_sucked: Option<(isize, std::time::Instant)>,
    /// Nouvelles fenêtres à agrandir une fois l'appli démarrée : (fenêtre, apparue à).
    pending_max: Vec<(isize, std::time::Instant)>,
    /// Molette fine (pavé tactile) cumulée jusqu'à un cran.
    wheel_acc: i32,
    beat_on: bool,
    zoom_ticks: u32,
    guardian: Option<std::process::Child>,
    media: Media,
    /// Wi-Fi, Bluetooth, batterie… (thread à part).
    quick: Quick,
    /// Interception de Win+A, si le réglage est actif.
    win_a: Option<prisme_win::hotkey::WinA>,
    /// Prisme vient d'ouvrir lui-même la liste Wi-Fi, qui s'affiche dans le panneau de Windows.
    windows_panel: Option<std::time::Instant>,
    /// 0 : attend le relâchement de Win ; ensuite, essais depuis la fermeture demandée.
    swap_ticks: u32,
    /// Icône de l'appli qui joue un média (`None` : rien ne joue, pas de lecteur).
    media_icon: Option<String>,
    /// (dock, élément) dont l'aperçu est demandé ou affiché.
    preview_target: Option<(usize, usize)>,
    /// Glisser-déposer venu d'une autre appli au-dessus du dock : (dock, élément, depuis, fait).
    drop_hover: Option<(usize, Option<usize>, std::time::Instant, bool)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Accès à l'état global. Si l'état est déjà emprunté (message reçu pendant un traitement),
/// renvoie `None` : le message est alors traité par défaut, jamais de double emprunt.
pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Fichiers déposés sur un dock (cible de glisser-déposer OLE, coordonnées client).
pub fn dropped(hwnd: HWND, files: Vec<String>, x: i32, y: i32) {
    with(|app| {
        if let Some(i) = app.dock_of(hwnd) {
            app.handle_drop(i, files, x, y);
        }
    });
}

/// Action à exécuter une fois l'état relâché (menus modaux, boucles de messages imbriquées).
enum After {
    None,
    Menu { dock: usize, item: Option<usize>, at: POINT },
    /// Applis de la zone de notification (bouton ⌃).
    Tray { dock: usize, at: POINT },
    /// Réglages rapides du bouton ⚙.
    Quick { dock: usize, at: POINT },
    /// Panneau rapide (Wi-Fi, Bluetooth, volume…).
    Panel { dock: usize, at: POINT },
    /// Calendrier de l'horloge.
    Calendar { dock: usize, at: POINT },
}

fn instance() -> windows::Win32::Foundation::HINSTANCE {
    unsafe { GetModuleHandleW(None).map(|h| h.into()).unwrap_or_default() }
}

fn register_class(name: PCWSTR, proc_: WNDPROC, black: bool) {
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        // Fond noir : transparent sous le flou acrylique, au lieu d'une zone non peinte (blanche).
        style: if black { CS_HREDRAW | CS_VREDRAW } else { WNDCLASS_STYLES(0) },
        hbrBackground: if black { HBRUSH(unsafe { GetStockObject(BLACK_BRUSH) }.0) } else { HBRUSH::default() },
        lpfnWndProc: proc_,
        hInstance: instance(),
        lpszClassName: name,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) };
}

pub fn init(store: Store, config: Config, warning: Option<String>) -> windows::core::Result<()> {
    register_class(w!("Prisme.DockHost"), Some(host_proc), false);
    register_class(w!("Prisme.Dock"), Some(content_proc), false);
    register_class(w!("Prisme.Glass"), Some(backdrop_proc), true);
    let host = unsafe {
        CreateWindowExW(WS_EX_TOOLWINDOW, w!("Prisme.DockHost"), w!("Prisme"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance()), None)?
    };
    let shell_msg = unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) };
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    unsafe {
        let _ = RegisterShellHookWindow(host);
        // Réduction d'une fenêtre par son propre bouton « – » : événement d'accessibilité,
        // reçu ici même (hors des autres processus, rien n'y est injecté).
        let _ = windows::Win32::UI::Accessibility::SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZESTART,
            None,
            Some(on_minimize),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        // Filet pour Win+A (voir `on_foreground`).
        let _ = windows::Win32::UI::Accessibility::SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
    }
    if let Some(w) = warning {
        paths::log(&w);
    }
    let gpu = Gpu::new().map_err(|e| {
        paths::log(&format!("GPU indisponible : {e}"));
        e
    })?;
    let app = App {
        store,
        config,
        gpu: Some(gpu),
        icons: IconCache::new(96),
        windows: Vec::new(),
        foreground: 0,
        docks: Vec::new(),
        host,
        own_pid: std::process::id(),
        on_battery: process::on_battery(),
        win11: accent::is_win11(),
        shell_msg,
        taskbar_created_msg,
        resolved: HashMap::new(),
        seen_windows: None,
        sucking: None,
        dock_sucked: None,
        pending_max: Vec::new(),
        wheel_acc: 0,
        beat_on: false,
        zoom_ticks: 0,
        guardian: None,
        media: Media::start(host, WM_APP_MEDIA),
        quick: Quick::start(host, WM_APP_STATUS),
        win_a: None,
        windows_panel: None,
        swap_ticks: 0,
        media_icon: None,
        preview_target: None,
        drop_hover: None,
    };
    APP.with(|a| *a.borrow_mut() = Some(app));
    with(|app| {
        app.apply_system_settings();
        app.sync_win_a();
        app.refresh_windows();
        app.rebuild_docks();
        app.schedule_clock();
        unsafe { SetTimer(Some(app.host), TIMER_ZOOM, 60, None) };
        // Première recherche de mise à jour une minute après le démarrage.
        unsafe { SetTimer(Some(app.host), TIMER_UPDATE, 60_000, None) };
    });
    Ok(())
}

mod accent {
    pub fn is_win11() -> bool {
        prisme_win::accent::windows_build() >= 22000
    }
}

impl App {
    fn look(&self, dock: &Dock) -> Look {
        dock.floated(Look::new(&self.config, &dock.eff, self.win11))
    }

    fn resolve(&mut self, path: &str) -> String {
        if let Some(r) = self.resolved.get(path) {
            return r.clone();
        }
        let expanded = shell::expand(path);
        let r = if expanded.to_lowercase().ends_with(".lnk") { shell::resolve_shortcut(&expanded).unwrap_or(expanded) } else { expanded };
        self.resolved.insert(path.to_string(), r.clone());
        r
    }

    /// Réglages qui touchent Windows : barre des tâches, démarrage automatique, gardien.
    fn apply_system_settings(&mut self) {
        let mode = self.config.general.taskbar_mode;
        if mode != TaskbarMode::Keep {
            self.ensure_guardian();
        }
        taskbar::apply(mode);
        if let Ok(exe) = std::env::current_exe() {
            if autostart::is_enabled() != self.config.general.autostart {
                if let Err(e) = autostart::set(self.config.general.autostart, &exe) {
                    paths::log(&format!("démarrage automatique : {e}"));
                }
            }
        }
    }

    fn ensure_guardian(&mut self) {
        if let Some(child) = self.guardian.as_mut() {
            if matches!(child.try_wait(), Ok(None)) {
                return;
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            match std::process::Command::new(exe).arg("--guardian").arg(self.own_pid.to_string()).spawn() {
                Ok(c) => self.guardian = Some(c),
                Err(e) => paths::log(&format!("gardien non lancé : {e}")),
            }
        }
    }

    /// Ajoute au dock les applications épinglées à la barre Windows (dossier « User Pinned »,
    /// aussi rempli par « Épingler à la barre des tâches » du menu Démarrer). Chaque raccourci
    /// n'est importé qu'une fois, et pas s'il lance une application déjà épinglée.
    fn import_windows_pins(&mut self) {
        if !self.config.dock.import_windows_pins {
            return;
        }
        let Ok(appdata) = std::env::var("APPDATA") else { return };
        let dir = std::path::Path::new(&appdata).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
        let Ok(entries) = std::fs::read_dir(&dir) else { return };
        let mut lnks: Vec<std::path::PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
            .filter(|p| !self.config.imported_pins.contains(&file_key(p)))
            .collect();
        if lnks.is_empty() {
            return;
        }
        lnks.sort();
        let pinned = self.config.pinned.clone();
        let mut existing: HashSet<String> = pinned.iter().map(|p| self.resolve(&p.path).to_lowercase()).collect();
        for lnk in lnks {
            self.config.imported_pins.push(file_key(&lnk));
            let path = lnk.to_string_lossy().into_owned();
            let target = self.resolve(&path).to_lowercase();
            // Raccourci sans programme cible (ex. « File Explorer », dossier spécial du shell) :
            // impossible de savoir s'il double un épinglé existant, on ne l'importe pas.
            if target.ends_with(".lnk") {
                continue;
            }
            if existing.insert(target) {
                let name = lnk.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                paths::log(&format!("épinglé importé de la barre Windows : {name}"));
                self.config.pinned.push(PinnedApp::new(&name, &path));
            }
        }
        self.save();
    }

    pub fn refresh_windows(&mut self) {
        self.import_windows_pins();
        self.windows = windows_list::list(self.own_pid);
        // Effet aspirateur : l'animation de réduction de Windows est coupée, Prisme joue la sienne.
        let quiet = self.config.dock.genie && self.docks.iter().any(|d| d.eff.animations);
        for w in &self.windows {
            windows_list::set_transitions(w.handle(), !quiet);
        }
        let fg = windows_list::foreground().0 as isize;
        let fg_changed = fg != self.foreground;
        self.foreground = fg;
        let config = self.config.clone();
        let windows = self.windows.clone();
        let media_icon = self.media_icon.clone();
        let media_now = self.media.get();
        let status = self.quick.get();
        let mut resolve = |p: &str| self.resolve(p);
        let items = items::build(&config, &windows, media_icon.as_deref(), &mut resolve);
        let mut changed = fg_changed;
        self.maximize_new_windows();
        self.update_floating();
        for d in &mut self.docks {
            d.media = media_now.clone();
            d.status = status.clone();
            if d.items != items {
                d.items = items.clone();
                changed = true;
            }
            // L'élément survolé peut avoir changé d'indice : on recalcule au prochain mouvement.
            d.hover = d.hover.filter(|&i| i < d.items.len());
        }
        if let Some(gpu) = self.gpu.as_ref() {
            for d in &self.docks {
                d.ensure_icons(gpu, &mut self.icons);
            }
        }
        // Rien de visible n'a changé (ex. titre d'onglet) : aucune image à produire.
        if changed {
            self.redraw_all();
        }
    }

    /// Agrandit les fenêtres apparues depuis le dernier passage (pas celles déjà ouvertes
    /// au lancement de Prisme : on ne réarrange pas le bureau de l'utilisateur).
    fn maximize_new_windows(&mut self) {
        let now: HashSet<isize> = self.windows.iter().map(|w| w.hwnd).collect();
        if let Some(seen) = &self.seen_windows {
            if self.config.dock.maximize_apps {
                let t = std::time::Instant::now();
                for w in self.windows.iter().filter(|w| !seen.contains(&w.hwnd) && !w.minimized) {
                    self.pending_max.push((w.hwnd, t));
                }
            }
        }
        self.seen_windows = Some(now);
    }

    /// Agrandit les nouvelles fenêtres seulement une fois l'appli lancée : après un court délai
    /// (écrans de démarrage, placement restauré par l'appli) et quand la fenêtre est au premier
    /// plan, pour ne jamais passer devant une boîte de dialogue de l'appli au démarrage.
    fn maximize_pending(&mut self) {
        if self.pending_max.is_empty() {
            return;
        }
        if !self.config.dock.maximize_apps {
            self.pending_max.clear();
            return;
        }
        let fg = windows_list::foreground().0 as isize;
        self.pending_max.retain(|&(h, t)| {
            let age = t.elapsed().as_secs_f32();
            if age < 0.8 {
                return true;
            }
            if age > 10.0 {
                return false;
            }
            if h != fg {
                return true;
            }
            windows_list::maximize_if_resizable(HWND(h as *mut _));
            false
        });
    }

    /// Barre flottante ou collée au bord, selon les fenêtres de chaque écran. Appelé à chaque
    /// changement de fenêtres et régulièrement (Windows ne signale pas l'agrandissement).
    fn update_floating(&mut self) {
        let d = &self.config.dock;
        let when = d.float_when;
        let autohide = d.float_autohide && !d.reserves() && when == FloatWhen::AppOpen;
        // Bureau au premier plan (Win + D cache les fenêtres sans les réduire) : on fait comme
        // si aucune application n'était ouverte.
        let desktop = windows_list::is_desktop(windows_list::foreground());
        for dock in &mut self.docks {
            let mon = dock.monitor.hmonitor();
            let mut here = self.windows.iter().filter(|w| windows_list::on_monitor(w.handle(), mon) && !windows_list::is_minimized(w.handle()));
            let float = match when {
                FloatWhen::Never => false,
                FloatWhen::AppOpen => !desktop && here.next().is_some(),
                FloatWhen::NotMaximized => desktop || !here.any(|w| windows_list::is_maximized(w.handle())),
            };
            dock.set_floating(float, autohide);
        }
    }

    pub fn rebuild_docks(&mut self) {
        // Les indices de dock et d'icône changent : l'aperçu et le glisser en cours ne valent plus.
        crate::preview::hide();
        self.preview_target = None;
        self.drop_hover = None;
        for mut d in self.docks.drain(..) {
            d.destroy();
        }
        self.icons.clear();
        let config = self.config.clone();
        for m in monitors::all() {
            let eff = config.effective(&m.device, self.on_battery);
            if !eff.enabled {
                continue;
            }
            let (content, backdrop) = unsafe {
                let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
                let backdrop = CreateWindowExW(ex, w!("Prisme.Glass"), w!("Prisme Glass"), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance()), None);
                let content = CreateWindowExW(ex | WS_EX_NOREDIRECTIONBITMAP | WS_EX_ACCEPTFILES, w!("Prisme.Dock"), w!("Prisme Dock"), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance()), None);
                match (content, backdrop) {
                    (Ok(c), Ok(b)) => (c, b),
                    _ => {
                        paths::log("création des fenêtres du dock impossible");
                        continue;
                    }
                }
            };
            unsafe { DragAcceptFiles(content, true) };
            crate::drop::register(content);
            let mut dock = Dock::new(m, eff, content, backdrop);
            let look = Look::new(&config, &dock.eff, self.win11);
            dock.init_visibility(&look);
            dock.apply_backdrop(&config);
            if config.dock.reserves() || config.dock.hide_on_fullscreen {
                dock.appbar = appbar::register(content, WM_APP_APPBAR);
            }
            dock.refresh_area();
            self.docks.push(dock);
        }
        self.update_reservations();
        self.refresh_windows();
    }

    fn update_reservations(&mut self) {
        let config = self.config.clone();
        for d in &mut self.docks {
            let look = Look::new(&config, &d.eff, self.win11);
            let want = config.dock.reserves() && config.dock.visibility == Visibility::Always && d.appbar;
            if want {
                let t = d.reserve_thickness(&look);
                appbar::reserve(d.content, d.edge(), d.monitor.rect, t);
                d.reserved = t;
            } else if d.reserved > 0 {
                appbar::reserve(d.content, d.edge(), d.monitor.rect, 0);
                d.reserved = 0;
            }
            d.refresh_area();
        }
    }

    pub fn redraw_all(&mut self) {
        for i in 0..self.docks.len() {
            self.redraw(i);
        }
    }

    pub fn redraw(&mut self, i: usize) {
        let Some(gpu) = self.gpu.as_ref() else { return };
        let look = self.look(&self.docks[i]);
        let fg = self.foreground;
        if let Err(e) = self.docks[i].draw(gpu, &mut self.icons, &look, fg) {
            paths::log(&format!("rendu interrompu ({e}), recréation des ressources GPU"));
            self.recover_gpu();
        }
    }

    /// Perte du périphérique GPU (mise à jour de pilote, veille) : tout est recréé.
    fn recover_gpu(&mut self) {
        for d in &mut self.docks {
            d.drop_surface();
            d.reset_fonts();
        }
        self.icons.clear();
        self.gpu = None;
        match Gpu::new() {
            Ok(g) => {
                self.gpu = Some(g);
                for d in &self.docks {
                    d.ensure_icons(self.gpu.as_ref().unwrap(), &mut self.icons);
                }
            }
            Err(e) => paths::log(&format!("GPU toujours indisponible : {e}")),
        }
    }

    fn schedule_clock(&mut self) {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let ms = if self.config.dock.clock_seconds { 1000 - t.wMilliseconds as u32 } else { (60 - t.wSecond as u32) * 1000 - t.wMilliseconds as u32 };
        unsafe {
            SetTimer(Some(self.host), TIMER_CLOCK, ms.max(50) + 20, None);
        }
    }

    pub fn reload(&mut self) {
        let loaded = self.store.load();
        if let Some(w) = loaded.warning {
            paths::log(&w);
        }
        if loaded.config == self.config {
            return;
        }
        let old = std::mem::replace(&mut self.config, loaded.config);
        self.resolved.clear();
        if old.general != self.config.general {
            self.apply_system_settings();
        }
        self.sync_win_a();
        self.rebuild_docks();
        self.schedule_clock();
        self.beat_on = false; // docks neufs : le minuteur est relancé si besoin
        self.sync_beat();
    }

    /// Barre de l'écran où se trouve la souris, et l'extrémité d'où le panneau s'ouvre.
    fn panel_anchor(&self) -> Option<(usize, POINT)> {
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let on = |d: &Dock| {
            let m = d.monitor.rect;
            pt.x >= m.left && pt.x < m.right && pt.y >= m.top && pt.y < m.bottom
        };
        let i = self.docks.iter().position(on).unwrap_or(0);
        let d = self.docks.get(i)?;
        let (m, t) = (d.monitor.rect, (64.0 * d.scale()) as i32);
        Some((i, match d.edge() {
            Edge::Bottom => POINT { x: m.right, y: m.bottom - t },
            Edge::Top => POINT { x: m.right, y: m.top + t },
            Edge::Left => POINT { x: m.left + t, y: m.bottom },
            Edge::Right => POINT { x: m.right - t, y: m.bottom },
        }))
    }

    /// Referme le panneau de Windows, attend qu'il ait rendu le focus, puis ouvre celui du thème.
    fn swap_panel(&mut self) {
        let stop = || unsafe {
            let _ = KillTimer(Some(self.host), TIMER_SWAP);
        };
        let gone = windows_list::class_name(unsafe { GetForegroundWindow() }) != WINDOWS_PANEL;
        if self.swap_ticks == 0 {
            let win = [0x5B, 0x5C].iter().any(|&k| unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(k) } < 0);
            if gone {
                stop();
            } else if !win && !crate::menu::is_open() {
                shell::send_keys(&[0x1B]);
                self.swap_ticks = 1;
            }
            return;
        }
        self.swap_ticks += 1;
        if gone || self.swap_ticks > 40 {
            stop();
            if gone && !crate::menu::is_open() {
                unsafe {
                    let _ = PostMessageW(Some(self.host), WM_APP_WIN_A, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    /// Pose ou retire l'interception de Win+A selon le réglage.
    fn sync_win_a(&mut self) {
        if !self.config.dock.quick_panel {
            self.win_a = None;
        } else if self.win_a.is_none() {
            self.win_a = prisme_win::hotkey::WinA::start(self.host, WM_APP_WIN_A);
            if self.win_a.is_none() {
                paths::log("Win+A : interception refusée par Windows, son panneau reste utilisé");
            }
        }
    }

    /// Lance ou arrête le minuteur du halo : seulement pendant la lecture, si l'option est active.
    fn sync_beat(&mut self) {
        let on = self.config.dock.audio_glow && self.config.dock.media_player && self.media.get().is_some_and(|m| m.playing);
        if on == self.beat_on {
            return;
        }
        self.beat_on = on;
        unsafe {
            if on {
                SetTimer(Some(self.host), TIMER_BEAT, 33, None);
            } else {
                let _ = KillTimer(Some(self.host), TIMER_BEAT);
            }
        }
        if !on {
            for d in &mut self.docks {
                d.beat = 0.0;
            }
            self.redraw_all();
        }
    }

    fn on_beat(&mut self) {
        let peak = prisme_win::volume::peak().unwrap_or(0.0);
        for i in 0..self.docks.len() {
            let d = &mut self.docks[i];
            if d.fullscreen || d.is_hidden() || !d.items.iter().any(|it| it.kind == Kind::Media) {
                continue;
            }
            if d.sample_beat(peak) {
                self.redraw(i);
            }
        }
    }

    fn save(&mut self) {
        if let Err(e) = self.store.save(&self.config) {
            paths::log(&format!("enregistrement impossible : {e}"));
        }
    }

    /// Icône d'appli survolée (avec au moins une fenêtre) : aperçu après un survol prolongé,
    /// tout de suite si un aperçu est déjà affiché (passage d'une icône à l'autre).
    fn preview_hover(&mut self, di: usize) {
        let d = &self.docks[di];
        let target = d
            .hover
            .filter(|&x| d.drag.is_none() && !d.menu_open && d.items.get(x).is_some_and(|it| it.kind == Kind::App && !it.windows.is_empty()))
            .map(|x| (di, x));
        if target.is_none() && self.preview_target.is_some_and(|(pd, _)| pd != di) {
            return;
        }
        if target == self.preview_target {
            return;
        }
        self.preview_target = target;
        unsafe {
            let _ = KillTimer(Some(self.host), TIMER_PREVIEW);
        }
        match target {
            Some(_) if crate::preview::visible() => self.show_preview(),
            Some(_) => unsafe {
                SetTimer(Some(self.host), TIMER_PREVIEW, PREVIEW_DELAY, None);
            },
            None => {
                crate::preview::release();
                for d in &mut self.docks {
                    d.preview_on = false;
                }
            }
        }
    }

    /// Glisser-déposer venu d'ailleurs (fichier, image, lien…) : pendant le glisser, Windows ne
    /// donne pas la souris au dock, on suit donc le curseur. Après un court survol d'une icône,
    /// l'appli passe au premier plan pour y déposer ; plusieurs fenêtres : l'aperçu s'ouvre.
    fn poll_drop(&mut self, pt: POINT) {
        // Vrai glisser-déposer de Windows (fichier, image, lien…) au-dessus du dock : pas un simple
        // bouton tenu (fenêtre déplacée par son titre, sélection de texte).
        let external = crate::drop::active() && self.docks.iter().all(|d| d.press.is_none() && d.drag.is_none() && !d.menu_open);
        let over = if external {
            self.docks.iter().position(|d| {
                let w = d.zone();
                pt.x >= w.left && pt.x < w.right && pt.y >= w.top && pt.y < w.bottom && !d.is_hidden()
            })
        } else {
            None
        };
        let Some(di) = over else {
            // Fin du glisser ou sortie du dock : le survol simulé s'efface.
            if let Some((di, ..)) = self.drop_hover.take() {
                if di < self.docks.len() {
                    let look = self.look(&self.docks[di]);
                    let d = &mut self.docks[di];
                    d.hover = None;
                    d.set_cursor(None, &look);
                    self.redraw(di);
                    self.preview_hover(di);
                }
            }
            return;
        };
        let look = self.look(&self.docks[di]);
        let d = &mut self.docks[di];
        let mut c = pt;
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(d.content, &mut c);
        }
        let (u, v) = d.client_to_dock(c.x, c.y);
        let (idx, inside) = d.hit(&look, u, v);
        let idx = idx.filter(|_| inside);
        d.hover = idx;
        d.set_cursor(Some((u, v)), &look);
        let target = idx.filter(|&x| d.items.get(x).is_some_and(|it| it.kind == Kind::App && !it.windows.is_empty()));
        self.redraw(di);
        let now = std::time::Instant::now();
        match self.drop_hover {
            Some((pd, pi, since, done)) if pd == di && pi == target => {
                if !done && target.is_some() && since.elapsed().as_secs_f32() >= DROP_DELAY {
                    self.drop_hover = Some((di, target, since, true));
                    let Some(x) = target else { return };
                    let wins = self.docks[di].items[x].windows.clone();
                    if wins.len() == 1 {
                        windows_list::activate(wins[0].handle());
                    } else {
                        // Plusieurs fenêtres : l'aperçu s'ouvre, on choisit en y restant.
                        self.preview_target = Some((di, x));
                        self.show_preview();
                    }
                }
            }
            _ => {
                self.drop_hover = Some((di, target, now, false));
                if target.is_none() {
                    crate::preview::release();
                }
            }
        }
    }

    /// Molette sur la barre : volume de l'appareil, par pas de 2 % par cran.
    fn wheel(&mut self, di: usize, delta: i32) {
        if !self.config.dock.wheel_volume || delta == 0 {
            return;
        }
        if self.wheel_acc.signum() == -delta.signum() {
            self.wheel_acc = 0;
        }
        self.wheel_acc += delta;
        let notches = self.wheel_acc / 120;
        if notches == 0 {
            return;
        }
        self.wheel_acc -= notches * 120;
        let delta = notches as f32 * 0.02;
        let Some(d) = self.docks.get(di) else { return };
        // Sur l'icône d'une appli qui joue du son : le volume de cette appli seulement.
        let app = d.hover.and_then(|h| d.items.get(h)).filter(|it| self.config.dock.app_volume && it.kind == Kind::App && !it.windows.is_empty());
        let per_app = app.and_then(|it| {
            let mut exes: Vec<String> = it.windows.iter().map(|w| w.exe.clone()).collect();
            if it.launch.to_lowercase().ends_with(".exe") {
                exes.push(it.launch.clone());
            }
            exes.dedup();
            prisme_win::volume::app_step(&exes, delta).map(|v| (v, it.icon_key()))
        });
        let (level, muted, icon) = match per_app {
            Some(((level, muted), key)) => {
                let px = d.icon_px();
                (level, muted, key.and_then(|k| self.icons.get(&format!("{k}@{px}"))))
            }
            None => {
                let Some((level, muted)) = prisme_win::volume::step(delta) else { return };
                self.quick.send(Command::Refresh);
                (level, muted, None)
            }
        };
        let Some(gpu) = self.gpu.clone() else { return };
        let Some(d) = self.docks.get(di) else { return };
        let look = d.tinted(&self.look(d));
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let z = d.zone();
        let (x, y) = (pt.x as f32, pt.y as f32);
        let anchor = match d.edge() {
            Edge::Bottom => (x, z.top as f32),
            Edge::Top => (x, z.bottom as f32),
            Edge::Left => (z.right as f32, y),
            Edge::Right => (z.left as f32, y),
        };
        crate::preview::hide();
        let spec = crate::osd::Spec {
            icon,
            level,
            muted,
            anchor,
            monitor: d.monitor.rect,
            scale: d.scale(),
            edge: d.edge(),
            accent: look.glass.accent,
            tint: look.glass.tint,
            text: look.text,
            light: look.light,
            win11: look.win11,
            intensity: look.glass.intensity,
            speed: look.speed,
        };
        crate::osd::show(&gpu, spec);
    }

    fn show_preview(&mut self) {
        let Some((di, x)) = self.preview_target else { return };
        let Some(gpu) = self.gpu.clone() else { return };
        let Some(d) = self.docks.get(di) else { return };
        if d.hover != Some(x) || d.drag.is_some() || d.menu_open {
            return;
        }
        let Some(it) = d.items.get(x).filter(|it| it.kind == Kind::App && !it.windows.is_empty()).cloned() else { return };
        let Some((_, ax, ay)) = d.anchor.get().filter(|a| a.0 == x) else { return };
        let look = d.tinted(&self.look(d));
        let px = d.icon_px();
        let icon = it.icon_key().and_then(|k| self.icons.get(&format!("{k}@{px}")));
        let d = &self.docks[di];
        let spec = crate::preview::Spec {
            key: (di, x),
            windows: it.windows.iter().map(|w| crate::preview::Win { hwnd: w.hwnd, title: w.title.clone(), minimized: w.minimized }).collect(),
            icon,
            anchor: (ax, ay),
            monitor: d.monitor.rect,
            scale: d.scale(),
            edge: d.edge(),
            accent: look.glass.accent,
            tint: look.glass.tint,
            text: look.text,
            light: look.light,
            win11: look.win11,
            intensity: look.glass.intensity,
            speed: look.speed,
        };
        crate::preview::show(&gpu, spec);
        self.docks[di].preview_on = true;
        self.redraw(di);
    }

    fn dock_of(&self, hwnd: HWND) -> Option<usize> {
        self.docks.iter().position(|d| d.content == hwnd)
    }

    // ------------------------------------------------------------------ actions

    /// Le média en cours a changé : nouveau lecteur, nouvelle appli ou simple mise à jour.
    fn on_media(&mut self) {
        self.sync_beat();
        let info = self.media.get();
        let icon = info.as_ref().map(|m| match self.source_window(&m.source) {
            Some(w) => w.exe.clone(),
            None => format!("shell:AppsFolder\\{}", m.source),
        });
        if icon != self.media_icon {
            self.media_icon = icon;
            self.refresh_windows();
            self.redraw_all();
            return;
        }
        for i in 0..self.docks.len() {
            self.docks[i].media = info.clone();
            if self.config.dock.media_tint > 0.0 || self.docks[i].items.iter().any(|it| it.kind == Kind::Media) {
                self.redraw(i);
            }
        }
    }

    /// Fenêtre de l'appli source d'un média : « Spotify.exe » ou « Chrome » désignent l'exécutable.
    fn source_window(&self, source: &str) -> Option<&windows_list::WindowInfo> {
        let s = source.to_lowercase();
        let stem = s.trim_end_matches(".exe");
        self.windows.iter().find(|w| {
            let f = w.exe.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
            !f.is_empty() && (f == s || f.trim_end_matches(".exe") == stem)
        })
    }

    fn activate_item(&mut self, di: usize, idx: usize, middle: bool, u: f32) {
        let Some(it) = self.docks[di].items.get(idx).cloned() else { return };
        match it.kind {
            Kind::Media => {
                let look = self.look(&self.docks[di]);
                match self.docks[di].media_part(&look, idx, u) {
                    Some(MediaPart::Prev) => self.media.send(MediaCmd::Previous),
                    Some(MediaPart::Next) => self.media.send(MediaCmd::Next),
                    Some(MediaPart::Cover) => self.media.send(MediaCmd::TogglePlay),
                    Some(MediaPart::Repeat) => self.media.send(MediaCmd::ToggleRepeat),
                    Some(MediaPart::Title) => {
                        let w = self.docks[di].media.as_ref().and_then(|m| self.source_window(&m.source)).map(|w| w.handle());
                        if let Some(h) = w {
                            windows_list::activate(h);
                        }
                    }
                    None => {}
                }
            }
            Kind::Start => shell::open_start_menu(),
            Kind::Settings => open_settings(&self.store),
            Kind::Clock => {
                // Windows 11 : Win+N (notifications + calendrier) ; Windows 10 : Win+Alt+D.
                if self.win11 { shell::send_keys(&[0x5B, b'N' as u16]) } else { shell::send_keys(&[0x5B, 0x12, b'D' as u16]) }
            }
            Kind::Separator | Kind::Spacer | Kind::Tray | Kind::Status => {}
            Kind::App => {
                if middle || it.windows.is_empty() {
                    if !it.launch.is_empty() {
                        match shell::open(&it.launch, &it.args) {
                            Ok(()) => self.docks[di].bounce(idx),
                            Err(e) => paths::log(&e),
                        }
                    }
                    return;
                }
                // Fenêtre active lue au moment du clic : la valeur suivie par les messages de Windows
                // peut être en retard (une appli réactivée hors du dock), et le clic réduirait alors
                // l'appli au lieu de l'afficher.
                let fg = windows_list::foreground().0 as isize;
                self.foreground = fg;
                // Une fenêtre réduite peut rester « au premier plan » : elle n'est pas affichée,
                // le clic doit la rouvrir et non la réduire encore.
                let pos = it.windows.iter().position(|w| w.hwnd == fg && !windows_list::is_minimized(w.handle()));
                match (it.windows.len(), pos) {
                    (1, Some(_)) => {
                        let h = it.windows[0].handle();
                        if !self.genie(di, idx, h, false) {
                            windows_list::minimize(h);
                        }
                    }
                    (n, p) => {
                        let h = it.windows[p.map_or(0, |p| (p + 1) % n)].handle();
                        if !self.genie(di, idx, h, true) {
                            windows_list::activate(h);
                        }
                    }
                }
            }
        }
    }

    /// Effet d'apparition d'une nouvelle fenêtre d'appli (pas de celles ouvertes avant Prisme).
    fn appear(&mut self, hwnd: HWND) {
        let new = self.seen_windows.as_ref().is_some_and(|s| !s.contains(&(hwnd.0 as isize)));
        if !self.config.dock.appear || !new || !windows_list::is_taskbar_window(hwnd) || windows_list::is_minimized(hwnd) {
            return;
        }
        let Some(gpu) = self.gpu.as_ref() else { return };
        let Some(d) = self.docks.iter().find(|d| d.eff.animations && windows_list::on_monitor(hwnd, d.monitor.hmonitor())) else { return };
        let look = d.tinted(&self.look(d));
        let spec = crate::genie::Spec {
            icon: prisme_render::RectF::default(),
            edge: d.edge(),
            monitor: d.monitor.rect,
            speed: look.speed,
            accent: look.glass.accent,
            below: d.backdrop,
        };
        crate::genie::appear(gpu, hwnd, &spec);
    }

    /// Effet aspirateur : `false` si l'option est coupée ou impossible (l'appelant fait sans).
    fn genie(&mut self, di: usize, idx: usize, hwnd: HWND, restore: bool) -> bool {
        if !self.config.dock.genie || !self.docks[di].eff.animations {
            return false;
        }
        // L'aperçu des fenêtres masquerait la fenêtre qui file dans l'icône.
        crate::preview::hide_now();
        self.preview_target = None;
        self.docks[di].preview_on = false;
        let (Some(spec), Some(gpu)) = (self.genie_spec(di, idx), self.gpu.as_ref()) else { return false };
        if restore {
            return crate::genie::restore(gpu, hwnd, &spec);
        }
        self.dock_sucked = Some((hwnd.0 as isize, std::time::Instant::now()));
        crate::genie::minimize(gpu, hwnd, spec)
    }

    fn genie_spec(&self, di: usize, idx: usize) -> Option<crate::genie::Spec> {
        let d = &self.docks[di];
        let mut icon = d.icon_boxes.borrow().iter().find(|b| b.0 == idx)?.1;
        // Barre cachée sous le bord : on vise l'endroit où l'icône apparaîtra.
        let m = d.monitor.rect;
        icon.x = icon.x.clamp(m.left as f32, (m.right as f32 - icon.w).max(m.left as f32));
        icon.y = icon.y.clamp(m.top as f32, (m.bottom as f32 - icon.h).max(m.top as f32));
        let look = d.tinted(&self.look(d));
        Some(crate::genie::Spec { icon, edge: d.edge(), monitor: m, speed: look.speed, accent: look.glass.accent, below: d.backdrop })
    }

    /// Une appli s'est réduite d'elle-même (bouton « – », Win+↓) : Windows le signale juste
    /// après. Ses animations étant coupées, elle a disparu d'un coup : on la remet
    /// à sa place à partir de l'image que Windows en garde, puis on l'aspire.
    fn minimizing(&mut self, host: HWND, hwnd: HWND) {
        let ours = self.dock_sucked.take().filter(|(h, t)| *h == hwnd.0 as isize && t.elapsed().as_secs_f32() < 2.0).is_some();
        if ours || self.sucking.is_some() || !self.config.dock.genie || !unsafe { IsIconic(hwnd) }.as_bool() {
            return;
        }
        let found = self.docks.iter().enumerate().find_map(|(di, d)| {
            let idx = d.items.iter().position(|it| it.kind == Kind::App && it.windows.iter().any(|w| w.hwnd == hwnd.0 as isize))?;
            d.eff.animations.then_some((di, idx))
        });
        let Some(spec) = found.and_then(|(di, idx)| self.genie_spec(di, idx)) else { return };
        crate::preview::hide_now();
        self.preview_target = None;
        let (Some(gpu), Some((full, vis))) = (self.gpu.as_ref(), windows_list::restored_frame(hwnd)) else { return };
        self.sucking = crate::genie::grab_minimized(gpu, hwnd, spec, full, vis);
        if self.sucking.is_some() {
            unsafe { SetTimer(Some(host), TIMER_SUCK, 1, None) };
        }
    }

    fn run_command(&mut self, di: usize, item: Option<usize>, cmd: usize) {
        let it = item.and_then(|i| self.docks.get(di)?.items.get(i).cloned());
        match cmd {
            CMD_OPEN => {
                if let Some(it) = it {
                    if shell::open(&it.launch, &it.args).is_ok() {
                        if let Some(i) = item {
                            self.docks[di].bounce(i);
                        }
                    }
                }
            }
            CMD_PIN => {
                if let Some(it) = it.filter(|i| !i.launch.is_empty()) {
                    let name = std::path::Path::new(&it.launch).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    let name = if name.is_empty() { it.name.clone() } else { pretty_name(&name) };
                    self.config.pinned.push(PinnedApp::new(&name, &it.launch));
                    self.save();
                    self.refresh_windows();
                }
            }
            CMD_UNPIN => {
                if let Some(p) = it.and_then(|i| i.pin) {
                    if p < self.config.pinned.len() {
                        self.config.pinned.remove(p);
                        self.save();
                        self.refresh_windows();
                    }
                }
            }
            CMD_REVEAL => {
                if let Some(it) = it {
                    let _ = shell::reveal(&it.launch);
                }
            }
            CMD_CLOSE => {
                if let Some(it) = it {
                    for w in &it.windows {
                        windows_list::close(w.handle());
                    }
                }
            }
            CMD_SETTINGS => open_settings(&self.store),
            S_WIFI_LIST => {
                self.windows_panel = Some(std::time::Instant::now());
                let _ = shell::open(if self.win11 { "ms-availablenetworks:" } else { "ms-settings:network-wifi" }, "");
            }
            S_BLUETOOTH_LIST => {
                let _ = shell::open("ms-settings:bluetooth", "");
            }
            S_ACCESS => {
                let _ = shell::open("ms-settings:easeofaccess", "");
            }
            S_POWER => {
                let _ = shell::open("ms-settings:powersleep", "");
            }
            S_SETTINGS => {
                let _ = shell::open("ms-settings:", "");
            }
            S_OUTPUT => {
                let _ = shell::open("ms-settings:sound", "");
            }
            CMD_DATETIME => {
                let _ = shell::open("ms-settings:dateandtime", "");
            }
            CMD_NOTIFS => {
                // Windows 11 : Win+N ; Windows 10 : Win+A (centre de notifications).
                shell::send_keys(&[0x5B, if self.win11 { b'N' } else { b'A' } as u16]);
            }
            CMD_TASKMGR => {
                let _ = shell::open("taskmgr.exe", "");
            }
            CMD_RESTORE_TASKBAR => {
                taskbar::restore();
                self.config.general.taskbar_mode = TaskbarMode::Keep;
                self.save();
            }
            CMD_QUIT => unsafe {
                let _ = PostMessageW(Some(self.host), WM_APP_QUIT, WPARAM(0), LPARAM(0));
            },
            c if c >= CMD_WINDOW => {
                if let Some(w) = it.and_then(|i| i.windows.get(c - CMD_WINDOW).cloned()) {
                    windows_list::activate(w.handle());
                }
            }
            _ => {}
        }
    }

    fn handle_drop(&mut self, di: usize, files: Vec<String>, x: i32, y: i32) {
        let look = self.look(&self.docks[di]);
        let (u, v) = self.docks[di].client_to_dock(x, y);
        let (idx, _) = self.docks[di].hit(&look, u, v);
        let target = idx.and_then(|i| self.docks[di].items.get(i).cloned()).filter(|it| it.kind == Kind::App && !it.launch.is_empty());
        match target {
            // Fichiers déposés sur une application : ouverts avec elle.
            Some(it) => {
                if let Err(e) = shell::open_with(&it.launch, &files) {
                    paths::log(&e);
                }
            }
            // Ailleurs : les programmes et raccourcis sont épinglés, sans copie de fichier.
            None => {
                let mut changed = false;
                for f in files {
                    let lower = f.to_lowercase();
                    if lower.ends_with(".exe") || lower.ends_with(".lnk") || lower.ends_with(".url") {
                        let name = std::path::Path::new(&f).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        if !self.config.pinned.iter().any(|p| p.path.eq_ignore_ascii_case(&f)) {
                            self.config.pinned.push(PinnedApp::new(&pretty_name(&name), &f));
                            changed = true;
                        }
                    }
                }
                if changed {
                    self.save();
                    self.refresh_windows();
                }
            }
        }
    }

    fn check_fullscreen(&mut self) {
        if !self.config.dock.hide_on_fullscreen {
            return;
        }
        let pid = self.own_pid;
        for i in 0..self.docks.len() {
            let full = fullscreen::foreground_covers(self.docks[i].monitor.rect, pid);
            if full != self.docks[i].fullscreen {
                self.docks[i].fullscreen = full;
                self.docks[i].show(!full);
                if !full {
                    self.redraw(i);
                }
            }
        }
    }

    fn shutdown(&mut self) {
        for mut d in self.docks.drain(..) {
            d.destroy();
        }
        taskbar::restore();
        if let Some(mut g) = self.guardian.take() {
            let _ = g.kill();
        }
    }
}

fn pretty_name(stem: &str) -> String {
    let mut c = stem.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Ouvre l'application de paramètres si elle est installée à côté du dock ; sinon le fichier
/// de configuration dans le Bloc-notes (les modifications sont appliquées à l'enregistrement).
pub fn open_settings(store: &Store) {
    if let Some(exe) = paths::sibling_exe("prisme-settings.exe") {
        let _ = shell::open(&exe.to_string_lossy(), "");
        return;
    }
    let path = store.config_path();
    if !path.exists() {
        let _ = store.save(&Config::default());
    }
    let _ = shell::open("notepad.exe", &format!("\"{}\"", path.display()));
}

// ---------------------------------------------------------------------- procédures de fenêtre

fn loword(l: LPARAM) -> i32 {
    (l.0 & 0xFFFF) as i16 as i32
}
fn hiword(l: LPARAM) -> i32 {
    ((l.0 >> 16) & 0xFFFF) as i16 as i32
}

unsafe extern "system" fn backdrop_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

unsafe extern "system" fn content_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => with(|app| on_mouse_move(app, hwnd, loword(lp), hiword(lp))).map(|_| After::None),
        WM_MOUSEWHEEL => with(|app| {
            if let Some(i) = app.dock_of(hwnd) {
                app.wheel(i, ((wp.0 >> 16) & 0xFFFF) as u16 as i16 as i32);
            }
            After::None
        }),
        WM_MOUSELEAVE => with(|app| {
            if let Some(i) = app.dock_of(hwnd) {
                let look = app.look(&app.docks[i]);
                let d = &mut app.docks[i];
                d.tracking = false;
                if d.drag.is_none() {
                    d.hover = None;
                    d.set_cursor(None, &look);
                }
                app.preview_hover(i);
            }
            After::None
        }),
        WM_LBUTTONDOWN => with(|app| {
            if let Some(i) = app.dock_of(hwnd) {
                let look = app.look(&app.docks[i]);
                let (u, v) = app.docks[i].client_to_dock(loword(lp), hiword(lp));
                let (idx, _) = app.docks[i].hit(&look, u, v);
                app.docks[i].press = idx.map(|x| (x, u));
                app.docks[i].kick(); // l'icône s'enfonce
                unsafe { SetCapture(hwnd) };
            }
            After::None
        }),
        WM_LBUTTONUP => with(|app| {
            unsafe {
                let _ = ReleaseCapture();
            }
            let Some(i) = app.dock_of(hwnd) else { return After::None };
            let look = app.look(&app.docks[i]);
            let (u, v) = app.docks[i].client_to_dock(loword(lp), hiword(lp));
            if let Some(drag) = app.docks[i].drag.take() {
                let slot = app.docks[i].drop_slot(&look, u);
                if let Some(slot) = slot {
                    let pin = app.config.pinned.remove(drag.pin);
                    let at = if slot > drag.pin { slot - 1 } else { slot }.min(app.config.pinned.len());
                    app.config.pinned.insert(at, pin);
                    app.save();
                }
                app.docks[i].press = None;
                app.refresh_windows();
                let look = app.look(&app.docks[i]);
                app.docks[i].land(&look, drag.pin, slot, drag.u);
                return After::None;
            }
            let pressed = app.docks[i].press.take();
            app.docks[i].kick(); // et rebondit au relâchement
            let (idx, _) = app.docks[i].hit(&look, u, v);
            if let (Some((p, _)), Some(x)) = (pressed, idx) {
                if p == x {
                    let kind = app.docks[i].items.get(x).map(|it| it.kind);
                    let calendar = kind == Some(Kind::Clock) && app.config.dock.calendar;
                    if matches!(kind, Some(Kind::Settings | Kind::Tray | Kind::Status)) || calendar {
                        let mut at = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut at);
                        }
                        return match kind {
                            Some(Kind::Tray) => After::Tray { dock: i, at },
                            Some(Kind::Status) => After::Panel { dock: i, at },
                            Some(Kind::Clock) => After::Calendar { dock: i, at },
                            _ => After::Quick { dock: i, at },
                        };
                    }
                    app.activate_item(i, x, false, u);
                    app.redraw(i);
                }
            }
            After::None
        }),
        WM_MBUTTONUP => with(|app| {
            if let Some(i) = app.dock_of(hwnd) {
                let look = app.look(&app.docks[i]);
                let (u, v) = app.docks[i].client_to_dock(loword(lp), hiword(lp));
                if let (Some(x), _) = app.docks[i].hit(&look, u, v) {
                    app.activate_item(i, x, true, u);
                }
            }
            After::None
        }),
        WM_RBUTTONUP => with(|app| {
            let Some(i) = app.dock_of(hwnd) else { return After::None };
            let look = app.look(&app.docks[i]);
            let (u, v) = app.docks[i].client_to_dock(loword(lp), hiword(lp));
            let (idx, _) = app.docks[i].hit(&look, u, v);
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            After::Menu { dock: i, item: idx, at: pt }
        }),
        WM_TIMER => with(|app| {
            let Some(i) = app.dock_of(hwnd) else { return After::None };
            let look = app.look(&app.docks[i]);
            match wp.0 {
                TIMER_ANIM => {
                    app.docks[i].step(&look);
                    app.redraw(i);
                }
                TIMER_HIDE => {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), TIMER_HIDE);
                    }
                    app.docks[i].hide_now(&look);
                }
                _ => {}
            }
            After::None
        }),
        WM_DROPFILES => with(|app| {
            let drop = HDROP(wp.0 as _);
            let mut files = Vec::new();
            unsafe {
                let n = DragQueryFileW(drop, u32::MAX, None);
                for k in 0..n {
                    let mut buf = [0u16; 1024];
                    let len = DragQueryFileW(drop, k, Some(&mut buf)) as usize;
                    files.push(String::from_utf16_lossy(&buf[..len]));
                }
                let mut pt = POINT::default();
                let _ = windows::Win32::UI::Shell::DragQueryPoint(drop, &mut pt);
                DragFinish(drop);
                if let Some(i) = app.dock_of(hwnd) {
                    app.handle_drop(i, files, pt.x, pt.y);
                }
            }
            After::None
        }),
        WM_APP_APPBAR => with(|app| {
            // ABN_FULLSCREENAPP = 2, ABN_POSCHANGED = 1
            match wp.0 as u32 {
                2 => app.check_fullscreen(),
                1 => {
                    for d in &mut app.docks {
                        d.refresh_area();
                    }
                    app.redraw_all();
                }
                _ => {}
            }
            After::None
        }),
        _ => None,
    };
    match handled {
        Some(After::Menu { dock, item, at }) => {
            show_menu(dock, item, at);
            LRESULT(0)
        }
        Some(After::Quick { dock, at }) => {
            show_quick(dock, at);
            LRESULT(0)
        }
        Some(After::Tray { dock, at }) => {
            show_tray(dock, at);
            LRESULT(0)
        }
        Some(After::Panel { dock, at }) => {
            show_panel(dock, at);
            LRESULT(0)
        }
        Some(After::Calendar { dock, at }) => {
            show_calendar(dock, at);
            LRESULT(0)
        }
        Some(After::None) => LRESULT(0),
        None => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn on_mouse_move(app: &mut App, hwnd: HWND, x: i32, y: i32) {
    let Some(i) = app.dock_of(hwnd) else { return };
    let look = app.look(&app.docks[i]);
    let d = &mut app.docks[i];
    if !d.tracking {
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
        d.tracking = true;
    }
    // Barre cachée : seul le contact avec le bord de l'écran la réveille (`edge_poll`). Sa fenêtre
    // reste plus haute que la barre pendant qu'elle descend.
    if look.visibility == Visibility::AutoHide && d.is_leaving() {
        return;
    }
    let (u, v) = d.client_to_dock(x, y);
    // Glisser une icône épinglée pour la déplacer.
    if let Some((p, u_start)) = d.press {
        if d.drag.is_none() && (u - u_start).abs() > 8.0 * d.monitor.scale() {
            if let Some(pin) = d.items.get(p).and_then(|it| it.pin) {
                d.drag = Some(Drag { item: p, pin, u });
                crate::preview::hide();
            }
        }
        if let Some(drag) = d.drag.as_mut() {
            drag.u = u;
            d.kick();
            app.redraw(i);
            return;
        }
    }
    let (idx, inside) = d.hit(&look, u, v);
    if inside {
        d.hover = idx;
        d.set_cursor(Some((u, v)), &look);
    } else if d.cursor.is_some() {
        d.hover = None;
        d.set_cursor(None, &look);
    }
    app.redraw(i);
    app.preview_hover(i);
}

fn file_key(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn show_menu(dock: usize, item: Option<usize>, at: POINT) {
    use crate::menu::Row;
    crate::preview::hide();
    // Construction du menu (état emprunté brièvement), puis boucle modale sans emprunt.
    let built = with(|app| {
        let gpu = app.gpu.clone()?;
        let look = app.look(app.docks.get(dock)?);
        let px = app.docks[dock].icon_px();
        let it = item.and_then(|i| app.docks[dock].items.get(i).cloned());
        let icon = it.as_ref().and_then(|i| i.icon_key()).and_then(|k| app.icons.get(&format!("{k}@{px}")));
        let d = &mut app.docks[dock];
        d.menu_open = true;
        let look = d.tinted(&look);
        let mut rows = Vec::new();
        let add = |rows: &mut Vec<Row>, id: usize, text: &str, glyph: char| {
            rows.push(Row::Item { id, text: text.to_string(), glyph, icon: None, danger: id == CMD_CLOSE || id == CMD_QUIT });
        };
        if let Some(it) = it.as_ref().filter(|i| i.kind == Kind::App) {
            rows.push(Row::Header { text: it.name.clone(), icon: icon.clone() });
            for (k, w) in it.windows.iter().enumerate().take(20) {
                let title: String = w.title.chars().take(80).collect();
                rows.push(Row::Item { id: CMD_WINDOW + k, text: title, glyph: '\u{E7C4}', icon: icon.clone(), danger: false });
            }
            if !it.windows.is_empty() {
                rows.push(Row::Sep);
            }
            if !it.launch.is_empty() {
                add(&mut rows, CMD_OPEN, if it.windows.is_empty() { "Ouvrir" } else { "Nouvelle fenêtre" }, '\u{E8A7}');
                if it.pin.is_some() {
                    add(&mut rows, CMD_UNPIN, "Retirer du dock", '\u{E77A}');
                } else {
                    add(&mut rows, CMD_PIN, "Épingler au dock", '\u{E718}');
                }
                add(&mut rows, CMD_REVEAL, "Ouvrir l'emplacement du fichier", '\u{E838}');
            }
            rows.push(Row::Sep);
        }
        add(&mut rows, CMD_SETTINGS, "Paramètres de Prisme…", '\u{E713}');
        add(&mut rows, CMD_TASKMGR, "Gestionnaire des tâches", '\u{E9D9}');
        if taskbar::is_modified() {
            add(&mut rows, CMD_RESTORE_TASKBAR, "Restaurer la barre des tâches Windows", '\u{E72C}');
        }
        rows.push(Row::Sep);
        add(&mut rows, CMD_QUIT, "Quitter Prisme", '\u{E7E8}');
        // Tout en bas : fermer les fenêtres de l'appli cliquée.
        if let Some(it) = it.as_ref().filter(|i| i.kind == Kind::App && !i.windows.is_empty()) {
            rows.push(Row::Sep);
            add(&mut rows, CMD_CLOSE, if it.windows.len() > 1 { "Fermer toutes les fenêtres" } else { "Fermer la fenêtre" }, '\u{E711}');
        }
        Some((gpu, menu_spec(d, &look, rows, at)))
    })
    .flatten();
    run_menu(dock, item, built, &mut |_, _| {});
}

fn menu_spec(d: &Dock, look: &Look, rows: Vec<crate::menu::Row>, at: POINT) -> crate::menu::Spec {
    crate::menu::Spec {
        rows,
        at,
        monitor: d.monitor.rect,
        scale: d.scale(),
        edge: d.edge(),
        accent: look.glass.accent,
        tint: look.glass.tint,
        text: look.text,
        light: look.light,
        win11: look.win11,
        intensity: look.glass.intensity,
        speed: look.speed,
        poll: None,
    }
}

const S_WIFI: usize = 300;
const S_BLUETOOTH: usize = 301;
const S_AIRPLANE: usize = 302;
const S_CAPTIONS: usize = 303;
const S_BRIGHTNESS: usize = 304;
const S_VOLUME: usize = 305;
const S_MUTE: usize = 306;
const S_ACCESS: usize = 310;
const S_POWER: usize = 311;
const S_WIFI_LIST: usize = 312;
const S_BLUETOOTH_LIST: usize = 313;
const S_OUTPUT: usize = 314;
const S_SETTINGS: usize = 315;

/// Lignes du panneau rapide, d'après l'état de Windows.
fn panel_rows(s: &Status, english: bool) -> Vec<crate::menu::Row> {
    use crate::menu::{Row, Tile};
    let tr = |fr: &str, en: &str| if english { en.to_string() } else { fr.to_string() };
    let state = |v: Option<bool>| match v {
        Some(true) => tr("Activé", "On"),
        Some(false) => tr("Désactivé", "Off"),
        None => tr("Indisponible", "Unavailable"),
    };
    let wifi_on = matches!(s.net, Net::Wifi(_)) && s.wifi == Some(true);
    let wired = s.net == Net::Wired;
    let air = s.airplane();
    // Sans adaptateur, la tuile ouvre la liste de Windows au lieu de basculer.
    let radio = |id, list, v: Option<bool>| if v.is_some() { (id, true) } else { (list, false) };
    let (w_id, w_toggle) = radio(S_WIFI, S_WIFI_LIST, s.wifi);
    let (b_id, b_toggle) = radio(S_BLUETOOTH, S_BLUETOOTH_LIST, s.bluetooth);
    let tiles = vec![
        Tile {
            id: w_id,
            glyph: if wired { '\u{E839}' } else if wifi_on { items::net_glyph(s.net) } else { '\u{E701}' },
            text: if wired { "Ethernet".into() } else { "Wi-Fi".into() },
            sub: if wifi_on || wired { s.network.clone() } else { state(s.wifi) },
            on: s.wifi == Some(true) || wired,
            toggle: w_toggle,
            more: Some(S_WIFI_LIST),
        },
        Tile {
            id: b_id,
            glyph: '\u{E702}',
            text: "Bluetooth".into(),
            sub: match s.devices.len() {
                0 => state(s.bluetooth),
                1 => s.devices[0].clone(),
                n => format!("{n} {}", tr("appareils", "devices")),
            },
            on: s.bluetooth == Some(true),
            toggle: b_toggle,
            more: Some(S_BLUETOOTH_LIST),
        },
        Tile { id: S_AIRPLANE, glyph: '\u{E709}', text: tr("Mode avion", "Airplane"), sub: state(Some(air)), on: air, toggle: true, more: None },
        Tile { id: S_ACCESS, glyph: '\u{E776}', text: tr("Accessibilité", "Accessibility"), sub: tr("Options", "Options"), on: false, toggle: false, more: None },
        Tile { id: S_POWER, glyph: '\u{E945}', text: tr("Alimentation", "Power"), sub: tr("Et batterie", "And battery"), on: false, toggle: false, more: None },
        Tile { id: S_CAPTIONS, glyph: '\u{E7F0}', text: tr("Sous-titres", "Captions"), sub: state(Some(s.captions)), on: s.captions, toggle: true, more: None },
    ];
    let mut rows = vec![Row::Header { text: tr("CENTRE DE CONTRÔLE", "CONTROL CENTER"), icon: None }, Row::Tiles(tiles)];
    if let Some(b) = s.brightness {
        rows.push(Row::Slider { id: S_BRIGHTNESS, glyph: '\u{E706}', level: b, muted: false, mute: None, more: None });
    }
    if let Some((v, m)) = s.volume {
        rows.push(Row::Slider { id: S_VOLUME, glyph: items::volume_glyph(v, m), level: v, muted: m, mute: Some(S_MUTE), more: Some(S_OUTPUT) });
    }
    let (text, sub) = match s.battery {
        Some(b) => (format!("{b} %"), if s.plugged { tr("Sur secteur", "Plugged in") } else { tr("Sur batterie", "On battery") }),
        None => (tr("Sur secteur", "Plugged in"), tr("Aucune batterie", "No battery")),
    };
    rows.push(Row::Footer { id: S_SETTINGS, battery: s.battery, charging: s.plugged, text, sub });
    rows
}

/// Panneau rapide : Win+A ou clic sur les icônes d'état.
fn show_panel(dock: usize, at: POINT) {
    crate::preview::hide();
    let Some(quick) = with(|app| app.quick.clone()) else { return };
    quick.send(Command::Watch(true));
    let built = with(|app| {
        let gpu = app.gpu.clone()?;
        let look = app.look(app.docks.get(dock)?);
        let d = &mut app.docks[dock];
        d.menu_open = true;
        let look = d.tinted(&look);
        let (q, english) = (quick.clone(), look.english);
        let mut spec = menu_spec(d, &look, panel_rows(&q.get(), english), at);
        spec.poll = Some(Box::new(move || panel_rows(&q.get(), english)));
        Some((gpu, spec))
    })
    .flatten();
    run_menu(dock, None, built, &mut |id, v| match id {
        S_WIFI => quick.send(Command::Wifi(v != 0)),
        S_BLUETOOTH => quick.send(Command::Bluetooth(v != 0)),
        S_AIRPLANE => quick.send(Command::Airplane(v != 0)),
        // Même raccourci que Windows : il ouvre et ferme les sous-titres instantanés.
        S_CAPTIONS => shell::send_keys(&[0x5B, 0x11, b'L' as u16]),
        S_BRIGHTNESS => quick.send(Command::Brightness(v as u8)),
        S_VOLUME => {
            prisme_win::volume::set(v as f32 / 100.0);
        }
        S_MUTE => {
            prisme_win::volume::set_mute(v != 0);
        }
        _ => {}
    });
    quick.send(Command::Watch(false));
}

const Q_FLOAT: usize = 200;
const Q_AUTOHIDE: usize = 201;
const Q_FULL: usize = 202;
const Q_ALIGN: usize = 203;
const Q_CLOCK: usize = 204;
const Q_MEDIA: usize = 205;
const Q_ZOOM: usize = 206;
const Q_AUTOSTART: usize = 207;
const Q_UPDATE: usize = 208;
const Q_WHEEL: usize = 209;
const Q_TRAY: usize = 210;
const Q_STATUS: usize = 211;
/// Applis de la zone de notification dans le menu du bouton ⌃.
const TRAY_BASE: usize = 500;
const ALIGNS: [prisme_core::Align; 3] = [prisme_core::Align::Left, prisme_core::Align::Center, prisme_core::Align::Right];

/// Bouton ⌃ : les applis de la zone de notification ; un clic ouvre l'appli (sa fenêtre si elle
/// en a une, sinon le programme est relancé, ce qui l'ouvre).
fn show_tray(dock: usize, at: POINT) {
    use crate::menu::Row;
    crate::preview::hide();
    let built = with(|app| {
        let gpu = app.gpu.clone()?;
        let look = app.look(app.docks.get(dock)?);
        let windows = app.windows.clone();
        // Applis du Store sans fenêtre : impossibles à relancer directement, donc pas listées.
        let list: Vec<_> = prisme_win::notify_icons::running(32)
            .into_iter()
            .filter(|a| {
                let key = a.exe.to_lowercase();
                windows.iter().any(|w| w.exe == key) || !key.contains("\\windowsapps\\")
            })
            .collect();
        let mut rows = vec![Row::Header { text: "ICÔNES CACHÉES".into(), icon: None }];
        for (k, a) in list.iter().enumerate() {
            let icon = a.image.as_ref().and_then(|img| gpu.bitmap(img.width, img.height, &img.pixels).ok());
            rows.push(Row::Item { id: TRAY_BASE + k, text: a.name.clone(), glyph: '\u{E8A5}', icon, danger: false });
        }
        if list.is_empty() {
            rows.push(Row::Item { id: CMD_SETTINGS, text: "Aucune appli pour l'instant".into(), glyph: '\u{E946}', icon: None, danger: false });
        }
        let d = &mut app.docks[dock];
        d.menu_open = true;
        let look = d.tinted(&look);
        let apps: Vec<_> = list.into_iter().zip(rows.iter().skip(1)).map(|(a, r)| (a.exe, a.name, if let Row::Item { icon, .. } = r { icon.clone() } else { None })).collect();
        Some((gpu, menu_spec(d, &look, rows, at), apps))
    })
    .flatten();
    let Some((gpu, spec, apps)) = built else {
        with(|app| {
            if let Some(d) = app.docks.get_mut(dock) {
                d.menu_open = false;
            }
        });
        return;
    };
    let cmd = crate::menu::run(gpu.clone(), spec, &mut |_, _| {});
    let right = crate::menu::last_right();
    let picked = cmd.checked_sub(TRAY_BASE).and_then(|k| apps.get(k)).cloned();
    // Clic droit : petit menu d'actions pour cette appli, à l'endroit du clic.
    let action = match (&picked, right) {
        (Some((_, name, icon)), true) => {
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            let spec = with(|app| {
                let look = app.look(app.docks.get(dock)?);
                let d = &app.docks[dock];
                let look = d.tinted(&look);
                let rows = vec![
                    Row::Header { text: name.clone(), icon: icon.clone() },
                    Row::Item { id: 1, text: "Ouvrir".into(), glyph: '\u{E8A7}', icon: None, danger: false },
                    Row::Item { id: 2, text: "Ouvrir l'emplacement du fichier".into(), glyph: '\u{E838}', icon: None, danger: false },
                    Row::Sep,
                    Row::Item { id: 3, text: "Forcer la fermeture".into(), glyph: '\u{E711}', icon: None, danger: true },
                ];
                Some(menu_spec(d, &look, rows, pt))
            })
            .flatten();
            spec.map_or(0, |s| crate::menu::run(gpu, s, &mut |_, _| {}))
        }
        (Some(_), false) => 1,
        _ => 0,
    };
    with(|app| {
        if let Some(i) = (dock < app.docks.len()).then_some(dock) {
            let look = app.look(&app.docks[i]);
            let d = &mut app.docks[i];
            d.menu_open = false;
            d.hover = None;
            d.set_cursor(None, &look);
            app.redraw(i);
        }
        let Some((exe, name, _)) = picked else { return };
        match action {
            1 => {
                let key = exe.to_lowercase();
                match app.windows.iter().find(|w| w.exe == key) {
                    Some(w) => windows_list::activate(w.handle()),
                    None => {
                        if let Err(e) = shell::open(&exe, "") {
                            paths::log(&e);
                        }
                    }
                }
            }
            2 => {
                if let Err(e) = shell::reveal(&exe) {
                    paths::log(&e);
                }
            }
            3 => {
                let n = prisme_win::notify_icons::force_quit(&exe);
                paths::log(&format!("fermeture forcée de {name} : {n} processus"));
            }
            _ => {}
        }
    });
}

/// Bouton ⚙ : réglages rapides appliqués en direct, et accès à tous les paramètres.
/// Clic sur l'horloge : date complète, calendrier du mois, réglages de date et notifications.
fn show_calendar(dock: usize, at: POINT) {
    use crate::menu::Row;
    crate::preview::hide();
    let built = with(|app| {
        let gpu = app.gpu.clone()?;
        let look = app.look(app.docks.get(dock)?);
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let (y, m, d) = (t.wYear as i32, t.wMonth as u32, t.wDay as u32);
        let english = look.english;
        let wd = prisme_core::date::weekday(y, m, d) as usize;
        let title = if english {
            const DAYS: [&str; 7] = ["SUNDAY", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY"];
            const MONTHS: [&str; 12] = ["JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE", "JULY", "AUGUST", "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER"];
            format!("{}, {} {d}, {y}", DAYS[wd % 7], MONTHS[(m as usize).clamp(1, 12) - 1])
        } else {
            const DAYS: [&str; 7] = ["DIMANCHE", "LUNDI", "MARDI", "MERCREDI", "JEUDI", "VENDREDI", "SAMEDI"];
            const MONTHS: [&str; 12] = ["JANVIER", "FÉVRIER", "MARS", "AVRIL", "MAI", "JUIN", "JUILLET", "AOÛT", "SEPTEMBRE", "OCTOBRE", "NOVEMBRE", "DÉCEMBRE"];
            format!("{} {d} {} {y}", DAYS[wd % 7], MONTHS[(m as usize).clamp(1, 12) - 1])
        };
        let rows = vec![
            Row::Header { text: title, icon: None },
            Row::Calendar { year: y, month: m, today: (y, m, d), english },
            Row::Sep,
            Row::Item { id: CMD_NOTIFS, text: if english { "Notifications".into() } else { "Centre de notifications".into() }, glyph: '\u{E91C}', icon: None, danger: false },
            Row::Item { id: CMD_DATETIME, text: if english { "Date & time settings".into() } else { "Paramètres de date et d'heure".into() }, glyph: '\u{E787}', icon: None, danger: false },
        ];
        let d = &mut app.docks[dock];
        d.menu_open = true;
        let look = d.tinted(&look);
        Some((gpu, menu_spec(d, &look, rows, at)))
    })
    .flatten();
    run_menu(dock, None, built, &mut |_, _| {});
}

fn show_quick(dock: usize, at: POINT) {
    use crate::menu::Row;
    crate::preview::hide();
    let built = with(|app| {
        let gpu = app.gpu.clone()?;
        let look = app.look(app.docks.get(dock)?);
        let c = &app.config;
        let t = |id, text: &str, glyph, on| Row::Toggle { id, text: text.to_string(), glyph, on };
        let rows = vec![
            Row::Header { text: "RÉGLAGES RAPIDES".into(), icon: None },
            t(Q_FLOAT, "Barre flottante", '\u{E7C4}', c.dock.float_when != FloatWhen::Never),
            t(Q_AUTOHIDE, "Cacher la barre flottante", '\u{E890}', c.dock.float_autohide),
            t(Q_FULL, "Pleine largeur", '\u{E740}', c.dock.full_width),
            Row::Choice {
                id: Q_ALIGN,
                text: "Alignement des icônes".into(),
                glyph: '\u{E8E4}',
                options: vec!["Gauche".into(), "Centre".into(), "Droite".into()],
                index: ALIGNS.iter().position(|a| *a == c.dock.align).unwrap_or(1),
            },
            t(Q_ZOOM, "Agrandissement au survol", '\u{E71E}', c.dock.magnification > 1.0),
            t(Q_CLOCK, "Horloge", '\u{E823}', c.dock.show_clock),
            t(Q_MEDIA, "Lecteur de musique", '\u{E8D6}', c.dock.media_player),
            t(Q_WHEEL, "Volume à la molette", '\u{E767}', c.dock.wheel_volume),
            t(Q_TRAY, "Icônes cachées", '\u{E70E}', c.dock.tray),
            t(Q_STATUS, "Wi-Fi, son et batterie", '\u{E701}', c.dock.status_icons),
            Row::Sep,
            t(Q_AUTOSTART, "Lancer au démarrage", '\u{E768}', c.general.autostart),
            t(Q_UPDATE, "Mises à jour automatiques", '\u{E895}', c.general.auto_update),
            Row::Sep,
            Row::Item { id: CMD_SETTINGS, text: "Tous les paramètres…".into(), glyph: '\u{E713}', icon: None, danger: false },
        ];
        let d = &mut app.docks[dock];
        d.menu_open = true;
        let look = d.tinted(&look);
        Some((gpu, menu_spec(d, &look, rows, at)))
    })
    .flatten();
    run_menu(dock, None, built, &mut |id, v| {
        with(|app| {
            let mut c = app.config.clone();
            let on = v != 0;
            match id {
                Q_FLOAT => c.dock.float_when = if on { FloatWhen::AppOpen } else { FloatWhen::Never },
                Q_AUTOHIDE => c.dock.float_autohide = on,
                Q_FULL => c.dock.full_width = on,
                Q_ALIGN => c.dock.align = ALIGNS[v.min(2)],
                Q_ZOOM => c.dock.magnification = if on { 1.5 } else { 1.0 },
                Q_CLOCK => c.dock.show_clock = on,
                Q_MEDIA => c.dock.media_player = on,
                Q_WHEEL => c.dock.wheel_volume = on,
                Q_TRAY => c.dock.tray = on,
                Q_STATUS => c.dock.status_icons = on,
                Q_AUTOSTART => c.general.autostart = on,
                Q_UPDATE => c.general.auto_update = on,
                _ => return,
            }
            // Même chemin que la fenêtre des paramètres : fichier enregistré, puis rechargé.
            if let Err(e) = app.store.save(&c) {
                paths::log(&format!("enregistrement impossible : {e}"));
                return;
            }
            app.reload();
        });
    });
}

/// Boucle modale d'un menu, puis action choisie et remise à zéro du survol du dock.
fn run_menu(dock: usize, item: Option<usize>, built: Option<(Gpu, crate::menu::Spec)>, act: &mut dyn FnMut(usize, usize)) {
    let Some((gpu, spec)) = built else {
        with(|app| {
            if let Some(d) = app.docks.get_mut(dock) {
                d.menu_open = false;
            }
        });
        return;
    };
    let cmd = crate::menu::run(gpu, spec, act);
    with(|app| {
        if let Some(d) = app.docks.get_mut(dock) {
            d.menu_open = false;
        }
        if cmd != 0 {
            app.run_command(dock, item, cmd);
        }
        if let Some(i) = (dock < app.docks.len()).then_some(dock) {
            let look = app.look(&app.docks[i]);
            let d = &mut app.docks[i];
            d.hover = None;
            d.set_cursor(None, &look);
            app.redraw(i);
        }
    });
}

unsafe extern "system" fn on_minimize(_: windows::Win32::UI::Accessibility::HWINEVENTHOOK, _: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    if id_object == OBJID_WINDOW.0 {
        with(|app| app.minimizing(app.host, hwnd));
    }
}

/// Quand une appli administrateur a le focus, Windows ne montre pas les touches à Prisme et ouvre
/// son propre panneau sur Win+A : on le referme et on ouvre celui du thème.
unsafe extern "system" fn on_foreground(_: windows::Win32::UI::Accessibility::HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    if windows_list::class_name(hwnd) != WINDOWS_PANEL {
        return;
    }
    with(|app| {
        let ours = app.windows_panel.is_some_and(|t| t.elapsed().as_secs() < 4);
        if app.win_a.is_some() && !ours {
            app.swap_ticks = 0;
            unsafe { SetTimer(Some(app.host), TIMER_SWAP, 15, None) };
        }
    });
}

unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_APP_WIN_A {
        // Boucle modale : hors de tout emprunt de l'application.
        if crate::menu::is_open() {
            crate::menu::close();
        } else if let Some((dock, at)) = with(|app| app.panel_anchor()).flatten() {
            show_panel(dock, at);
        }
        return LRESULT(0);
    }
    let r = with(|app| {
        if msg == app.shell_msg && app.shell_msg != 0 {
            match wp.0 as u32 {
                // Fenêtre activée : mise à jour immédiate de l'indicateur + plein écran.
                4 | 0x8004 => {
                    app.foreground = lp.0;
                    app.check_fullscreen();
                    unsafe { SetTimer(Some(hwnd), TIMER_REFRESH, 40, None) };
                }
                // Nouvelle fenêtre : l'effet d'apparition part tout de suite, avant la liste.
                1 => {
                    app.appear(HWND(lp.0 as *mut _));
                    unsafe { SetTimer(Some(hwnd), TIMER_REFRESH, 60, None) };
                }
                // Création, destruction, changement de titre : liste regroupée (anti-rebond).
                _ => unsafe {
                    SetTimer(Some(hwnd), TIMER_REFRESH, 60, None);
                },
            }
            return Some(0);
        }
        if msg == app.taskbar_created_msg && app.taskbar_created_msg != 0 {
            // Explorer a redémarré : il faut réappliquer le mode et réenregistrer les appbars.
            taskbar::apply(app.config.general.taskbar_mode);
            app.rebuild_docks();
            return Some(0);
        }
        match msg {
            WM_TIMER => {
                match wp.0 {
                    TIMER_REFRESH => {
                        unsafe {
                            let _ = KillTimer(Some(hwnd), TIMER_REFRESH);
                        }
                        app.refresh_windows();
                        taskbar::reenforce(app.config.general.taskbar_mode);
                    }
                    TIMER_CLOCK => {
                        if app.config.dock.show_clock {
                            app.redraw_all();
                        }
                        app.schedule_clock();
                    }
                    TIMER_ZOOM => {
                        app.zoom_ticks = app.zoom_ticks.wrapping_add(1);
                        if app.zoom_ticks % 4 == 0 {
                            app.update_floating();
                            app.maximize_pending();
                        }
                        let mut pt = POINT::default();
                        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                            for i in 0..app.docks.len() {
                                let look = app.look(&app.docks[i]);
                                app.docks[i].edge_poll(&look, pt.x, pt.y);
                            }
                            app.poll_drop(pt);
                        }
                    }
                    TIMER_RELOAD => {
                        unsafe {
                            let _ = KillTimer(Some(hwnd), TIMER_RELOAD);
                        }
                        app.reload();
                    }
                    TIMER_BEAT => app.on_beat(),
                    TIMER_SWAP => app.swap_panel(),
                    TIMER_SUCK => {
                        unsafe {
                            let _ = KillTimer(Some(hwnd), TIMER_SUCK);
                        }
                        if let (Some(s), Some(gpu)) = (app.sucking.take(), app.gpu.as_ref()) {
                            crate::genie::suck(gpu, s);
                        }
                    }
                    TIMER_PREVIEW => {
                        unsafe {
                            let _ = KillTimer(Some(hwnd), TIMER_PREVIEW);
                        }
                        app.show_preview();
                    }
                    TIMER_UPDATE => {
                        // Pas pendant un jeu ou une vidéo en plein écran : on repasse dans 10 min.
                        let busy = app.docks.iter().any(|d| d.fullscreen);
                        unsafe { SetTimer(Some(hwnd), TIMER_UPDATE, if busy { 10 * 60_000 } else { 6 * 3_600_000 }, None) };
                        if !busy && app.config.general.auto_update && update::is_installed() {
                            if let Err(e) = update::auto_update(prisme_core::VERSION) {
                                paths::log(&format!("mise à jour automatique impossible : {e}"));
                            }
                        }
                    }
                    TIMER_DISPLAY => {
                        unsafe {
                            let _ = KillTimer(Some(hwnd), TIMER_DISPLAY);
                        }
                        app.rebuild_docks();
                    }
                    _ => {}
                }
                Some(0)
            }
            WM_APP_RELOAD => {
                unsafe { SetTimer(Some(hwnd), TIMER_RELOAD, 30, None) };
                Some(0)
            }
            WM_APP_MEDIA => {
                app.on_media();
                Some(0)
            }
            WM_APP_STATUS => {
                let s = app.quick.get();
                for i in 0..app.docks.len() {
                    app.docks[i].status = s.clone();
                    if app.config.dock.status_icons {
                        app.redraw(i);
                    }
                }
                Some(0)
            }
            WM_APP_TASKBAR_RESTORED => {
                app.config.general.taskbar_mode = TaskbarMode::Keep;
                app.save();
                Some(0)
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                unsafe { SetTimer(Some(hwnd), TIMER_DISPLAY, 400, None) };
                Some(0)
            }
            WM_SETTINGCHANGE => {
                // Zone de travail modifiée (barre Windows déplacée, autre appbar…).
                for d in &mut app.docks {
                    d.refresh_area();
                }
                app.redraw_all();
                Some(0)
            }
            WM_POWERBROADCAST => {
                let b = process::on_battery();
                if b != app.on_battery {
                    app.on_battery = b;
                    if app.config.performance.auto_quality {
                        app.rebuild_docks();
                    }
                }
                Some(1)
            }
            WM_ENDSESSION => {
                if wp.0 != 0 {
                    app.shutdown();
                }
                Some(0)
            }
            WM_APP_QUIT => {
                app.shutdown();
                unsafe { PostQuitMessage(0) };
                Some(0)
            }
            _ => None,
        }
    })
    .flatten();
    match r {
        Some(v) => LRESULT(v),
        None => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// Demande un rechargement de la configuration (appelé par la surveillance du fichier).
pub fn request_reload() {
    with(|app| unsafe {
        SetTimer(Some(app.host), TIMER_RELOAD, 150, None);
    });
}

/// Arrêt propre (sortie de la boucle de messages).
pub fn shutdown() {
    with(|app| app.shutdown());
}
