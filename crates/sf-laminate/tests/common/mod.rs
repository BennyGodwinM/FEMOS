#![allow(dead_code)]
use sf_laminate::*;

pub fn close(a: f64, b: f64, rel: f64) {
    let scale = a.abs().max(b.abs()).max(1e-300);
    assert!(
        (a - b).abs() <= rel * scale,
        "{a} != {b} (rel {})",
        (a - b).abs() / scale
    );
}

pub fn near(a: f64, b: f64, abs: f64) {
    assert!((a - b).abs() <= abs, "{a} != {b} within {abs}");
}

/// A typical carbon/epoxy ply (MPa).
pub fn carbon() -> Lamina {
    Lamina {
        e1: 140_000.0,
        e2: 10_000.0,
        nu12: 0.3,
        g12: 5_000.0,
        g13: Some(5_000.0),
        g23: Some(3_500.0),
        alpha: [-0.3e-6, 28e-6],
    }
}

pub fn strengths() -> Strengths {
    Strengths::new(2000.0, 1500.0, 60.0, 200.0, 90.0)
}

pub fn ply(lamina: Lamina, thickness: f64, angle: f64) -> PlyDef {
    PlyDef {
        lamina,
        strengths: Some(strengths()),
        thickness,
        angle,
    }
}

pub fn stack(angles: &[f64], t: f64) -> Laminate {
    let plies: Vec<PlyDef> = angles.iter().map(|&a| ply(carbon(), t, a)).collect();
    Laminate::new(&plies, None).unwrap()
}

/// Deterministic pseudo random numbers in [0, 1).
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }

    pub fn three(&mut self, s: f64) -> [f64; 3] {
        [self.range(-s, s), self.range(-s, s), self.range(-s, s)]
    }

    /// An arbitrary, generally unsymmetric, hybrid stack with an offset reference plane.
    pub fn laminate(&mut self) -> Laminate {
        let n = 1 + (self.next() * 8.0) as usize;
        let plies: Vec<PlyDef> = (0..n)
            .map(|_| {
                let lam = if self.next() < 0.2 {
                    Lamina::isotropic(70_000.0, 0.33, 23e-6)
                } else {
                    carbon()
                };
                ply(lam, self.range(0.05, 0.6), self.range(-90.0, 90.0))
            })
            .collect();
        let z0 = if self.next() < 0.5 {
            None
        } else {
            Some(self.range(-2.0, 0.5))
        };
        Laminate::new(&plies, z0).unwrap()
    }
}
