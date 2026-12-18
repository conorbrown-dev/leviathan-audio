//! Waveshaping curves for drive, saturation and clipping.
//!
//! Each curve maps an input sample to an output sample with no memory. Run them inside an
//! [`Oversampler`](crate::Oversampler) so the harmonics they add don't alias.

/// Hyperbolic tangent: smooth, symmetric saturation that never exceeds ±1.
#[inline]
pub fn tanh(x: f32) -> f32 {
    x.tanh()
}

/// A fast rational approximation of tanh (within about 0.5% of it), limited to ±1.
#[inline]
pub fn fast_tanh(x: f32) -> f32 {
    let x = x.clamp(-4.97, 4.97);
    let x2 = x * x;
    let y = x * (135135.0 + x2 * (17325.0 + x2 * (378.0 + x2)))
        / (135135.0 + x2 * (62370.0 + x2 * (3150.0 + x2 * 28.0)));
    y.clamp(-1.0, 1.0)
}

/// Cubic soft clip: gentle up to ±1 input, then flat at ±2/3.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    let x = x.clamp(-1.0, 1.0);
    x - x * x * x / 3.0
}

/// Hard clip at ±`limit`.
#[inline]
pub fn hard_clip(x: f32, limit: f32) -> f32 {
    x.clamp(-limit, limit)
}

/// Asymmetric saturation, loosely like a triode stage: the positive side compresses sooner than
/// the negative side, which adds even harmonics. `bias` (about 0 to 0.5) sets how lopsided it
/// is. Follow it with a [`DcBlocker`](crate::DcBlocker), because the lopsided curve leaves an
/// offset.
#[inline]
pub fn asymmetric(x: f32, bias: f32) -> f32 {
    let y = x + bias;
    let shaped = if y >= 0.0 {
        fast_tanh(y)
    } else {
        fast_tanh(y * 0.6) / 0.6
    };
    // Subtract the curve's value at zero input so silence stays silent.
    let zero = if bias >= 0.0 {
        fast_tanh(bias)
    } else {
        fast_tanh(bias * 0.6) / 0.6
    };
    shaped - zero
}

/// Arctangent saturation scaled to ±1: a little brighter than tanh.
#[inline]
pub fn atan(x: f32) -> f32 {
    std::f32::consts::FRAC_2_PI * x.atan()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_tanh_is_close() {
        for i in -100..=100 {
            let x = i as f32 * 0.08;
            assert!((fast_tanh(x) - x.tanh()).abs() < 0.005, "{x}");
        }
    }

    #[test]
    fn curves_pass_zero_and_stay_bounded() {
        for f in [tanh, fast_tanh, soft_clip, atan] {
            assert_eq!(f(0.0), 0.0);
            assert!(f(100.0) <= 1.0 && f(-100.0) >= -1.0);
        }
        assert!(asymmetric(0.0, 0.3).abs() < 1e-6);
        // Lopsided: the negative swing goes further than the positive one.
        assert!(asymmetric(-3.0, 0.2).abs() > asymmetric(3.0, 0.2).abs());
    }
}
