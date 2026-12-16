//! Prisme — cœur indépendant de la plateforme.
//!
//! Tout ce qui ne dépend pas de Windows vit ici pour être testé sur n'importe quelle machine :
//! modèle de configuration, thèmes, profils, stockage atomique, géométrie du dock et animations.

pub mod anim;
pub mod color;
pub mod config;
pub mod date;
pub mod layout;
pub mod store;
pub mod theme;

pub use color::Rgba;
pub use config::*;

/// Nom affiché du logiciel.
pub const APP_NAME: &str = "Prisme";
/// Version du logiciel (identique pour tous les composants).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
