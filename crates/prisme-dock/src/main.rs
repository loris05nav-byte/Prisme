//! Prisme Dock — point d'entrée.
//!
//! Options de ligne de commande :
//! - `--restore-taskbar` : restaure la barre des tâches Windows puis quitte (procédure de secours) ;
//! - `--guardian <pid>`  : usage interne, processus gardien du dock ;
//! - `--autostart`       : lancé par Windows à l'ouverture de session.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod dock;
#[cfg(windows)]
mod drop;
mod genie;
#[cfg(windows)]
mod geom;
#[cfg(windows)]
mod guardian;
#[cfg(windows)]
mod items;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
mod osd;
#[cfg(windows)]
mod preview;

#[cfg(not(windows))]
fn main() {
    eprintln!("Prisme Dock ne fonctionne que sous Windows 10/11.");
}

#[cfg(windows)]
fn main() {
    use prisme_win::{paths, taskbar};

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--restore-taskbar") {
        taskbar::restore();
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--guardian") {
        if let Some(pid) = args.get(i + 1).and_then(|p| p.parse().ok()) {
            guardian::run(pid);
        }
        return;
    }

    let Some(_instance) = prisme_win::process::SingleInstance::acquire("Local\\Prisme.Dock") else {
        // Déjà lancé : on se contente de lui demander de relire sa configuration.
        prisme_win::shell::post_to_class(app::HOST_CLASS, app::WM_APP_RELOAD, 0);
        return;
    };

    // Toute panique restaure la barre Windows avant de quitter.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        paths::log(&format!("ERREUR FATALE : {info}"));
        taskbar::restore();
        default_hook(info);
    }));

    // Un précédent arrêt brutal (coupure de courant…) a pu laisser la barre modifiée.
    if taskbar::is_modified() {
        paths::log("barre des tâches laissée modifiée par une session précédente : restauration");
        taskbar::restore();
    }

    unsafe {
        use windows::Win32::UI::HiDpi::*;
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // OLE (et non seulement COM) : le dock est une cible de glisser-déposer.
        let _ = windows::Win32::System::Ole::OleInitialize(None);
    }
    enable_dark_menus();

    let store = prisme_core::store::Store::new(paths::config_dir());
    let loaded = store.load();
    if !store.config_path().exists() {
        let _ = store.save(&loaded.config);
    }
    if let Err(e) = app::init(store.clone(), loaded.config, loaded.warning) {
        paths::log(&format!("démarrage impossible : {e}"));
        taskbar::restore();
        return;
    }
    paths::log(&format!("Prisme {} démarré", prisme_core::VERSION));
    message_loop(&store);
    app::shutdown();
    paths::log("Prisme arrêté proprement");
    // Fin immédiate : libérés pendant le déchargement des DLL, les objets Direct2D encore en vie
    // dans les `thread_local` font planter le processus (exception 0x87A). Tout est déjà restauré.
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
}

/// Boucle de messages qui attend aussi les modifications du dossier de configuration :
/// une seule attente bloquante pour tout, donc 0 % de CPU au repos.
#[cfg(windows)]
fn message_loop(store: &prisme_core::store::Store) {
    use windows::Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0},
        Storage::FileSystem::{FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_FILE_NAME, FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification},
        UI::WindowsAndMessaging::*,
    };
    let dir = prisme_win::util::hstring(&store.root().to_string_lossy());
    let watch: Option<HANDLE> = unsafe { FindFirstChangeNotificationW(&dir, false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME).ok() };
    let handles: Vec<HANDLE> = watch.into_iter().collect();
    let mut msg = MSG::default();
    'outer: loop {
        let r = unsafe { MsgWaitForMultipleObjectsEx(Some(&handles), u32::MAX, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        if !handles.is_empty() && r == WAIT_OBJECT_0 {
            app::request_reload();
            unsafe {
                let _ = FindNextChangeNotification(handles[0]);
            }
            continue;
        }
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    break 'outer;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    if let Some(h) = watch {
        unsafe {
            let _ = FindCloseChangeNotification(h);
        }
    }
}

/// Menus contextuels sombres (API non documentée d'uxtheme, sans effet si absente).
#[cfg(windows)]
fn enable_dark_menus() {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, w};
    unsafe {
        let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        if let Some(f) = GetProcAddress(ux, PCSTR(135 as *const u8)) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_mode(2); // ForceDark
        }
        if let Some(f) = GetProcAddress(ux, PCSTR(136 as *const u8)) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(f);
            flush();
        }
    }
}
