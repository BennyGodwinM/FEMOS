//! Animation: the factor applied to the deformation at each frame, and the
//! play / pause / step state.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Swing {
    /// Both ways: a full sine wave, as a mode shape vibrates.
    #[default]
    Full,
    /// From the undeformed shape to the result and back.
    Half,
}

impl Swing {
    pub const ALL: [Swing; 2] = [Swing::Full, Swing::Half];
    pub fn label(self) -> &'static str {
        match self {
            Swing::Full => "Both directions",
            Swing::Half => "Zero to result",
        }
    }
}

/// The multiplier of the deflection in each of `frames` frames.
pub fn factors(frames: u32, swing: Swing) -> Vec<f32> {
    let n = frames.max(2);
    let turn = match swing {
        Swing::Full => std::f32::consts::TAU,
        Swing::Half => std::f32::consts::PI,
    };
    (0..n).map(|k| (turn * k as f32 / n as f32).sin()).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    /// Not animating.
    #[default]
    Off,
    /// One output set swung as a sine wave.
    Single,
    /// The output sets one after another.
    Sets,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Player {
    pub mode: Mode,
    pub playing: bool,
    pub frame: usize,
    /// Time not yet turned into frames, seconds.
    waiting: f32,
}

impl Player {
    pub fn active(&self) -> bool {
        self.mode != Mode::Off
    }

    pub fn start(&mut self, mode: Mode) {
        *self = Player {
            mode,
            playing: true,
            frame: 0,
            waiting: 0.0,
        };
    }

    pub fn stop(&mut self) {
        *self = Player::default();
    }

    /// Moves on by the frames due after `dt` seconds. True when the frame changed.
    pub fn advance(&mut self, dt: f32, fps: f32, len: usize) -> bool {
        if !self.playing || len == 0 || !(dt.is_finite() && fps.is_finite() && fps > 0.0) {
            return false;
        }
        // A stall (a dragged window) must not be replayed.
        self.waiting += dt.clamp(0.0, 0.5);
        let due = (self.waiting * fps).floor();
        if due < 1.0 {
            return false;
        }
        self.waiting -= due / fps;
        let before = self.frame;
        self.frame = (self.frame + due as usize) % len;
        self.frame != before
    }

    /// Pauses and moves by `by` frames, wrapping round.
    pub fn step(&mut self, by: i32, len: usize) {
        self.playing = false;
        if len > 0 {
            let len = i64::try_from(len).unwrap_or(i64::MAX);
            self.frame = (self.frame as i64 + i64::from(by)).rem_euclid(len) as usize;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_factors_follow_a_sine() {
        let f = factors(8, Swing::Full);
        assert_eq!(f.len(), 8);
        assert!(f[0].abs() < 1e-6 && (f[2] - 1.0).abs() < 1e-6 && (f[6] + 1.0).abs() < 1e-6);
        let h = factors(8, Swing::Half);
        assert!(h[0] == 0.0 && (h[4] - 1.0).abs() < 1e-6 && h.iter().all(|x| *x >= 0.0));
        assert_eq!(factors(0, Swing::Full).len(), 2);
    }

    #[test]
    fn playing_advances_and_stepping_wraps_and_pauses() {
        let mut p = Player::default();
        p.start(Mode::Single);
        assert!(!p.advance(0.01, 10.0, 8));
        assert!(p.advance(0.1, 10.0, 8) && p.frame == 1);
        assert!(!p.advance(f32::NAN, 10.0, 8) && !p.advance(1.0, 10.0, 0));
        p.step(-2, 8);
        assert!(p.frame == 7 && !p.playing && !p.advance(1.0, 10.0, 8));
        p.stop();
        assert!(!p.active());
    }
}
