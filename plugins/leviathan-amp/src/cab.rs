//! A speaker cabinet impulse response, made from filters rather than recorded.
//!
//! A guitar speaker in a closed cabinet does roughly four things to the sound: it can't move
//! much air below about 80 Hz, the box makes a low thump around 100 to 120 Hz, the cone
//! pushes the upper mids around 2 to 3 kHz, and almost nothing above 5 to 6 kHz gets out. The
//! filters below draw that shape, and two faint echoes stand in for the inside of the box.
//! Because it's generated, there is no recording whose licence has to be checked, and it can
//! be made at any sample rate without resampling.

use leviathan::dsp::{Biquad, BiquadCoefs};

/// Makes the cabinet response for `sample_rate`, about 40 ms long.
pub fn generate(sample_rate: f64) -> Vec<f32> {
    let len = ((sample_rate * 0.040) as usize).max(64);
    let sr = sample_rate;
    let mut filters = [
        Biquad::new(BiquadCoefs::high_pass(sr, 75.0, 0.8)),
        Biquad::new(BiquadCoefs::peaking(sr, 115.0, 1.2, 4.0)),
        Biquad::new(BiquadCoefs::peaking(sr, 450.0, 0.9, -3.0)),
        Biquad::new(BiquadCoefs::peaking(sr, 2400.0, 1.4, 5.0)),
        Biquad::new(BiquadCoefs::peaking(sr, 3800.0, 4.0, -6.0)),
        Biquad::new(BiquadCoefs::low_pass(sr, 5200.0, 0.75)),
        Biquad::new(BiquadCoefs::low_pass(sr, 6000.0, 0.6)),
    ];

    // An impulse plus two small reflections from inside the box.
    let mut input = vec![0.0f32; len];
    input[0] = 1.0;
    let echo1 = (sr * 0.0007) as usize;
    let echo2 = (sr * 0.0016) as usize;
    if echo2 < len {
        input[echo1] += -0.25;
        input[echo2] += 0.12;
    }

    let mut ir: Vec<f32> = input
        .into_iter()
        .map(|x| filters.iter_mut().fold(x, |s, f| f.process_sample(s)))
        .collect();

    // Fade the last third to zero so the cut-off end doesn't click.
    let fade_start = len * 2 / 3;
    let fade_len = (len - fade_start) as f32;
    for (i, s) in ir[fade_start..].iter_mut().enumerate() {
        let t = i as f32 / fade_len;
        *s *= 0.5 * (1.0 + (std::f32::consts::PI * t).cos());
    }

    // Scale so the loudest part of the response sits near 0 dB.
    let peak = (0..200)
        .map(|k| 60.0 * (8000.0f64 / 60.0).powf(k as f64 / 199.0))
        .map(|f| response_db(&ir, sr, f))
        .fold(f64::MIN, f64::max);
    let scale = 10f64.powf(-peak / 20.0) as f32;
    ir.iter_mut().for_each(|s| *s *= scale);
    ir
}

/// The gain of `ir` at `freq`, in dB.
pub fn response_db(ir: &[f32], sample_rate: f64, freq: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * freq / sample_rate;
    let (mut re, mut im) = (0.0, 0.0);
    for (n, &h) in ir.iter().enumerate() {
        re += h as f64 * (w * n as f64).cos();
        im -= h as f64 * (w * n as f64).sin();
    }
    10.0 * (re * re + im * im).max(1e-30).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaped_like_a_guitar_cabinet() {
        let ir = generate(48000.0);
        let at = |f| response_db(&ir, 48000.0, f);
        assert!(at(2400.0) > -3.0, "upper mids present: {}", at(2400.0));
        assert!(at(40.0) < at(120.0) - 10.0, "deep lows rolled off");
        assert!(
            at(10000.0) < at(2400.0) - 20.0,
            "fizz rolled off: {}",
            at(10000.0)
        );
        assert!(ir.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn works_at_other_rates() {
        for sr in [44100.0, 96000.0, 192000.0] {
            let ir = generate(sr);
            assert!(response_db(&ir, sr, 2400.0) > -3.0);
            assert!(response_db(&ir, sr, 12000.0) < -20.0);
        }
    }
}
