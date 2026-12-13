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

#[cfg(test)]
mod tests {
    use super::*;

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
