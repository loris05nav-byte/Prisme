//! Moteur de rendu de Prisme.
//!
//! Choix techniques (voir docs/TECHNIQUE.md) :
//! - Direct3D 11 + DirectComposition : surface transparente par fenêtre, composée par DWM sur le GPU ;
//! - Direct2D / DirectWrite pour le dessin vectoriel et le texte, accélérés par le GPU ;
//! - le flou d'arrière-plan est délégué au compositeur Windows (voir `prisme_win::accent`),
//!   ce qui évite toute capture d'écran ;
//! - aucun rendu continu : une image n'est produite que lorsqu'une valeur change.
#![cfg(windows)]

pub mod gpu;
pub mod paint;
pub mod surface;

pub use gpu::{Gpu, IconCache};
pub use paint::*;
pub use surface::Surface;
