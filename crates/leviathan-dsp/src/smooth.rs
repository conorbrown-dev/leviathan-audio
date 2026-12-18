//! Parameter smoothing, so knob moves don't click.

/// Moves linearly from its current value to a target over a fixed time.
#[derive(Clone, Debug)]
pub struct Smoother {
    current: f32,
    target: f32,
    step: f32,
    remaining: u32,
    ramp_samples: u32,
}

impl Smoother {
    /// Creates a smoother that starts settled at `value`.
    pub fn new(value: f32) -> Self {
        Self {
            current: value,
            target: value,
            step: 0.0,
            remaining: 0,
            ramp_samples: 1,
        }
    }

    /// Sets how long a change takes, from the sample rate and a time in milliseconds.
    pub fn set_ramp(&mut self, sample_rate: f32, ms: f32) {
        self.ramp_samples = ((sample_rate * ms / 1000.0).round() as u32).max(1);
    }

    /// Starts moving toward `target`. Calling it again with the same target changes nothing.
    pub fn set_target(&mut self, target: f32) {
        if target == self.target {
            return;
        }
        self.target = target;
        self.remaining = self.ramp_samples;
        self.step = (target - self.current) / self.ramp_samples as f32;
    }

    /// Jumps straight to `value` with no ramp.
    pub fn reset(&mut self, value: f32) {
        self.current = value;
        self.target = value;
        self.remaining = 0;
        self.step = 0.0;
    }

    /// Returns the next value of the ramp.
    #[inline]
    pub fn next_value(&mut self) -> f32 {
        if self.remaining > 0 {
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current = self.target;
            } else {
                self.current += self.step;
            }
        }
        self.current
    }

    /// Advances the ramp by `n` samples at once and returns the value reached.
    pub fn skip(&mut self, n: u32) -> f32 {
        if n >= self.remaining {
            self.remaining = 0;
            self.current = self.target;
        } else {
            self.remaining -= n;
            self.current += self.step * n as f32;
        }
        self.current
    }

    /// True while a ramp is still moving.
    pub fn is_smoothing(&self) -> bool {
        self.remaining > 0
    }

    /// The value the ramp is heading to.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// The value it is at now.
    pub fn current(&self) -> f32 {
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaches_target_exactly() {
        let mut s = Smoother::new(0.0);
        s.set_ramp(1000.0, 10.0);
        s.set_target(1.0);
        let vals: Vec<f32> = (0..10).map(|_| s.next_value()).collect();
        assert!((vals[0] - 0.1).abs() < 1e-6);
        assert_eq!(vals[9], 1.0);
        assert_eq!(s.next_value(), 1.0);
        assert!(!s.is_smoothing());
    }

    #[test]
    fn skip_matches_stepping() {
        let mut a = Smoother::new(0.0);
        let mut b = Smoother::new(0.0);
        a.set_ramp(48000.0, 5.0);
        b.set_ramp(48000.0, 5.0);
        a.set_target(2.0);
        b.set_target(2.0);
        for _ in 0..100 {
            a.next_value();
        }
        assert!((b.skip(100) - a.current()).abs() < 1e-4);
    }
}
