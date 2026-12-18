//! A delay line with fractional reads, the building block for delay, chorus and reverb.

/// A ring buffer that remembers the last `capacity` samples.
#[derive(Clone, Debug)]
pub struct DelayLine {
    buf: Vec<f32>,
    pos: usize,
}

impl DelayLine {
    /// Creates a delay line that can delay by up to `max_delay` samples. Allocates.
    pub fn new(max_delay: usize) -> Self {
        Self {
            buf: vec![0.0; max_delay + 4],
            pos: 0,
        }
    }

    /// The longest delay it can read, in samples.
    pub fn max_delay(&self) -> usize {
        self.buf.len() - 4
    }

    pub fn reset(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.pos = 0;
    }

    /// Adds the newest sample.
    #[inline]
    pub fn push(&mut self, x: f32) {
        self.pos = (self.pos + 1) % self.buf.len();
        self.buf[self.pos] = x;
    }

    #[inline]
    fn at(&self, delay: usize) -> f32 {
        let len = self.buf.len();
        self.buf[(self.pos + len - delay % len) % len]
    }

    /// Reads the sample from `delay` whole samples ago (0 is the newest).
    #[inline]
    pub fn read(&self, delay: usize) -> f32 {
        self.at(delay.min(self.max_delay()))
    }

    /// Reads between samples with cubic (Hermite) interpolation, for smooth modulated delays.
    #[inline]
    pub fn read_frac(&self, delay: f32) -> f32 {
        let delay = delay.clamp(1.0, (self.max_delay() - 2) as f32);
        let d = delay.floor() as usize;
        let t = delay - d as f32;
        let (xm1, x0, x1, x2) = (self.at(d - 1), self.at(d), self.at(d + 1), self.at(d + 2));
        let c0 = x0;
        let c1 = 0.5 * (x1 - xm1);
        let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
        ((c3 * t + c2) * t + c1) * t + c0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_and_fractional_reads() {
        let mut d = DelayLine::new(100);
        for i in 0..50 {
            d.push(i as f32);
        }
        assert_eq!(d.read(0), 49.0);
        assert_eq!(d.read(10), 39.0);
        // A ramp interpolates exactly.
        assert!((d.read_frac(10.25) - 38.75).abs() < 1e-4);
    }
}
