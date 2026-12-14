//! Contenu du dock : bouton Démarrer, applications épinglées et ouvertes, horloge, paramètres.

use prisme_core::{Align, Config};
use prisme_win::windows_list::WindowInfo;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Start,
    App,
    Separator,
    /// Espace extensible (barre pleine largeur) : repousse l'horloge au bord droit.
    Spacer,
    Clock,
    Settings,
    /// Lecteur de musique (média en cours de Windows).
    Media,
    /// Bouton ⌃ des applis de la zone de notification.
    Tray,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconSrc {
    None,
    Path(String),
    Window(isize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub name: String,
    /// Programme à lancer (chemin développé), vide pour une fenêtre sans exécutable connu.
    pub launch: String,
    pub args: String,
    pub icon: IconSrc,
    /// Indice dans la liste des épinglés, le cas échéant.
    pub pin: Option<usize>,
    pub windows: Vec<WindowInfo>,
}

impl Item {
    fn button(kind: Kind, name: &str) -> Self {
        Item { kind, name: name.into(), launch: String::new(), args: String::new(), icon: IconSrc::None, pin: None, windows: Vec::new() }
    }

    /// Clé de cache de l'icône.
    pub fn icon_key(&self) -> Option<String> {
        match &self.icon {
            IconSrc::None => None,
            IconSrc::Path(p) => Some(p.to_lowercase()),
            IconSrc::Window(h) => Some(format!("hwnd:{h}")),
        }
    }

    /// Identité stable d'un élément (pour conserver les animations entre deux reconstructions).
    pub fn identity(&self) -> String {
        match self.kind {
            Kind::App => match self.pin {
                Some(_) => format!("pin:{}", self.launch.to_lowercase()),
                None => format!("run:{}", self.windows.first().map(|w| w.exe.clone()).unwrap_or_default()),
            },
            k => format!("{k:?}"),
        }
    }
}

fn file_name(p: &str) -> String {
    p.rsplit(['\\', '/']).next().unwrap_or(p).to_lowercase()
}

/// Construit la liste des éléments. `resolve` développe un chemin épinglé en exécutable réel
/// (variables d'environnement, cible des raccourcis .lnk). `media` : icône de l'appli qui joue
/// un média, s'il y en a un.
pub fn build(config: &Config, windows: &[WindowInfo], media: Option<&str>, resolve: &mut dyn FnMut(&str) -> String) -> Vec<Item> {
    let d = &config.dock;
    let mut out = Vec::new();
    if d.show_start_button {
        out.push(Item::button(Kind::Start, "Démarrer"));
    }

    // Fenêtres regroupées par exécutable, dans l'ordre d'apparition.
    let mut groups: Vec<(String, Vec<WindowInfo>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for w in windows {
        let key = if w.exe.is_empty() { format!("hwnd:{}", w.hwnd) } else { w.exe.clone() };
        match index.get(&key) {
            Some(&i) => groups[i].1.push(w.clone()),
            None => {
                index.insert(key.clone(), groups.len());
                groups.push((key, vec![w.clone()]));
            }
        }
    }
    let mut used = vec![false; groups.len()];

    for (i, pin) in config.pinned.iter().enumerate() {
        let launch = resolve(&pin.path);
        let exe = launch.to_lowercase();
        let fname = file_name(&exe);
        // Correspondance exacte du chemin, sinon même nom de fichier (System32 / SysWOW64…).
        let g = groups.iter().position(|(k, _)| *k == exe).or_else(|| groups.iter().position(|(k, _)| !k.starts_with("hwnd:") && file_name(k) == fname));
        let wins = match g {
            Some(g) if !used[g] => {
                used[g] = true;
                groups[g].1.clone()
            }
            _ => Vec::new(),
        };
        let icon_path = pin.icon.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| pin.path.clone());
        out.push(Item {
            kind: Kind::App,
            name: if pin.name.is_empty() { fname.trim_end_matches(".exe").to_string() } else { pin.name.clone() },
            launch: launch.clone(),
            args: pin.args.clone(),
            icon: IconSrc::Path(resolve_icon_path(&icon_path, resolve)),
            pin: Some(i),
            windows: wins,
        });
    }

    if d.show_running {
        for (g, (key, wins)) in groups.iter().enumerate() {
            if used[g] {
                continue;
            }
            let first = &wins[0];
            let icon = if key.starts_with("hwnd:") || first.exe.ends_with("applicationframehost.exe") {
                IconSrc::Window(first.hwnd)
            } else {
                IconSrc::Path(first.exe.clone())
            };
            out.push(Item {
                kind: Kind::App,
                name: first.title.clone(),
                launch: if key.starts_with("hwnd:") { String::new() } else { first.exe.clone() },
                args: String::new(),
                icon,
                pin: None,
                windows: wins.clone(),
            });
        }
    }

    // Pleine largeur : les applications suivent l'alignement choisi, l'horloge va au bord droit.
    if d.full_width {
        if d.align != Align::Left {
            out.insert(0, Item::button(Kind::Spacer, ""));
        }
        if d.align != Align::Right {
            out.push(Item::button(Kind::Spacer, ""));
        }
    }
    // shortcut: pas de lecteur sur un bord vertical (trop étroit pour les boutons), à revoir
    // si quelqu'un place la barre à gauche ou à droite.
    if let Some(icon) = media.filter(|_| d.media_player && !d.edge.is_vertical()) {
        let mut it = Item::button(Kind::Media, "Lecteur");
        it.icon = IconSrc::Path(icon.to_string());
        out.push(it);
    }
    if d.tray {
        out.push(Item::button(Kind::Tray, "Icônes cachées"));
    }
    if d.show_clock || d.show_settings_button {
        out.push(Item::button(Kind::Separator, ""));
    }
    if d.show_clock {
        out.push(Item::button(Kind::Clock, "Date et heure"));
    }
    if d.show_settings_button {
        out.push(Item::button(Kind::Settings, "Paramètres de Prisme"));
    }
    out
}

/// L'icône d'un raccourci se lit sur le raccourci lui-même ; celle d'un exécutable sur
/// le chemin développé.
fn resolve_icon_path(p: &str, resolve: &mut dyn FnMut(&str) -> String) -> String {
    if p.to_lowercase().ends_with(".lnk") { prisme_win::shell::expand(p) } else { resolve(p) }
}
