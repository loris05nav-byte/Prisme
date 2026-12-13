//! Stockage local : configuration, sauvegardes, profils et thèmes.
//!
//! Écriture atomique (fichier temporaire puis renommage) et copie de secours du dernier
//! fichier valide : une coupure de courant pendant l'écriture ne perd jamais les réglages.

use crate::{config::Config, theme::Theme};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const CONFIG_FILE: &str = "config.toml";
const BACKUP_FILE: &str = "config.backup.toml";
pub const THEME_EXT: &str = "prisme-theme";
pub const PROFILE_EXT: &str = "toml";

#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

/// Résultat d'un chargement : la configuration et un éventuel avertissement à afficher.
pub struct Loaded {
    pub config: Config,
    pub warning: Option<String>,
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config_path(&self) -> PathBuf {
        self.root.join(CONFIG_FILE)
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }

    pub fn themes_dir(&self) -> PathBuf {
        self.root.join("themes")
    }

    /// Charge la configuration. Fichier absent → défauts. Fichier corrompu → copie de secours,
    /// puis défauts ; le fichier abîmé est conservé à part pour ne rien perdre.
    pub fn load(&self) -> Loaded {
        let path = self.config_path();
        match fs::read_to_string(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Loaded { config: Config::default(), warning: None },
            Err(e) => Loaded { config: Config::default(), warning: Some(format!("lecture impossible : {e}")) },
            Ok(text) => match parse(&text) {
                Ok(config) => Loaded { config, warning: None },
                Err(err) => {
                    let _ = fs::copy(&path, self.root.join("config.corrompu.toml"));
                    let backup = fs::read_to_string(self.root.join(BACKUP_FILE)).ok().and_then(|t| parse(&t).ok());
                    let restored = backup.is_some();
                    Loaded {
                        config: backup.unwrap_or_default(),
                        warning: Some(if restored {
                            format!("configuration illisible ({err}), copie de secours restaurée")
                        } else {
                            format!("configuration illisible ({err}), valeurs par défaut utilisées")
                        }),
                    }
                }
            },
        }
    }

    pub fn save(&self, config: &Config) -> io::Result<()> {
        let text = to_toml(config)?;
        let path = self.config_path();
        // L'ancien fichier, s'il est valide, devient la copie de secours.
        if let Ok(old) = fs::read_to_string(&path) {
            if parse(&old).is_ok() {
                let _ = write_atomic(&self.root.join(BACKUP_FILE), &old);
            }
        }
        write_atomic(&path, &text)
    }

    // ---- Profils : configurations complètes nommées ----

    pub fn list_profiles(&self) -> Vec<String> {
        list_names(&self.profiles_dir(), PROFILE_EXT)
    }

    pub fn save_profile(&self, name: &str, config: &Config) -> io::Result<()> {
        let path = self.profiles_dir().join(format!("{}.{PROFILE_EXT}", safe_name(name)?));
        write_atomic(&path, &to_toml(config)?)
    }

    pub fn load_profile(&self, name: &str) -> io::Result<Config> {
        let path = self.profiles_dir().join(format!("{}.{PROFILE_EXT}", safe_name(name)?));
        parse(&fs::read_to_string(path)?).map_err(invalid)
    }

    pub fn delete_profile(&self, name: &str) -> io::Result<()> {
        fs::remove_file(self.profiles_dir().join(format!("{}.{PROFILE_EXT}", safe_name(name)?)))
    }

    /// Exporte la configuration complète vers un fichier choisi par l'utilisateur.
    pub fn export_config(config: &Config, path: &Path) -> io::Result<()> {
        write_atomic(path, &to_toml(config)?)
    }

    pub fn import_config(path: &Path) -> io::Result<Config> {
        parse(&fs::read_to_string(path)?).map_err(invalid)
    }

    // ---- Thèmes personnels ----

    pub fn list_themes(&self) -> Vec<Theme> {
        list_names(&self.themes_dir(), THEME_EXT)
            .into_iter()
            .filter_map(|n| fs::read_to_string(self.themes_dir().join(format!("{n}.{THEME_EXT}"))).ok())
            .filter_map(|t| Theme::from_toml(&t).ok())
            .collect()
    }

    pub fn save_theme(&self, theme: &Theme) -> io::Result<PathBuf> {
        let path = self.themes_dir().join(format!("{}.{THEME_EXT}", safe_name(&theme.name)?));
        write_atomic(&path, &theme.to_toml().map_err(invalid)?)?;
        Ok(path)
    }

    pub fn delete_theme(&self, name: &str) -> io::Result<()> {
        fs::remove_file(self.themes_dir().join(format!("{}.{THEME_EXT}", safe_name(name)?)))
    }

    pub fn export_theme(theme: &Theme, path: &Path) -> io::Result<()> {
        write_atomic(path, &theme.to_toml().map_err(invalid)?)
    }

    /// Importe un thème depuis un fichier et l'enregistre dans les thèmes personnels.
    pub fn import_theme(&self, path: &Path) -> io::Result<Theme> {
        let theme = Theme::from_toml(&fs::read_to_string(path)?).map_err(invalid)?;
        self.save_theme(&theme)?;
        Ok(theme)
    }
}

pub fn parse(text: &str) -> Result<Config, String> {
    let mut c: Config = toml::from_str(text).map_err(|e| e.message().to_string())?;
    c.sanitize();
    Ok(c)
}

fn to_toml(config: &Config) -> io::Result<String> {
    toml::to_string_pretty(config).map_err(invalid)
}

fn invalid(e: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

/// Écrit dans un fichier voisin puis le renomme par-dessus la cible (opération atomique sur NTFS).
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

/// Un nom de profil ou de thème devient un nom de fichier : on refuse les séparateurs
/// et les caractères interdits par Windows.
fn safe_name(name: &str) -> io::Result<String> {
    let n = name.trim();
    let bad = |c: char| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control();
    if n.is_empty() || n.len() > 64 || n.chars().any(bad) || n.starts_with('.') {
        return Err(invalid(format!("nom invalide : « {name} »")));
    }
    Ok(n.to_string())
}

fn list_names(dir: &Path, ext: &str) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.extension()?.to_str()? == ext).then(|| p.file_stem()?.to_str().map(String::from))?
        })
        .collect();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Edge;

    /// Les réglages écrits par le script d'installation doivent rester lisibles par Prisme.
    #[test]
    fn install_script_preset_parses() {
        let script = include_str!("../../../install.ps1");
        let start = script.find("@'").unwrap() + 2;
        let end = script[start..].find("'@").unwrap() + start;
        let c = parse(&script[start..end]).unwrap();
        assert!(c.general.autostart && c.dock.full_width && c.dock.maximize_apps);
        assert_eq!(c.dock.float_when, crate::config::FloatWhen::AppOpen);
        assert_eq!(c.general.taskbar_mode, crate::config::TaskbarMode::Hide);
    }

    #[test]
    fn imported_pins_round_trip() {
        let mut c = Config::default();
        c.imported_pins = vec!["spotify.lnk".into()];
        c.dock.import_windows_pins = false;
        let back = parse(&to_toml(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }

    fn temp_store(tag: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("prisme-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Store::new(dir)
    }

    #[test]
    fn save_and_reload() {
        let s = temp_store("save");
        let mut c = Config::default();
        c.dock.edge = Edge::Left;
        s.save(&c).unwrap();
        let l = s.load();
        assert!(l.warning.is_none());
        assert_eq!(l.config, c);
    }

    #[test]
    fn corrupt_file_falls_back_to_backup() {
        let s = temp_store("corrupt");
        let mut c = Config::default();
        c.dock.icon_size = 64.0;
        s.save(&c).unwrap();
        s.save(&c).unwrap(); // la première version valide devient la copie de secours
        fs::write(s.config_path(), "ceci n'est [pas du toml").unwrap();
        let l = s.load();
        assert!(l.warning.unwrap().contains("secours"));
        assert_eq!(l.config.dock.icon_size, 64.0);
        assert!(s.root().join("config.corrompu.toml").exists());
    }

    #[test]
    fn profiles_and_themes() {
        let s = temp_store("profiles");
        s.save_profile("Travail", &Config::default()).unwrap();
        s.save_profile("Jeu", &Config::default()).unwrap();
        assert_eq!(s.list_profiles(), vec!["Jeu", "Travail"]);
        assert!(s.save_profile("../evasion", &Config::default()).is_err());
        s.delete_profile("Jeu").unwrap();
        assert_eq!(s.list_profiles(), vec!["Travail"]);

        let t = crate::theme::builtin().remove(1);
        let out = s.root().join("export.prisme-theme");
        Store::export_theme(&t, &out).unwrap();
        let imported = s.import_theme(&out).unwrap();
        assert_eq!(imported, t);
        assert_eq!(s.list_themes().len(), 1);
    }
}
