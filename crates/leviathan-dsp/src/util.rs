//! Small helpers shared by the processors.

/// Converts decibels to a linear gain factor.
#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    10.0f32.powf(db * 0.05)
}

/// Converts a linear gain factor to decibels. Silence maps to -200 dB.
#[inline]
pub fn gain_to_db(gain: f32) -> f32 {
    if gain <= 1.0e-10 {
        -200.0
    } else {
        20.0 * gain.log10()
    }
}

/// Flushes values too small to matter to zero, so filters never run on denormal numbers.
#[inline]
pub(crate) fn flush(x: f64) -> f64 {
    if x.abs() < 1.0e-25 {
        0.0
    } else {
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_round_trip() {
        for db in [-60.0f32, -6.0, 0.0, 12.0] {
            assert!((gain_to_db(db_to_gain(db)) - db).abs() < 1e-3);
        }
        assert!((db_to_gain(-6.0206) - 0.5).abs() < 1e-4);
    }
}
