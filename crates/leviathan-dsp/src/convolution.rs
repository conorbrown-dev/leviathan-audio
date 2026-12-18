//! Zero-latency convolution for cabinet impulse responses (IRs) and similar long filters.
//!
//! The first block of the IR is applied directly in the time domain, so output never lags the
//! input. The rest of the IR is split into equal partitions and applied in the frequency domain
//! with overlap-save, using a frequency-domain delay line (uniformly partitioned convolution,
//! as described by Wefers, "Partitioned convolution algorithms for real-time auralization",
//! 2015). FFTs come from the `realfft` crate.

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;

/// Convolves one channel with an impulse response.
///
/// Building one (and [`Convolver::set_ir`]) allocates, so do it off the audio thread.
/// [`Convolver::process_sample`] and [`Convolver::process_block`] never allocate.
pub struct Convolver {
    block: usize,
    head: Vec<f32>,
    history: Vec<f32>,
    hist_pos: usize,
    partitions: Vec<Vec<Complex<f32>>>,
    fdl: Vec<Vec<Complex<f32>>>,
    fdl_pos: usize,
    frame: Vec<f32>,
    fill: usize,
    tail_out: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    accum: Vec<Complex<f32>>,
    time: Vec<f32>,
    scratch_fwd: Vec<Complex<f32>>,
    scratch_inv: Vec<Complex<f32>>,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
}

impl Convolver {
    /// Creates a convolver for `ir`. `block` (a power of two, 32 to 1024) trades the direct
    /// part's cost against FFT work; 64 is a good default.
    pub fn new(ir: &[f32], block: usize) -> Self {
        assert!(block.is_power_of_two() && (32..=1024).contains(&block));
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(2 * block);
        let inv = planner.plan_fft_inverse(2 * block);
        let mut c = Self {
            block,
            head: Vec::new(),
            history: vec![0.0; 2 * block],
            hist_pos: 0,
            partitions: Vec::new(),
            fdl: Vec::new(),
            fdl_pos: 0,
            frame: vec![0.0; 2 * block],
            fill: 0,
            tail_out: vec![0.0; block],
            spectrum: fwd.make_output_vec(),
            accum: fwd.make_output_vec(),
            time: fwd.make_input_vec(),
            scratch_fwd: fwd.make_scratch_vec(),
            scratch_inv: inv.make_scratch_vec(),
            fwd,
            inv,
        };
        c.set_ir(ir);
        c
    }

    /// Replaces the impulse response and clears the convolver's memory. Allocates.
    pub fn set_ir(&mut self, ir: &[f32]) {
        let b = self.block;
        self.head = ir.iter().take(b).copied().collect();
        self.partitions.clear();
        let mut start = b;
        while start < ir.len() {
            let end = (start + b).min(ir.len());
            let mut padded = vec![0.0f32; 2 * b];
            padded[..end - start].copy_from_slice(&ir[start..end]);
            let mut spec = self.fwd.make_output_vec();
            self.fwd
                .process_with_scratch(&mut padded, &mut spec, &mut self.scratch_fwd)
                .expect("FFT sizes match");
            self.partitions.push(spec);
            start = end;
        }
        self.fdl = vec![self.fwd.make_output_vec(); self.partitions.len().max(1)];
        self.reset();
    }

    /// The length of the impulse response in samples.
    pub fn ir_len(&self) -> usize {
        self.head.len() + self.partitions.len() * self.block
    }

    /// Clears the convolver's memory without changing the IR.
    pub fn reset(&mut self) {
        self.history.iter_mut().for_each(|v| *v = 0.0);
        self.frame.iter_mut().for_each(|v| *v = 0.0);
        self.tail_out.iter_mut().for_each(|v| *v = 0.0);
        for f in self.fdl.iter_mut() {
            f.iter_mut().for_each(|v| *v = Complex::new(0.0, 0.0));
        }
        self.hist_pos = 0;
        self.fdl_pos = 0;
        self.fill = 0;
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32) -> f32 {
        let b = self.block;
        // Direct part. The history is stored twice over so the newest `b` samples are always
        // one contiguous slice ending at `hist_pos + b`.
        self.history[self.hist_pos] = x;
        self.history[self.hist_pos + b] = x;
        let newest = self.hist_pos + b;
        let mut y = 0.0f32;
        for (n, h) in self.head.iter().enumerate() {
            y += h * self.history[newest - n];
        }
        self.hist_pos = (self.hist_pos + 1) % b;

        // Partitioned part, computed one block ahead.
        y += self.tail_out[self.fill];
        self.frame[b + self.fill] = x;
        self.fill += 1;
        if self.fill == b {
            self.fill = 0;
            self.run_partitions();
        }
        y
    }

    pub fn process_block(&mut self, data: &mut [f32]) {
        for s in data {
            *s = self.process_sample(*s);
        }
    }

    fn run_partitions(&mut self) {
        let b = self.block;
        if self.partitions.is_empty() {
            return;
        }
        // Spectrum of the newest 2b inputs goes to the front of the delay line.
        self.time.copy_from_slice(&self.frame);
        self.frame.copy_within(b.., 0);
        let slot = self.fdl_pos;
        self.fwd
            .process_with_scratch(&mut self.time, &mut self.fdl[slot], &mut self.scratch_fwd)
            .expect("FFT sizes match");

        // Partition j (counting from 1) meets the input frame from j - 1 blocks ago.
        self.accum
            .iter_mut()
            .for_each(|v| *v = Complex::new(0.0, 0.0));
        let count = self.fdl.len();
        for (j, part) in self.partitions.iter().enumerate() {
            let frame = &self.fdl[(slot + count - j) % count];
            for ((acc, x), h) in self.accum.iter_mut().zip(frame).zip(part) {
                *acc += x * h;
            }
        }
        self.fdl_pos = (slot + 1) % count;

        self.spectrum.copy_from_slice(&self.accum);
        // The inverse FFT needs purely real first and last bins.
        self.spectrum[0].im = 0.0;
        let last = self.spectrum.len() - 1;
        self.spectrum[last].im = 0.0;
        self.inv
            .process_with_scratch(&mut self.spectrum, &mut self.time, &mut self.scratch_inv)
            .expect("FFT sizes match");
        let scale = 1.0 / (2 * b) as f32;
        for (out, v) in self.tail_out.iter_mut().zip(&self.time[b..]) {
            *out = v * scale;
        }
    }
}

/// Resamples an impulse response to another rate with linear interpolation. Good enough for
/// matching a cab IR to the host rate; it allocates.
pub fn resample_ir(ir: &[f32], from_rate: f64, to_rate: f64) -> Vec<f32> {
    if (from_rate - to_rate).abs() < 0.5 || ir.is_empty() {
        return ir.to_vec();
    }
    let ratio = from_rate / to_rate;
    let len = ((ir.len() as f64) / ratio).ceil() as usize;
    let gain = (1.0 / ratio) as f32;
    (0..len)
        .map(|i| {
            let pos = i as f64 * ratio;
            let i0 = pos.floor() as usize;
            let frac = (pos - i0 as f64) as f32;
            let a = ir.get(i0).copied().unwrap_or(0.0);
            let b = ir.get(i0 + 1).copied().unwrap_or(0.0);
            (a + (b - a) * frac) * gain
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize, seed: u32) -> Vec<f32> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                (s >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
            })
            .collect()
    }

    fn direct(ir: &[f32], x: &[f32]) -> Vec<f32> {
        (0..x.len())
            .map(|t| (0..ir.len().min(t + 1)).map(|n| ir[n] * x[t - n]).sum())
            .collect()
    }

    #[test]
    fn matches_direct_convolution() {
        for (ir_len, block) in [(1000, 64), (64, 64), (10, 32), (777, 128)] {
            let ir = noise(ir_len, 7);
            let x = noise(3000, 99);
            let want = direct(&ir, &x);
            let mut conv = Convolver::new(&ir, block);
            let got: Vec<f32> = x.iter().map(|v| conv.process_sample(*v)).collect();
            let err = want
                .iter()
                .zip(&got)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(err < 1e-3, "ir {ir_len} block {block}: error {err}");
        }
    }

    #[test]
    fn impulse_returns_the_ir_with_no_delay() {
        let ir = noise(300, 3);
        let mut conv = Convolver::new(&ir, 64);
        let out: Vec<f32> = (0..400)
            .map(|i| conv.process_sample(if i == 0 { 1.0 } else { 0.0 }))
            .collect();
        for i in 0..300 {
            assert!((out[i] - ir[i]).abs() < 1e-5);
        }
        assert!(out[300..].iter().all(|v| v.abs() < 1e-5));
    }

    #[test]
    fn resampling_keeps_length_in_time() {
        let ir = vec![1.0f32; 480];
        assert_eq!(resample_ir(&ir, 48000.0, 96000.0).len(), 960);
        assert_eq!(resample_ir(&ir, 48000.0, 48000.0).len(), 480);
    }
}
