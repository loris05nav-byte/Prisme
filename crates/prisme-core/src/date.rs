//! Calcul de calendrier (grégorien), pour le calendrier de l'horloge.

pub fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Nombre de jours du mois `m` (1..=12).
pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Jour de la semaine, 0 = dimanche (méthode de Sakamoto).
pub fn weekday(y: i32, m: u32, d: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    (y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + T[(m as usize - 1) % 12] + d as i32).rem_euclid(7) as u32
}

/// Mois décalé de `k` mois (négatif : en arrière).
pub fn add_months(y: i32, m: u32, k: i32) -> (i32, u32) {
    let i = y * 12 + (m as i32 - 1) + k;
    (i.div_euclid(12), (i.rem_euclid(12) + 1) as u32)
}

/// Les 42 cases (6 semaines) affichées pour un mois : (année, mois, jour).
pub fn grid(y: i32, m: u32, monday_first: bool) -> Vec<(i32, u32, u32)> {
    let first = weekday(y, m, 1);
    let lead = if monday_first { (first + 6) % 7 } else { first };
    let (py, pm) = add_months(y, m, -1);
    let (ny, nm) = add_months(y, m, 1);
    let (dim, pdim) = (days_in_month(y, m), days_in_month(py, pm));
    (0..42)
        .map(|k| {
            let d = k - lead as i32 + 1;
            if d < 1 {
                (py, pm, (pdim as i32 + d) as u32)
            } else if d as u32 > dim {
                (ny, nm, d as u32 - dim)
            } else {
                (y, m, d as u32)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_days() {
        assert_eq!(weekday(2026, 12, 14), 1); // lundi
        assert_eq!(weekday(2000, 1, 1), 6); // samedi
        assert_eq!(weekday(2024, 2, 29), 4); // jeudi
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(add_months(2026, 1, -1), (2025, 12));
        assert_eq!(add_months(2026, 12, 1), (2027, 1));
    }

    #[test]
    fn grid_starts_on_the_right_day() {
        // Décembre 2026 commence un mardi : lundi 30 novembre en tête de grille.
        let g = grid(2026, 12, true);
        assert_eq!(g[0], (2026, 11, 30));
        assert_eq!(g[1], (2026, 12, 1));
        assert_eq!(g[31], (2026, 12, 31));
        assert_eq!(g[32], (2027, 1, 1));
        let s = grid(2026, 12, false);
        assert_eq!(s[0], (2026, 11, 29));
        assert_eq!(s.len(), 42);
    }
}
