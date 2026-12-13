//! Géométrie du dock : position et taille de chaque élément selon le survol.
//! Calcul en pixels logiques le long de l'axe principal (horizontal pour un dock en bas ou en haut).

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slot {
    /// Icône d'application : grossit au survol.
    Icon,
    /// Séparateur fin.
    Separator,
    /// Zone fixe (horloge…) de longueur donnée.
    Fixed(f32),
    /// Espace extensible : se partage ce qui reste pour atteindre `Params::target`.
    Flex,
}

#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub icon: f32,
    pub spacing: f32,
    pub padding: f32,
    pub magnification: f32,
    /// Longueur totale visée (barre pleine largeur) ; 0 = pas de cible, les `Flex` sont vides.
    pub target: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// Début de l'élément depuis le début de la barre.
    pub start: f32,
    /// Longueur le long de l'axe principal.
    pub len: f32,
    /// Facteur d'agrandissement (1 = normal).
    pub scale: f32,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub items: Vec<Placed>,
    /// Longueur totale de la barre, marges comprises.
    pub length: f32,
    /// Épaisseur de la barre (hors agrandissement).
    pub thickness: f32,
}

pub const SEPARATOR: f32 = 1.0;

/// Facteur d'agrandissement d'une icône dont le centre est à `distance` du curseur.
pub fn magnify(distance: f32, icon: f32, magnification: f32) -> f32 {
    if magnification <= 1.0 {
        return 1.0;
    }
    let sigma = icon * 1.25;
    let x = distance / sigma;
    1.0 + (magnification - 1.0) * (-(x * x)).exp()
}

/// Place les éléments. `cursor` = position du curseur le long de l'axe, mesurée dans la barre
/// au repos (sans agrandissement), `None` si la souris est ailleurs.
/// `influence` (0..=1) permet d'animer l'entrée et la sortie de l'agrandissement.
pub fn compute(slots: &[Slot], p: &Params, cursor: Option<f32>, influence: f32) -> Layout {
    let base = rest_positions(slots, p);
    let sized: Vec<(f32, f32)> = slots
        .iter()
        .zip(&base)
        .map(|(slot, (rest_start, rest_len))| match slot {
            Slot::Icon => {
                let s = match cursor {
                    Some(c) => {
                        let center = rest_start + rest_len / 2.0;
                        1.0 + (magnify((c - center).abs(), p.icon, p.magnification) - 1.0) * influence.clamp(0.0, 1.0)
                    }
                    None => 1.0,
                };
                (p.icon * s, s)
            }
            Slot::Separator => (SEPARATOR, 1.0),
            Slot::Fixed(l) => (*l, 1.0),
            Slot::Flex => (0.0, 1.0),
        })
        .collect();
    let flex = flex_len(slots, &sized.iter().map(|s| s.0).collect::<Vec<_>>(), p);
    let mut items = Vec::with_capacity(slots.len());
    let mut pos = p.padding;
    for (slot, (len, scale)) in slots.iter().zip(sized) {
        let len = if *slot == Slot::Flex { flex } else { len };
        items.push(Placed { start: pos, len, scale });
        pos += len + p.spacing;
    }
    let length = if slots.is_empty() { p.padding * 2.0 } else { pos - p.spacing + p.padding };
    Layout { items, length, thickness: p.icon + p.padding * 2.0 }
}

/// Longueur de chaque `Flex` : ce qui manque pour atteindre la cible, partagé également.
fn flex_len(slots: &[Slot], lens: &[f32], p: &Params) -> f32 {
    let n = slots.iter().filter(|s| **s == Slot::Flex).count();
    if n == 0 || p.target <= 0.0 {
        return 0.0;
    }
    let used: f32 = lens.iter().sum::<f32>() + p.spacing * (slots.len() as f32 - 1.0) + p.padding * 2.0;
    ((p.target - used) / n as f32).max(0.0)
}

fn rest_positions(slots: &[Slot], p: &Params) -> Vec<(f32, f32)> {
    let lens: Vec<f32> = slots
        .iter()
        .map(|s| match s {
            Slot::Icon => p.icon,
            Slot::Separator => SEPARATOR,
            Slot::Fixed(l) => *l,
            Slot::Flex => 0.0,
        })
        .collect();
    let flex = flex_len(slots, &lens, p);
    let mut pos = p.padding;
    slots
        .iter()
        .zip(lens)
        .map(|(s, len)| {
            let len = if *s == Slot::Flex { flex } else { len };
            let r = (pos, len);
            pos += len + p.spacing;
            r
        })
        .collect()
}

/// Glisser-déposer : position d'arrivée de l'épinglé `p` quand l'épinglé `dragged` est retiré
/// puis réinséré avant l'emplacement `slot` (indices d'origine, `slot` dans `0..=n`).
/// Pour `p == dragged`, renvoie sa place finale.
pub fn reorder_index(p: usize, dragged: usize, slot: usize) -> usize {
    let target = if slot > dragged { slot - 1 } else { slot };
    if p == dragged {
        return target;
    }
    let q = if p > dragged { p - 1 } else { p };
    if q >= target { q + 1 } else { q }
}

/// Longueur de la barre au repos.
pub fn rest_length(slots: &[Slot], p: &Params) -> f32 {
    compute(slots, p, None, 0.0).length
}

/// Indice de l'élément sous `pos` (axe principal, coordonnées de la mise en page donnée).
pub fn hit(layout: &Layout, pos: f32) -> Option<usize> {
    layout.items.iter().position(|it| pos >= it.start && pos < it.start + it.len)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> Params {
        Params { icon: 40.0, spacing: 8.0, padding: 10.0, magnification: 2.0, target: 0.0 }
    }

    #[test]
    fn reorder_moves_neighbours_aside() {
        // [A B C D], on prend B (1) et on le lâche avant D (3) : [A C B D].
        assert_eq!(reorder_index(0, 1, 3), 0);
        assert_eq!(reorder_index(2, 1, 3), 1);
        assert_eq!(reorder_index(1, 1, 3), 2);
        assert_eq!(reorder_index(3, 1, 3), 3);
        // On prend D (3) et on le lâche au début : [D A B C].
        assert_eq!(reorder_index(0, 3, 0), 1);
        assert_eq!(reorder_index(3, 3, 0), 0);
        // Lâché à sa propre place : rien ne bouge.
        assert!((0..4).all(|p| reorder_index(p, 2, 2) == p && reorder_index(p, 2, 3) == p));
    }

    #[test]
    fn flex_fills_to_target_even_when_magnified() {
        let p = Params { target: 1000.0, ..params() };
        let slots = [Slot::Icon, Slot::Icon, Slot::Flex, Slot::Fixed(60.0)];
        let rest = compute(&slots, &p, None, 0.0);
        assert_eq!(rest.length, 1000.0);
        assert_eq!(rest.items[3].start + 60.0 + 10.0, 1000.0); // horloge collée à droite
        let hover = compute(&slots, &p, Some(30.0), 1.0);
        assert!((hover.length - 1000.0).abs() < 1e-3);
        assert!(hover.items[2].len < rest.items[2].len);
        // Sans cible, un Flex est vide.
        assert_eq!(compute(&slots, &params(), None, 0.0).items[2].len, 0.0);
    }

    #[test]
    fn rest_layout_is_regular() {
        let l = compute(&[Slot::Icon, Slot::Icon, Slot::Icon], &params(), None, 1.0);
        assert_eq!(l.length, 10.0 + 40.0 * 3.0 + 8.0 * 2.0 + 10.0);
        assert_eq!(l.items[1].start, 58.0);
        assert_eq!(l.thickness, 60.0);
    }

    #[test]
    fn hovered_icon_is_biggest() {
        let slots = [Slot::Icon; 5];
        let l = compute(&slots, &params(), Some(10.0 + 2.0 * 48.0 + 20.0), 1.0);
        assert!((l.items[2].scale - 2.0).abs() < 1e-4);
        assert!(l.items[1].scale > 1.0 && l.items[1].scale < 2.0);
        assert!((l.items[1].scale - l.items[3].scale).abs() < 1e-4);
        assert!(l.items[0].scale < l.items[1].scale);
    }

    #[test]
    fn magnification_off_keeps_sizes() {
        let p = Params { magnification: 1.0, ..params() };
        let l = compute(&[Slot::Icon; 3], &p, Some(50.0), 1.0);
        assert!(l.items.iter().all(|i| i.scale == 1.0));
    }

    #[test]
    fn hit_testing() {
        let l = compute(&[Slot::Icon, Slot::Separator, Slot::Fixed(60.0)], &params(), None, 0.0);
        assert_eq!(hit(&l, 12.0), Some(0));
        assert_eq!(hit(&l, 53.0), None); // dans l'espacement
        assert_eq!(hit(&l, l.items[2].start + 1.0), Some(2));
    }
}
