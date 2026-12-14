//! État global du dock, fenêtre hôte (messages système) et actions.
//!
//! Tout se passe sur un seul thread d'interface, piloté par les événements Windows :
//! aucune boucle de sondage, aucun thread qui tourne à vide.

use crate::dock::{Dock, Drag, Look, MediaPart, TIMER_ANIM, TIMER_HIDE};
use crate::items::{self, Kind};
use prisme_core::{Config, FloatWhen, PinnedApp, TaskbarMode, Visibility, store::Store};
use prisme_render::{Gpu, IconCache};
use prisme_win::media::{Command as MediaCmd, Media};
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

const TIMER_REFRESH: usize = 10;
const TIMER_CLOCK: usize = 11;
const TIMER_RELOAD: usize = 12;
/// Surveille l'agrandissement des fenêtres (aucun message Windows ne le signale, ~4 fois/s)
/// et la souris contre le bord pour le masquage automatique (~16 fois/s).
const TIMER_ZOOM: usize = 14;
const TIMER_DISPLAY: usize = 13;
const TIMER_UPDATE: usize = 15;

const CMD_OPEN: usize = 1;
const CMD_PIN: usize = 2;
const CMD_UNPIN: usize = 3;
const CMD_REVEAL: usize = 4;
const CMD_CLOSE: usize = 5;
const CMD_SETTINGS: usize = 50;
const CMD_TASKMGR: usize = 51;
const CMD_RESTORE_TASKBAR: usize = 52;
const CMD_QUIT: usize = 53;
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
    zoom_ticks: u32,
    guardian: Option<std::process::Child>,
    media: Media,
    /// Icône de l'appli qui joue un média (`None` : rien ne joue, pas de lecteur).
    media_icon: Option<String>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Accès à l'état global. Si l'état est déjà emprunté (message reçu pendant un traitement),
/// renvoie `None` : le message est alors traité par défaut, jamais de double emprunt.
pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Action à exécuter une fois l'état relâché (menus modaux, boucles de messages imbriquées).
enum After {
    None,
    Menu { dock: usize, item: Option<usize>, at: POINT },
    /// Réglages rapides du bouton ⚙.
    Quick { dock: usize, at: POINT },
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
        zoom_ticks: 0,
        guardian: None,
        media: Media::start(host, WM_APP_MEDIA),
        media_icon: None,
    };
    APP.with(|a| *a.borrow_mut() = Some(app));
    with(|app| {
        app.apply_system_settings();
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
        let fg = windows_list::foreground().0 as isize;
        let fg_changed = fg != self.foreground;
        self.foreground = fg;
        let config = self.config.clone();
        let windows = self.windows.clone();
        let media_icon = self.media_icon.clone();
        let media_now = self.media.get();
        let mut resolve = |p: &str| self.resolve(p);
        let items = items::build(&config, &windows, media_icon.as_deref(), &mut resolve);
        let mut changed = fg_changed;
        self.maximize_new_windows();
        self.update_floating();
        for d in &mut self.docks {
            d.media = media_now.clone();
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
                for w in self.windows.iter().filter(|w| !seen.contains(&w.hwnd) && !w.minimized) {
                    windows_list::maximize_if_resizable(w.handle());
                }
            }
        }
        self.seen_windows = Some(now);
    }

    /// Barre flottante ou collée au bord, selon les fenêtres de chaque écran. Appelé à chaque
    /// changement de fenêtres et régulièrement (Windows ne signale pas l'agrandissement).
    fn update_floating(&mut self) {
        let d = &self.config.dock;
        let when = d.float_when;
        let autohide = d.float_autohide && !d.reserve_space && when == FloatWhen::AppOpen;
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
            let mut dock = Dock::new(m, eff, content, backdrop);
            let look = Look::new(&config, &dock.eff, self.win11);
            dock.init_visibility(&look);
            dock.apply_backdrop(&config);
            if config.dock.reserve_space || config.dock.hide_on_fullscreen {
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
            let want = config.dock.reserve_space && config.dock.visibility == Visibility::Always && d.appbar;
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
        self.rebuild_docks();
        self.schedule_clock();
    }

    fn save(&mut self) {
        if let Err(e) = self.store.save(&self.config) {
            paths::log(&format!("enregistrement impossible : {e}"));
        }
    }

    fn dock_of(&self, hwnd: HWND) -> Option<usize> {
        self.docks.iter().position(|d| d.content == hwnd)
    }

    // ------------------------------------------------------------------ actions

    /// Le média en cours a changé : nouveau lecteur, nouvelle appli ou simple mise à jour.
    fn on_media(&mut self) {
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
            Kind::Separator | Kind::Spacer => {}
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
                let fg = self.foreground;
                let pos = it.windows.iter().position(|w| w.hwnd == fg);
                match (it.windows.len(), pos) {
                    (1, Some(_)) => windows_list::minimize(it.windows[0].handle()),
                    (_, Some(p)) => windows_list::activate(it.windows[(p + 1) % it.windows.len()].handle()),
                    (_, None) => windows_list::activate(it.windows[0].handle()),
                }
            }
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
                if let Some(it) = it {
                    let name = std::path::Path::new(&it.launch).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    let name = if it.windows.len() == 1 && name.is_empty() { it.name.clone() } else { pretty_name(&name) };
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
        WM_MOUSELEAVE => with(|app| {
            if let Some(i) = app.dock_of(hwnd) {
                let look = app.look(&app.docks[i]);
                let d = &mut app.docks[i];
                d.tracking = false;
                if d.drag.is_none() {
                    d.hover = None;
                    d.set_cursor(None, &look);
                }
            }
            After::None
        }),
        WM_LBUTTONDOWN => with(|app| {
            if let Some(i) = app.dock_of(hwnd) {
                let look = app.look(&app.docks[i]);
                let (u, v) = app.docks[i].client_to_dock(loword(lp), hiword(lp));
                let (idx, _) = app.docks[i].hit(&look, u, v);
                app.docks[i].press = idx.map(|x| (x, u));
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
            let (idx, _) = app.docks[i].hit(&look, u, v);
            if let (Some((p, _)), Some(x)) = (pressed, idx) {
                if p == x {
                    if app.docks[i].items.get(x).is_some_and(|it| it.kind == Kind::Settings) {
                        let mut at = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut at);
                        }
                        return After::Quick { dock: i, at };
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
    let (u, v) = d.client_to_dock(x, y);
    // Glisser une icône épinglée pour la déplacer.
    if let Some((p, u_start)) = d.press {
        if d.drag.is_none() && (u - u_start).abs() > 8.0 * d.monitor.scale() {
            if let Some(pin) = d.items.get(p).and_then(|it| it.pin) {
                d.drag = Some(Drag { item: p, pin, u });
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
    } else if look.visibility == Visibility::AutoHide && d.is_hidden() {
        // Souris dans la bande de réveil du bord de l'écran.
        d.set_cursor(Some((u, v)), &look);
    }
    app.redraw(i);
}

fn file_key(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn show_menu(dock: usize, item: Option<usize>, at: POINT) {
    use crate::menu::Row;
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
    }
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
const ALIGNS: [prisme_core::Align; 3] = [prisme_core::Align::Left, prisme_core::Align::Center, prisme_core::Align::Right];

/// Bouton ⚙ : réglages rapides appliqués en direct, et accès à tous les paramètres.
fn show_quick(dock: usize, at: POINT) {
    use crate::menu::Row;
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

unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let r = with(|app| {
        if msg == app.shell_msg && app.shell_msg != 0 {
            match wp.0 as u32 {
                // Fenêtre activée : mise à jour immédiate de l'indicateur + plein écran.
                4 | 0x8004 => {
                    app.foreground = lp.0;
                    app.check_fullscreen();
                    unsafe { SetTimer(Some(hwnd), TIMER_REFRESH, 40, None) };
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
                        }
                        let mut pt = POINT::default();
                        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                            for i in 0..app.docks.len() {
                                let look = app.look(&app.docks[i]);
                                app.docks[i].edge_poll(&look, pt.x, pt.y);
                            }
                        }
                    }
                    TIMER_RELOAD => {
                        unsafe {
                            let _ = KillTimer(Some(hwnd), TIMER_RELOAD);
                        }
                        app.reload();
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
