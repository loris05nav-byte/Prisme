//! Emplacements des fichiers. Paramètres dans %APPDATA%\Prisme (suivent le profil Windows),
//! état technique dans %LOCALAPPDATA%\Prisme. Une installation portable (fichier `portable.txt`
//! à côté de l'exécutable) garde tout dans un dossier `data` voisin.

use std::path::PathBuf;

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(PathBuf::from)
}

pub fn is_portable() -> bool {
    exe_dir().is_some_and(|d| d.join("portable.txt").exists())
}

pub fn config_dir() -> PathBuf {
    if is_portable() {
        if let Some(d) = exe_dir() {
            return d.join("data");
        }
    }
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Prisme")
}

pub fn state_dir() -> PathBuf {
    if is_portable() {
        if let Some(d) = exe_dir() {
            return d.join("data").join("state");
        }
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Prisme")
}

pub fn log_file() -> PathBuf {
    state_dir().join("prisme.log")
}

/// Exécutable voisin (ex. l'application de paramètres à côté du dock).
pub fn sibling_exe(name: &str) -> Option<PathBuf> {
    let p = exe_dir()?.join(name);
    p.exists().then_some(p)
}

/// Journal minimal, borné à 256 Ko (l'ancien journal est renommé en .old).
pub fn log(msg: &str) {
    use std::io::Write;
    let path = log_file();
    let _ = std::fs::create_dir_all(state_dir());
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "[{t}] [{}] {msg}", std::process::id());
    }
}
