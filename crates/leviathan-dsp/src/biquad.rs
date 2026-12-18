//! Second-order IIR filters.
//!
//! Coefficient formulas follow Robert Bristow-Johnson's "Cookbook formulae for audio EQ biquad
//! filter coefficients". Filtering uses the transposed direct form II, with the state in f64 so
//! that low cutoffs at high (oversampled) rates stay accurate.

use crate::util::flush;
use std::f64::consts::PI;

/// Normalised biquad coefficients (a0 = 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiquadCoefs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Default for BiquadCoefs {
    fn default() -> Self {
        Self::identity()
    }
}

struct Common {
    cos: f64,
    alpha: f64,
}

fn common(sample_rate: f64, freq: f64, q: f64) -> Common {
    let freq = freq.clamp(1.0, sample_rate * 0.499);
    let w0 = 2.0 * PI * freq / sample_rate;
    Common {
        cos: w0.cos(),
        alpha: w0.sin() / (2.0 * q.max(1.0e-4)),
    }
}

impl BiquadCoefs {
    /// Passes the signal unchanged.
    pub const fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }

    fn normalise(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    /// Low-pass filter. A `q` of std::f64::consts::FRAC_1_SQRT_2 gives a Butterworth response.
    pub fn low_pass(sample_rate: f64, freq: f64, q: f64) -> Self {
        let c = common(sample_rate, freq, q);
        let b1 = 1.0 - c.cos;
        Self::normalise(
            b1 / 2.0,
            b1,
            b1 / 2.0,
            1.0 + c.alpha,
            -2.0 * c.cos,
            1.0 - c.alpha,
        )
    }

    /// High-pass filter.
    pub fn high_pass(sample_rate: f64, freq: f64, q: f64) -> Self {
        let c = common(sample_rate, freq, q);
        let b0 = (1.0 + c.cos) / 2.0;
        Self::normalise(
            b0,
            -(1.0 + c.cos),
            b0,
            1.0 + c.alpha,
            -2.0 * c.cos,
            1.0 - c.alpha,
        )
    }

    /// Band-pass filter with 0 dB peak gain.
    pub fn band_pass(sample_rate: f64, freq: f64, q: f64) -> Self {
        let c = common(sample_rate, freq, q);
        Self::normalise(
            c.alpha,
            0.0,
            -c.alpha,
            1.0 + c.alpha,
            -2.0 * c.cos,
            1.0 - c.alpha,
        )
    }

    /// Notch filter.
    pub fn notch(sample_rate: f64, freq: f64, q: f64) -> Self {
        let c = common(sample_rate, freq, q);
        Self::normalise(
            1.0,
            -2.0 * c.cos,
            1.0,
            1.0 + c.alpha,
            -2.0 * c.cos,
            1.0 - c.alpha,
        )
    }

    /// Peaking (bell) EQ, boosting or cutting by `gain_db` around `freq`.
    pub fn peaking(sample_rate: f64, freq: f64, q: f64, gain_db: f64) -> Self {
        let c = common(sample_rate, freq, q);
        let a = 10.0f64.powf(gain_db / 40.0);
        Self::normalise(
            1.0 + c.alpha * a,
            -2.0 * c.cos,
            1.0 - c.alpha * a,
            1.0 + c.alpha / a,
            -2.0 * c.cos,
            1.0 - c.alpha / a,
        )
    }

    /// Low shelf, changing everything below `freq` by `gain_db`.
    pub fn low_shelf(sample_rate: f64, freq: f64, q: f64, gain_db: f64) -> Self {
        let c = common(sample_rate, freq, q);
        let a = 10.0f64.powf(gain_db / 40.0);
        let sq = 2.0 * a.sqrt() * c.alpha;
        Self::normalise(
            a * ((a + 1.0) - (a - 1.0) * c.cos + sq),
            2.0 * a * ((a - 1.0) - (a + 1.0) * c.cos),
            a * ((a + 1.0) - (a - 1.0) * c.cos - sq),
            (a + 1.0) + (a - 1.0) * c.cos + sq,
            -2.0 * ((a - 1.0) + (a + 1.0) * c.cos),
            (a + 1.0) + (a - 1.0) * c.cos - sq,
        )
    }

    /// High shelf, changing everything above `freq` by `gain_db`.
    pub fn high_shelf(sample_rate: f64, freq: f64, q: f64, gain_db: f64) -> Self {
        let c = common(sample_rate, freq, q);
        let a = 10.0f64.powf(gain_db / 40.0);
        let sq = 2.0 * a.sqrt() * c.alpha;
        Self::normalise(
            a * ((a + 1.0) + (a - 1.0) * c.cos + sq),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * c.cos),
            a * ((a + 1.0) + (a - 1.0) * c.cos - sq),
            (a + 1.0) - (a - 1.0) * c.cos + sq,
            2.0 * ((a - 1.0) - (a + 1.0) * c.cos),
            (a + 1.0) - (a - 1.0) * c.cos - sq,
        )
    }

    /// Magnitude response in dB at `freq`, useful for tests and drawing curves.
    pub fn magnitude_db(&self, sample_rate: f64, freq: f64) -> f64 {
        let w = 2.0 * PI * freq / sample_rate;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()
    }
}

/// One channel of a biquad filter.
#[derive(Clone, Debug, Default)]
pub struct Biquad {
    pub coefs: BiquadCoefs,
    s1: f64,
    s2: f64,
}

impl Biquad {
    pub fn new(coefs: BiquadCoefs) -> Self {
        Self {
            coefs,
            s1: 0.0,
            s2: 0.0,
        }
    }

    /// Changes the coefficients and keeps the filter's memory, so moving a knob doesn't click.
    pub fn set_coefs(&mut self, coefs: BiquadCoefs) {
        self.coefs = coefs;
    }

    /// Clears the filter's memory.
    pub fn reset(&mut self) {
        self.s1 = 0.0;
        self.s2 = 0.0;
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32) -> f32 {
        let c = &self.coefs;
        let x = x as f64;
        let y = c.b0 * x + self.s1;
        self.s1 = flush(c.b1 * x - c.a1 * y + self.s2);
        self.s2 = flush(c.b2 * x - c.a2 * y);
        y as f32
    }

    pub fn process_block(&mut self, data: &mut [f32]) {
        for s in data {
            *s = self.process_sample(*s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48000.0;

    #[test]
    fn low_pass_shape() {
        let c = BiquadCoefs::low_pass(SR, 1000.0, std::f64::consts::FRAC_1_SQRT_2);
        assert!(c.magnitude_db(SR, 50.0).abs() < 0.1);
        assert!((c.magnitude_db(SR, 1000.0) + 3.01).abs() < 0.05);
        assert!(c.magnitude_db(SR, 10000.0) < -38.0);
    }

    #[test]
    fn high_pass_shape() {
        let c = BiquadCoefs::high_pass(SR, 100.0, std::f64::consts::FRAC_1_SQRT_2);
        assert!(c.magnitude_db(SR, 10000.0).abs() < 0.1);
        assert!(c.magnitude_db(SR, 10.0) < -38.0);
    }

    #[test]
    fn peaking_and_shelves_hit_their_gain() {
        let p = BiquadCoefs::peaking(SR, 2000.0, 1.0, 6.0);
        assert!((p.magnitude_db(SR, 2000.0) - 6.0).abs() < 0.01);
        let lo = BiquadCoefs::low_shelf(SR, 200.0, std::f64::consts::FRAC_1_SQRT_2, -9.0);
        assert!((lo.magnitude_db(SR, 10.0) + 9.0).abs() < 0.1);
        assert!(lo.magnitude_db(SR, 15000.0).abs() < 0.1);
        let hi = BiquadCoefs::high_shelf(SR, 4000.0, std::f64::consts::FRAC_1_SQRT_2, 4.0);
        assert!((hi.magnitude_db(SR, 20000.0) - 4.0).abs() < 0.2);
    }

    #[test]
    fn filtering_matches_response() {
        // A 5 kHz sine through a 1 kHz low-pass should drop by the predicted amount.
        let c = BiquadCoefs::low_pass(SR, 1000.0, std::f64::consts::FRAC_1_SQRT_2);
        let mut f = Biquad::new(c);
        let n = 48000;
        let mut peak = 0.0f32;
        for i in 0..n {
            let x = (2.0 * std::f64::consts::PI * 5000.0 * i as f64 / SR).sin() as f32;
            let y = f.process_sample(x);
            if i > n / 2 {
                peak = peak.max(y.abs());
            }
        }
        let measured = 20.0 * (peak as f64).log10();
        assert!((measured - c.magnitude_db(SR, 5000.0)).abs() < 0.1);
    }
}
