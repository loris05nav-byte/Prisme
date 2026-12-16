//! Animations indépendantes de la fréquence d'image : lissage exponentiel vers une cible.
//! Une valeur « au repos » ne demande plus aucune image : c'est ce qui permet au dock
//! de ne rien dessiner (0 % CPU) quand rien ne bouge.

#[derive(Clone, Copy, Debug)]
pub struct Smooth {
    pub value: f32,
    pub target: f32,
    /// Raideur : plus elle est grande, plus la valeur rejoint vite sa cible.
    pub stiffness: f32,
}

impl Smooth {
    pub const fn new(v: f32, stiffness: f32) -> Self {
        Self { value: v, target: v, stiffness }
    }

    pub fn set(&mut self, target: f32) {
        self.target = target;
    }

    pub fn jump(&mut self, v: f32) {
        self.value = v;
        self.target = v;
    }

    /// Avance de `dt` secondes. Renvoie `true` tant que la valeur bouge encore.
    pub fn step(&mut self, dt: f32, speed: f32) -> bool {
        let diff = self.target - self.value;
        if diff.abs() < 0.001 {
            self.value = self.target;
            return false;
        }
        let k = 1.0 - (-dt.max(0.0) * self.stiffness * speed).exp();
        self.value += diff * k;
        true
    }

    pub fn settled(&self) -> bool {
        (self.target - self.value).abs() < 0.001
    }
}

/// Ressort amorti : rejoint sa cible avec un léger rebond (survol, appui des icônes).
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub const fn new(v: f32, stiffness: f32, damping: f32) -> Self {
        Self { value: v, velocity: 0.0, target: v, stiffness, damping }
    }

    pub fn set(&mut self, target: f32) {
        self.target = target;
    }

    /// Avance de `dt` secondes (par petits pas, stable à toute fréquence). `true` tant que ça bouge.
    pub fn step(&mut self, dt: f32, speed: f32) -> bool {
        if self.settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let mut left = (dt * speed).clamp(0.0, 0.25);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            let acc = self.stiffness * (self.target - self.value) - self.damping * self.velocity;
            self.velocity += acc * h;
            self.value += self.velocity * h;
            left -= h;
        }
        true
    }

    pub fn settled(&self) -> bool {
        (self.target - self.value).abs() < 0.001 && self.velocity.abs() < 0.01
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_overshoots_then_settles() {
        let mut s = Spring::new(0.0, 320.0, 22.0);
        s.set(1.0);
        let (mut peak, mut frames) = (0.0f32, 0);
        while s.step(1.0 / 60.0, 1.0) {
            peak = peak.max(s.value);
            frames += 1;
            assert!(frames < 300, "ne se pose pas");
        }
        assert!(peak > 1.0, "pas de rebond");
        assert_eq!(s.value, 1.0);
    }

    #[test]
    fn converges_and_settles() {
        let mut s = Smooth::new(0.0, 12.0);
        s.set(1.0);
        let mut frames = 0;
        while s.step(1.0 / 60.0, 1.0) {
            frames += 1;
            assert!(frames < 200, "ne converge pas");
        }
        assert_eq!(s.value, 1.0);
        assert!(s.settled());
    }

    #[test]
    fn frame_rate_independent() {
        let mut a = Smooth::new(0.0, 10.0);
        let mut b = Smooth::new(0.0, 10.0);
        a.set(1.0);
        b.set(1.0);
        for _ in 0..30 {
            a.step(1.0 / 30.0, 1.0);
        }
        for _ in 0..120 {
            b.step(1.0 / 120.0, 1.0);
        }
        assert!((a.value - b.value).abs() < 1e-3);
    }
}
