//! Intégration Windows de Prisme.
//!
//! Règles de sécurité appliquées partout dans ce module :
//! - aucune injection de code, aucun hook global installé dans d'autres processus
//!   (les crochets d'événements sont « hors contexte », et celui de Win+A s'exécute dans Prisme) ;
//! - aucune lecture ni écriture de la mémoire d'un autre processus ;
//! - aucun droit administrateur requis ;
//! - toute modification de la barre des tâches Windows est mémorisée sur disque
//!   avant d'être appliquée, pour pouvoir être annulée même après un plantage.
#![cfg(windows)]

pub mod accent;
pub mod appbar;
pub mod autostart;
pub mod capture;
pub mod fullscreen;
pub mod hotkey;
pub mod icons;
pub mod media;
pub mod monitors;
pub mod notify_icons;
pub mod paths;
pub mod process;
pub mod quick;
pub mod shell;
pub mod taskbar;
pub mod update;
pub mod util;
pub mod volume;
pub mod windows_list;
