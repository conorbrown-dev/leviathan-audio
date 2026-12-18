//! First-order filters: gentle tone shaping, DC removal and envelope smoothing.

use crate::util::flush;
use std::f64::consts::PI;

/// First-order low-pass (6 dB per octave), made with the matched-pole method.
#[derive(Clone, Debug, Default)]
pub struct OnePoleLowPass {
    a: f64,
    z: f64,
}

impl OnePoleLowPass {
    pub fn new(sample_rate: f64, freq: f64) -> Self {
        let mut f = Self::default();
        f.set_freq(sample_rate, freq);
        f
    }

    pub fn set_freq(&mut self, sample_rate: f64, freq: f64) {
        self.a = (-2.0 * PI * freq.max(0.0) / sample_rate).exp();
    }

    pub fn reset(&mut self) {
        self.z = 0.0;
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32) -> f32 {
        self.z = flush(x as f64 + self.a * (self.z - x as f64));
        self.z as f32
    }
}

/// First-order high-pass (6 dB per octave): the input minus a one-pole low-pass of itself.
#[derive(Clone, Debug, Default)]
pub struct OnePoleHighPass {
    lp: OnePoleLowPass,
}

impl OnePoleHighPass {
    pub fn new(sample_rate: f64, freq: f64) -> Self {
        Self {
            lp: OnePoleLowPass::new(sample_rate, freq),
        }
    }

    pub fn set_freq(&mut self, sample_rate: f64, freq: f64) {
        self.lp.set_freq(sample_rate, freq);
    }

    pub fn reset(&mut self) {
        self.lp.reset();
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32) -> f32 {
        x - self.lp.process_sample(x)
    }
}

/// Removes any constant offset, which asymmetric clipping creates. The corner sits near 10 Hz.
#[derive(Clone, Debug)]
pub struct DcBlocker {
    r: f64,
    x1: f64,
    y1: f64,
}

impl Default for DcBlocker {
    fn default() -> Self {
        Self::new(48000.0)
    }
}

impl DcBlocker {
    pub fn new(sample_rate: f64) -> Self {
        let mut d = Self {
            r: 0.0,
            x1: 0.0,
            y1: 0.0,
        };
        d.set_sample_rate(sample_rate);
        d
    }

    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        self.r = (-2.0 * PI * 10.0 / sample_rate).exp();
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32) -> f32 {
        let x = x as f64;
        let y = flush(x - self.x1 + self.r * self.y1);
        self.x1 = x;
        self.y1 = y;
        y as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dc_blocker_removes_offset() {
        let mut d = DcBlocker::new(48000.0);
        let mut y = 0.0;
        for _ in 0..48000 {
            y = d.process_sample(0.5);
        }
        assert!(y.abs() < 1e-3);
    }

    #[test]
    fn low_pass_settles_to_input() {
        let mut f = OnePoleLowPass::new(48000.0, 100.0);
        let mut y = 0.0;
        for _ in 0..48000 {
            y = f.process_sample(1.0);
        }
        assert!((y - 1.0).abs() < 1e-4);
        let mut h = OnePoleHighPass::new(48000.0, 100.0);
        for _ in 0..48000 {
            y = h.process_sample(1.0);
        }
        assert!(y.abs() < 1e-4);
    }
}
