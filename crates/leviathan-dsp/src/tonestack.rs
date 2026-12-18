//! A passive three-knob (bass, mid, treble) guitar amp tone stack.
//!
//! The analog transfer function follows D. T. Yeh and J. O. Smith, "Discretization of the '59
//! Fender Bassman tone stack", DAFx 2006, which derives the third-order response of this
//! classic passive circuit in terms of its parts and knob positions. It is turned into a digital
//! filter with the bilinear transform and run in f64.

/// Part values of the tone stack circuit, in ohms and farads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToneStackComponents {
    /// Treble capacitor.
    pub c1: f64,
    /// Bass capacitor.
    pub c2: f64,
    /// Mid capacitor.
    pub c3: f64,
    /// Treble pot.
    pub r1: f64,
    /// Bass pot.
    pub r2: f64,
    /// Mid pot.
    pub r3: f64,
    /// Slope resistor.
    pub r4: f64,
}

impl ToneStackComponents {
    /// Values found in many 1950s-60s American amps: a deep mid scoop and loose lows.
    pub const fn american() -> Self {
        Self {
            c1: 250e-12,
            c2: 20e-9,
            c3: 20e-9,
            r1: 250e3,
            r2: 1e6,
            r3: 25e3,
            r4: 56e3,
        }
    }

    /// Values close to many 1960s-70s British amps: tighter lows and more mids.
    pub const fn british() -> Self {
        Self {
            c1: 470e-12,
            c2: 22e-9,
            c3: 22e-9,
            r1: 220e3,
            r2: 1e6,
            r3: 22e3,
            r4: 33e3,
        }
    }
}

impl Default for ToneStackComponents {
    fn default() -> Self {
        Self::american()
    }
}

/// Analog coefficients, lowest power of s first: numerator b[0..4], denominator a[0..4].
fn analog_coefs(p: &ToneStackComponents, t: f64, m: f64, l: f64) -> ([f64; 4], [f64; 4]) {
    let ToneStackComponents {
        c1,
        c2,
        c3,
        r1,
        r2,
        r3,
        r4,
    } = *p;
    let b1 = t * c1 * r1 + m * c3 * r3 + l * (c1 * r2 + c2 * r2) + (c1 * r3 + c2 * r3);
    let b2 = t * (c1 * c2 * r1 * r4 + c1 * c3 * r1 * r4)
        - m * m * (c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3)
        + m * (c1 * c3 * r1 * r3 + c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3)
        + l * (c1 * c2 * r1 * r2 + c1 * c2 * r2 * r4 + c1 * c3 * r2 * r4)
        + l * m * (c1 * c3 * r2 * r3 + c2 * c3 * r2 * r3)
        + (c1 * c2 * r1 * r3 + c1 * c2 * r3 * r4 + c1 * c3 * r3 * r4);
    let c123 = c1 * c2 * c3;
    let b3 = l * m * (c123 * r1 * r2 * r3 + c123 * r2 * r3 * r4)
        - m * m * (c123 * r1 * r3 * r3 + c123 * r3 * r3 * r4)
        + m * (c123 * r1 * r3 * r3 + c123 * r3 * r3 * r4)
        + t * c123 * r1 * r3 * r4
        - t * m * c123 * r1 * r3 * r4
        + t * l * c123 * r1 * r2 * r4;
    let a0 = 1.0;
    let a1 =
        (c1 * r1 + c1 * r3 + c2 * r3 + c2 * r4 + c3 * r4) + m * c3 * r3 + l * (c1 * r2 + c2 * r2);
    let a2 = m * (c1 * c3 * r1 * r3 - c2 * c3 * r3 * r4 + c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3)
        + l * m * (c1 * c3 * r2 * r3 + c2 * c3 * r2 * r3)
        - m * m * (c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3)
        + l * (c1 * c2 * r2 * r4 + c1 * c2 * r1 * r2 + c1 * c3 * r2 * r4 + c2 * c3 * r2 * r4)
        + (c1 * c2 * r1 * r4
            + c1 * c3 * r1 * r4
            + c1 * c2 * r3 * r4
            + c1 * c2 * r1 * r3
            + c1 * c3 * r3 * r4
            + c2 * c3 * r3 * r4);
    let a3 = l * m * (c123 * r1 * r2 * r3 + c123 * r2 * r3 * r4)
        - m * m * (c123 * r1 * r3 * r3 + c123 * r3 * r3 * r4)
        + m * (c123 * r3 * r3 * r4 + c123 * r1 * r3 * r3 - c123 * r1 * r3 * r4)
        + l * c123 * r1 * r2 * r4
        + c123 * r1 * r3 * r4;
    ([0.0, b1, b2, b3], [a0, a1, a2, a3])
}

/// Multiplies two polynomials in z^-1, lowest power first.
fn poly_mul(a: &[f64], b: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] += x * y;
        }
    }
    out
}

/// Bilinear transform of a third-order analog filter: s = k (1 - z^-1) / (1 + z^-1).
fn bilinear3(b: [f64; 4], a: [f64; 4], k: f64) -> ([f64; 4], [f64; 4]) {
    let mut num = [0.0; 4];
    let mut den = [0.0; 4];
    for p in 0..4 {
        // s^p becomes k^p (1 - z^-1)^p (1 + z^-1)^(3 - p) once everything is over (1 + z^-1)^3.
        let mut poly = vec![1.0];
        for _ in 0..p {
            poly = poly_mul(&poly, &[1.0, -1.0]);
        }
        for _ in p..3 {
            poly = poly_mul(&poly, &[1.0, 1.0]);
        }
        let kp = k.powi(p as i32);
        for (i, c) in poly.iter().enumerate() {
            num[i] += b[p] * kp * c;
            den[i] += a[p] * kp * c;
        }
    }
    let norm = den[0];
    for i in 0..4 {
        num[i] /= norm;
        den[i] /= norm;
    }
    (num, den)
}

/// One channel of the tone stack.
#[derive(Clone, Debug)]
pub struct ToneStack {
    parts: ToneStackComponents,
    sample_rate: f64,
    b: [f64; 4],
    a: [f64; 4],
    s: [f64; 3],
}

impl ToneStack {
    pub fn new(parts: ToneStackComponents, sample_rate: f64) -> Self {
        let mut ts = Self {
            parts,
            sample_rate,
            b: [1.0, 0.0, 0.0, 0.0],
            a: [1.0, 0.0, 0.0, 0.0],
            s: [0.0; 3],
        };
        ts.set_knobs(0.5, 0.5, 0.5);
        ts
    }

    /// Changes the sample rate. Call [`ToneStack::set_knobs`] after it.
    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        self.sample_rate = sample_rate;
    }

    /// Changes the circuit's part values. Call [`ToneStack::set_knobs`] after it.
    pub fn set_components(&mut self, parts: ToneStackComponents) {
        self.parts = parts;
    }

    /// Sets the knobs, each from 0 to 1. The bass pot uses an audio (log) taper, as on most amps.
    pub fn set_knobs(&mut self, bass: f64, mid: f64, treble: f64) {
        let l = ((bass.clamp(0.0, 1.0) * 3.4).exp() - 1.0) / (3.4f64.exp() - 1.0);
        let m = mid.clamp(0.0, 1.0);
        let t = treble.clamp(0.0, 1.0);
        let (b, a) = analog_coefs(&self.parts, t, m, l);
        let (b, a) = bilinear3(b, a, 2.0 * self.sample_rate);
        self.b = b;
        self.a = a;
    }

    pub fn reset(&mut self) {
        self.s = [0.0; 3];
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32) -> f32 {
        let x = x as f64;
        let (b, a) = (&self.b, &self.a);
        let y = b[0] * x + self.s[0];
        self.s[0] = b[1] * x - a[1] * y + self.s[1];
        self.s[1] = b[2] * x - a[2] * y + self.s[2];
        self.s[2] = crate::util::flush(b[3] * x - a[3] * y);
        y as f32
    }

    /// Magnitude response in dB at `freq` for the current knobs.
    pub fn magnitude_db(&self, freq: f64) -> f64 {
        let w = 2.0 * std::f64::consts::PI * freq / self.sample_rate;
        let eval = |c: &[f64; 4]| {
            let (mut re, mut im) = (0.0, 0.0);
            for (k, v) in c.iter().enumerate() {
                re += v * (k as f64 * w).cos();
                im -= v * (k as f64 * w).sin();
            }
            re * re + im * im
        };
        10.0 * (eval(&self.b) / eval(&self.a)).log10()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noon_settings_scoop_the_mids() {
        let ts = ToneStack::new(ToneStackComponents::american(), 48000.0);
        let lo = ts.magnitude_db(100.0);
        let mid = ts.magnitude_db(500.0);
        let hi = ts.magnitude_db(4000.0);
        assert!(
            mid < lo - 3.0 && mid < hi - 3.0,
            "lo {lo} mid {mid} hi {hi}"
        );
    }

    #[test]
    fn knobs_do_what_they_say() {
        let mut ts = ToneStack::new(ToneStackComponents::american(), 48000.0);
        ts.set_knobs(0.0, 0.5, 0.5);
        let bass_down = ts.magnitude_db(80.0);
        ts.set_knobs(1.0, 0.5, 0.5);
        assert!(ts.magnitude_db(80.0) > bass_down + 6.0);

        ts.set_knobs(0.5, 0.0, 0.5);
        let mid_down = ts.magnitude_db(600.0);
        ts.set_knobs(0.5, 1.0, 0.5);
        assert!(ts.magnitude_db(600.0) > mid_down + 6.0);

        ts.set_knobs(0.5, 0.5, 0.0);
        let treble_down = ts.magnitude_db(5000.0);
        ts.set_knobs(0.5, 0.5, 1.0);
        assert!(ts.magnitude_db(5000.0) > treble_down + 6.0);
    }

    #[test]
    fn filter_is_stable_and_matches_response() {
        for rate in [44100.0, 96000.0, 192000.0, 384000.0] {
            let mut ts = ToneStack::new(ToneStackComponents::british(), rate);
            ts.set_knobs(0.8, 0.3, 0.6);
            let f = 1000.0;
            let n = rate as usize;
            let mut peak = 0.0f32;
            for i in 0..n {
                let x = (2.0 * std::f64::consts::PI * f * i as f64 / rate).sin() as f32;
                let y = ts.process_sample(x);
                assert!(y.is_finite());
                if i > n / 2 {
                    peak = peak.max(y.abs());
                }
            }
            let measured = 20.0 * (peak as f64).log10();
            assert!((measured - ts.magnitude_db(f)).abs() < 0.05, "rate {rate}");
        }
    }
}
