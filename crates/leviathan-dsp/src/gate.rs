//! A noise gate with hysteresis and hold, for silencing hiss and hum between notes.

use crate::util::db_to_gain;

/// Opens when the signal rises above a threshold and closes, after a hold time, once it falls
/// a few dB below it. Feed it the signal to listen to and multiply your audio by the gain it
/// returns.
#[derive(Clone, Debug)]
pub struct NoiseGate {
    open_level: f32,
    close_level: f32,
    env: f32,
    env_decay: f32,
    attack: f32,
    release: f32,
    hold_samples: u32,
    hold_left: u32,
    open: bool,
    gain: f32,
    enabled: bool,
}

impl Default for NoiseGate {
    fn default() -> Self {
        let mut g = Self {
            open_level: 0.0,
            close_level: 0.0,
            env: 0.0,
            env_decay: 0.0,
            attack: 0.0,
            release: 0.0,
            hold_samples: 0,
            hold_left: 0,
            open: false,
            gain: 1.0,
            enabled: true,
        };
        g.configure(48000.0, -60.0, 6.0, 1.0, 50.0, 80.0);
        g
    }
}

fn coef(sample_rate: f32, ms: f32) -> f32 {
    1.0 - (-1.0 / (sample_rate * ms.max(0.01) / 1000.0)).exp()
}

impl NoiseGate {
    /// Sets the gate up. `threshold_db` opens it, and it closes once the level falls
    /// `hysteresis_db` below that. Times are in milliseconds.
    pub fn configure(
        &mut self,
        sample_rate: f32,
        threshold_db: f32,
        hysteresis_db: f32,
        attack_ms: f32,
        hold_ms: f32,
        release_ms: f32,
    ) {
        self.set_threshold(threshold_db, hysteresis_db);
        self.env_decay = (-1.0 / (sample_rate * 0.010)).exp();
        self.attack = coef(sample_rate, attack_ms);
        self.release = coef(sample_rate, release_ms);
        self.hold_samples = (sample_rate * hold_ms / 1000.0) as u32;
    }

    /// Changes just the threshold, which is cheap enough to do every block.
    pub fn set_threshold(&mut self, threshold_db: f32, hysteresis_db: f32) {
        self.open_level = db_to_gain(threshold_db);
        self.close_level = db_to_gain(threshold_db - hysteresis_db.max(0.0));
    }

    /// Turns the gate on or off. While off it always returns a gain of 1.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
        self.open = false;
        self.hold_left = 0;
        self.gain = if self.enabled { 0.0 } else { 1.0 };
    }

    /// True while the gate is letting sound through.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Listens to one sample of `sidechain` and returns the gain to apply to the audio.
    #[inline]
    pub fn next_gain(&mut self, sidechain: f32) -> f32 {
        if !self.enabled {
            self.gain = 1.0;
            return 1.0;
        }
        let level = sidechain.abs();
        self.env = if level > self.env {
            level
        } else {
            self.env * self.env_decay
        };
        if self.env >= self.open_level {
            self.open = true;
            self.hold_left = self.hold_samples;
        } else if self.open && self.env < self.close_level {
            if self.hold_left > 0 {
                self.hold_left -= 1;
            } else {
                self.open = false;
            }
        }
        let (target, speed) = if self.open {
            (1.0, self.attack)
        } else {
            (0.0, self.release)
        };
        self.gain += (target - self.gain) * speed;
        self.gain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_on_signal_and_closes_on_silence() {
        let mut g = NoiseGate::default();
        g.configure(48000.0, -40.0, 6.0, 1.0, 20.0, 30.0);
        g.reset();
        for _ in 0..4800 {
            g.next_gain(0.001); // -60 dB: stays shut
        }
        assert!(!g.is_open());
        let mut gain = 0.0;
        for i in 0..4800 {
            gain = g.next_gain(0.5 * ((i as f32) * 0.1).sin().signum());
        }
        assert!(g.is_open() && gain > 0.99);
        for _ in 0..48000 {
            gain = g.next_gain(0.0);
        }
        assert!(!g.is_open() && gain < 1e-3);
    }

    #[test]
    fn disabled_gate_passes_everything() {
        let mut g = NoiseGate::default();
        g.set_enabled(false);
        assert_eq!(g.next_gain(0.0), 1.0);
    }
}
