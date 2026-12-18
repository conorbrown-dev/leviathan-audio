//! Oversampling by 2, 4 or 8, so drive stages don't fold harsh aliasing back into the audio.
//!
//! Each 2x step uses a polyphase half-band IIR filter: two chains of first-order all-pass
//! sections running in parallel. Coefficients come from the elliptic half-band design of
//! Valenzuela and Constantinides ("Digital signal processing schemes for efficient
//! interpolation and decimation", IEE Proceedings, 1983). The structure has no fixed latency
//! to report, and it costs only a few multiplies per sample.

use crate::util::flush;
use std::f64::consts::PI;

/// Designs the all-pass coefficients of a half-band filter.
///
/// `count` is the number of coefficients (more gives a steeper filter) and `transition` is the
/// transition band width as a fraction of the higher sample rate (between 0 and 0.25).
pub fn design_halfband(count: usize, transition: f64) -> Vec<f64> {
    assert!(count > 0 && transition > 0.0 && transition < 0.25);
    let k = ((1.0 - 2.0 * transition) * PI / 4.0).tan().powi(2);
    let kk = (1.0 - k * k).sqrt();
    let e = 0.5 * (1.0 - kk.sqrt()) / (1.0 + kk.sqrt());
    let q = e + 2.0 * e.powi(5) + 15.0 * e.powi(9) + 150.0 * e.powi(13);
    let order = (2 * count + 1) as f64;
    (0..count)
        .map(|i| {
            let c = (i + 1) as f64;
            let mut num = 0.0;
            for j in 0..20 {
                let sign = if j % 2 == 0 { 1.0 } else { -1.0 };
                num += sign * q.powi(j * (j + 1)) * ((2 * j + 1) as f64 * c * PI / order).sin();
            }
            num *= 2.0 * q.powf(0.25);
            let mut den = 0.0;
            for j in 1..20 {
                let sign = if j % 2 == 0 { 1.0 } else { -1.0 };
                den += sign * q.powi(j * j) * (2.0 * j as f64 * c * PI / order).cos();
            }
            den = 1.0 + 2.0 * den;
            let ww = num / den;
            let ww2 = ww * ww;
            let x = ((1.0 - ww2 * k) * (1.0 - ww2 / k)).sqrt() / (1.0 + ww2);
            (1.0 - x) / (1.0 + x)
        })
        .collect()
}

/// Magnitude response in dB of the half-band filter at `freq`, a fraction of the higher rate.
pub fn halfband_response_db(coefs: &[f64], freq: f64) -> f64 {
    let w = 2.0 * PI * freq;
    let mul = |a: (f64, f64), b: (f64, f64)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let div = |a: (f64, f64), b: (f64, f64)| {
        let d = b.0 * b.0 + b.1 * b.1;
        ((a.0 * b.0 + a.1 * b.1) / d, (a.1 * b.0 - a.0 * b.1) / d)
    };
    let z1 = (w.cos(), -w.sin());
    let z2 = mul(z1, z1);
    let (mut a0, mut a1) = ((1.0, 0.0), (1.0, 0.0));
    for (i, &a) in coefs.iter().enumerate() {
        let ap = div((a + z2.0, z2.1), (1.0 + a * z2.0, a * z2.1));
        if i % 2 == 0 {
            a0 = mul(a0, ap);
        } else {
            a1 = mul(a1, ap);
        }
    }
    let b = mul(z1, a1);
    let h = (0.5 * (a0.0 + b.0), 0.5 * (a0.1 + b.1));
    10.0 * (h.0 * h.0 + h.1 * h.1).log10()
}

/// A chain of first-order all-pass sections, running at the lower rate.
#[derive(Clone, Debug)]
struct AllpassChain {
    coefs: Vec<f64>,
    x1: Vec<f64>,
    y1: Vec<f64>,
}

impl AllpassChain {
    fn new(coefs: Vec<f64>) -> Self {
        let n = coefs.len();
        Self {
            coefs,
            x1: vec![0.0; n],
            y1: vec![0.0; n],
        }
    }

    fn reset(&mut self) {
        self.x1.iter_mut().for_each(|v| *v = 0.0);
        self.y1.iter_mut().for_each(|v| *v = 0.0);
    }

    #[inline]
    fn process(&mut self, mut x: f64) -> f64 {
        for i in 0..self.coefs.len() {
            let y = flush(self.coefs[i] * (x - self.y1[i]) + self.x1[i]);
            self.x1[i] = x;
            self.y1[i] = y;
            x = y;
        }
        x
    }
}

/// One 2x step: an interpolator for going up and a decimator for coming back down.
#[derive(Clone, Debug)]
struct HalfbandStage {
    up0: AllpassChain,
    up1: AllpassChain,
    down0: AllpassChain,
    down1: AllpassChain,
    prev_odd: f64,
}

impl HalfbandStage {
    fn new(coefs: &[f64]) -> Self {
        let even: Vec<f64> = coefs.iter().step_by(2).copied().collect();
        let odd: Vec<f64> = coefs.iter().skip(1).step_by(2).copied().collect();
        Self {
            up0: AllpassChain::new(even.clone()),
            up1: AllpassChain::new(odd.clone()),
            down0: AllpassChain::new(even),
            down1: AllpassChain::new(odd),
            prev_odd: 0.0,
        }
    }

    fn reset(&mut self) {
        self.up0.reset();
        self.up1.reset();
        self.down0.reset();
        self.down1.reset();
        self.prev_odd = 0.0;
    }

    fn upsample(&mut self, input: &[f32], output: &mut [f32]) {
        for (i, &x) in input.iter().enumerate() {
            let x = x as f64;
            output[2 * i] = self.up0.process(x) as f32;
            output[2 * i + 1] = self.up1.process(x) as f32;
        }
    }

    fn downsample(&mut self, input: &[f32], output: &mut [f32]) {
        for (i, y) in output.iter_mut().enumerate() {
            let even = input[2 * i] as f64;
            let odd = input[2 * i + 1] as f64;
            *y = (0.5 * (self.down0.process(even) + self.down1.process(self.prev_odd))) as f32;
            self.prev_odd = odd;
        }
    }
}

/// Oversamples one channel by 2 to the power of `stages`.
///
/// Call [`Oversampler::upsample`], process the returned buffer at the higher rate, then call
/// [`Oversampler::downsample`] to bring it back.
#[derive(Clone, Debug)]
pub struct Oversampler {
    stages: Vec<HalfbandStage>,
    buf_a: Vec<f32>,
    buf_b: Vec<f32>,
    max_block: usize,
    len: usize,
}

impl Oversampler {
    /// Creates an oversampler for 1 to 3 stages (2x, 4x or 8x) and blocks up to `max_block`.
    pub fn new(stages: usize, max_block: usize) -> Self {
        assert!((1..=3).contains(&stages), "1 to 3 stages are supported");
        // The first stage carries the audio band right up to the original Nyquist, so it gets
        // the steep filter. Later stages only see content far below their Nyquist.
        let steep = design_halfband(10, 0.03);
        let gentle = design_halfband(5, 0.12);
        let stages: Vec<HalfbandStage> = (0..stages)
            .map(|i| HalfbandStage::new(if i == 0 { &steep } else { &gentle }))
            .collect();
        let size = max_block << stages.len();
        Self {
            stages,
            buf_a: vec![0.0; size],
            buf_b: vec![0.0; size],
            max_block,
            len: 0,
        }
    }

    /// The oversampling factor, 2, 4 or 8.
    pub fn factor(&self) -> usize {
        1 << self.stages.len()
    }

    /// The largest block this oversampler was sized for.
    pub fn max_block(&self) -> usize {
        self.max_block
    }

    pub fn reset(&mut self) {
        self.stages.iter_mut().for_each(HalfbandStage::reset);
    }

    /// Raises `input` to the higher rate and returns the oversampled buffer to process.
    pub fn upsample(&mut self, input: &[f32]) -> &mut [f32] {
        assert!(input.len() <= self.max_block, "block larger than max_block");
        let mut len = input.len();
        self.buf_a[..len].copy_from_slice(input);
        for stage in self.stages.iter_mut() {
            stage.upsample(&self.buf_a[..len], &mut self.buf_b[..2 * len]);
            std::mem::swap(&mut self.buf_a, &mut self.buf_b);
            len *= 2;
        }
        self.len = len;
        &mut self.buf_a[..len]
    }

    /// Brings the buffer returned by the last [`Oversampler::upsample`] back down into `output`.
    pub fn downsample(&mut self, output: &mut [f32]) {
        let mut len = self.len;
        assert_eq!(
            output.len() << self.stages.len(),
            len,
            "output length doesn't match"
        );
        for stage in self.stages.iter_mut().rev() {
            stage.downsample(&self.buf_a[..len], &mut self.buf_b[..len / 2]);
            std::mem::swap(&mut self.buf_a, &mut self.buf_b);
            len /= 2;
        }
        output.copy_from_slice(&self.buf_a[..len]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f64, rate: f64, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * PI * freq * i as f64 / rate).sin() as f32)
            .collect()
    }

    fn level_db(x: &[f32]) -> f64 {
        let rms = (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
        20.0 * rms.log10()
    }

    /// Level of the `freq` component, measured by correlating with a sine and cosine.
    fn tone_db(x: &[f32], freq: f64, rate: f64) -> f64 {
        // A Blackman-Harris window keeps the strong tone from leaking into the weak one.
        let n = x.len() as f64;
        let (mut s, mut c, mut wsum) = (0.0, 0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let p = 2.0 * PI * i as f64 / n;
            let w =
                0.35875 - 0.48829 * p.cos() + 0.14128 * (2.0 * p).cos() - 0.01168 * (3.0 * p).cos();
            let ph = 2.0 * PI * freq * i as f64 / rate;
            s += w * *v as f64 * ph.sin();
            c += w * *v as f64 * ph.cos();
            wsum += w;
        }
        let amp = 2.0 * (s * s + c * c).sqrt() / wsum;
        20.0 * (amp / std::f64::consts::SQRT_2).log10()
    }

    #[test]
    fn designs_are_flat_and_steep() {
        let steep = design_halfband(10, 0.03);
        for i in 0..50 {
            let f = 0.22 * i as f64 / 50.0;
            assert!(halfband_response_db(&steep, f).abs() < 0.001);
        }
        for i in 0..50 {
            let f = 0.28 + 0.22 * i as f64 / 50.0;
            assert!(halfband_response_db(&steep, f) < -100.0, "{f}");
        }
        let gentle = design_halfband(5, 0.12);
        for i in 0..50 {
            let f = 0.37 + 0.13 * i as f64 / 50.0;
            assert!(halfband_response_db(&gentle, f) < -90.0, "{f}");
        }
    }

    #[test]
    fn round_trip_keeps_audio_band() {
        for stages in 1..=3 {
            let mut os = Oversampler::new(stages, 512);
            let rate = 48000.0;
            let x = sine(1000.0, rate, 512 * 40);
            let mut y = vec![0.0f32; x.len()];
            for (xi, yi) in x.chunks(512).zip(y.chunks_mut(512)) {
                os.upsample(xi);
                os.downsample(yi);
            }
            let tail = &y[y.len() / 2..];
            assert!(
                (level_db(tail) - level_db(&x)).abs() < 0.01,
                "stages {stages}"
            );
        }
    }

    #[test]
    fn upsampling_rejects_images() {
        // A 10 kHz tone at 48 kHz, raised to 96 kHz, must not leave an image at 38 kHz.
        let mut os = Oversampler::new(1, 4096);
        let x = sine(10000.0, 48000.0, 4096);
        let y = os.upsample(&x).to_vec();
        let tail = &y[4096..];
        let wanted = tone_db(tail, 10000.0, 96000.0);
        let image = tone_db(tail, 38000.0, 96000.0);
        assert!((wanted - level_db(&x)).abs() < 0.1);
        assert!(image - wanted < -90.0, "image at {image} dB");
    }

    #[test]
    fn downsampling_rejects_aliases() {
        // Content at 30 kHz in the 96 kHz domain would fold to 18 kHz at 48 kHz.
        let mut os = Oversampler::new(1, 4096);
        os.upsample(&vec![0.0; 4096]);
        let hi = sine(30000.0, 96000.0, 8192);
        // Write straight into the oversampled buffer, then decimate it.
        let buf = os.upsample(&vec![0.0; 4096]);
        buf.copy_from_slice(&hi);
        let mut out = vec![0.0f32; 4096];
        os.downsample(&mut out);
        let alias = tone_db(&out[2048..], 18000.0, 48000.0);
        assert!(alias < -95.0, "alias at {alias} dB");
    }
}
