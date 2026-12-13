//! Accès système propres à l'application de paramètres (dock, mesures, dossiers).

use prisme_win::{paths, process, shell};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, SW_RESTORE, SetForegroundWindow, ShowWindow};

pub const WINDOW_TITLE: &str = "Prisme — Paramètres";

/// Une seule fenêtre de paramètres : un second lancement ramène la première au premier plan.
pub fn single_instance() -> bool {
    // Le verrou reste détenu jusqu'à la fin du processus.
    let lock = process::SingleInstance::acquire("Local\\Prisme.Settings");
    let got = lock.is_some();
    std::mem::forget(lock);
    if !got {
        unsafe {
            if let Ok(h) = FindWindowW(None, &prisme_win::util::hstring(WINDOW_TITLE)) {
                let _ = ShowWindow(h, SW_RESTORE);
                let _ = SetForegroundWindow(h);
            }
        }
    }
    got
}

/// PID du dock en cours d'exécution (via sa fenêtre hôte).
pub fn dock_pid() -> Option<u32> {
    let h = shell::find_class("Prisme.DockHost")?;
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

/// Le gardien tourne si un second processus prisme-dock.exe existe.
pub fn guardian_running() -> bool {
    process::pids_by_name("prisme-dock.exe").len() >= 2
}

pub fn start_dock() -> Result<(), String> {
    match paths::sibling_exe("prisme-dock.exe") {
        Some(exe) => shell::open(&exe.to_string_lossy(), ""),
        None => Err("prisme-dock.exe introuvable à côté des paramètres".into()),
    }
}

pub fn stop_dock() {
    shell::post_to_class("Prisme.DockHost", 0x8000 + 4, 0);
}

/// Lance la commande d'installation (télécharge et installe la dernière version) dans une
/// fenêtre PowerShell visible. Le script ferme le dock et cette fenêtre, puis relance le dock.
pub fn run_update() -> Result<(), String> {
    const CMD: &str = "irm https://raw.githubusercontent.com/loris05nav-byte/prisme/main/install.ps1 | iex; Start-Sleep 4";
    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", CMD])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn open_folder(p: &std::path::Path) {
    let _ = std::fs::create_dir_all(p);
    let _ = shell::open(&p.to_string_lossy(), "");
}

/// Échantillon de consommation d'un processus.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub ram_mb: f32,
    pub private_mb: f32,
    pub cpu_pct: f32,
    pub threads: u32,
}

/// Mesure périodique (1/s, seulement quand la fenêtre est ouverte) avec historique court.
pub struct Sampler {
    pid: Option<u32>,
    last: Option<(std::time::Instant, f64)>,
    pub history: std::collections::VecDeque<Sample>,
    pub current: Option<Sample>,
    next: std::time::Instant,
}

impl Sampler {
    pub fn new() -> Self {
        Self { pid: None, last: None, history: Default::default(), current: None, next: std::time::Instant::now() }
    }

    /// Renvoie `true` si une nouvelle mesure a été prise.
    pub fn tick(&mut self, pid: Option<u32>) -> bool {
        let now = std::time::Instant::now();
        if now < self.next {
            return false;
        }
        self.next = now + std::time::Duration::from_secs(1);
        if pid != self.pid {
            self.pid = pid;
            self.last = None;
            self.history.clear();
        }
        let Some(u) = pid.and_then(process::of_pid) else {
            self.current = None;
            return true;
        };
        let cpu = match self.last {
            Some((t, c)) => {
                let wall = (now - t).as_secs_f64().max(0.001);
                ((u.cpu_seconds - c) / wall / process::cpu_count() as f64 * 100.0).max(0.0) as f32
            }
            None => 0.0,
        };
        self.last = Some((now, u.cpu_seconds));
        let s = Sample { ram_mb: u.working_set_mb, private_mb: u.private_mb, cpu_pct: cpu, threads: u.threads };
        self.current = Some(s);
        self.history.push_back(s);
        while self.history.len() > 90 {
            self.history.pop_front();
        }
        true
    }
}

/// Mesure de l'application de paramètres elle-même.
pub fn own_usage() -> process::Usage {
    process::current()
}

/// Met la barre de titre Windows en sombre, assortie au fond de l'application.
pub fn style_title_bar() {
    use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    unsafe {
        let Ok(h) = FindWindowW(None, &prisme_win::util::hstring(WINDOW_TITLE)) else { return };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid != std::process::id() {
            return;
        }
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
        let caption: u32 = 0x00_1A_12_0F; // 0x00BBGGRR
        let _ = DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, &caption as *const _ as *const _, 4);
    }
}

/// Icône d'un programme pour l'aperçu, en RGBA prémultiplié.
pub fn icon_rgba(path: &str, size: u32) -> Option<(u32, u32, Vec<u8>)> {
    let p = shell::expand(path);
    let img = prisme_win::icons::from_path(&p, size)?;
    let mut px = img.pixels;
    for c in px.chunks_exact_mut(4) {
        c.swap(0, 2);
    }
    Some((img.width, img.height, px))
}
