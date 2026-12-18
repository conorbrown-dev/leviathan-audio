//! Saving and loading parameter values, for host projects and presets.
//!
//! The format is small and versioned: the bytes `LVA1`, a little-endian u32 count, then for
//! each parameter its u32 id and its normalised value as an f64. Unknown ids are skipped when
//! loading, so adding parameters in a later version keeps old projects working.

use crate::params::Params;

const MAGIC: &[u8; 4] = b"LVA1";

/// Why saved state couldn't be read.
#[derive(Debug, PartialEq, Eq)]
pub enum StateError {
    BadHeader,
    Truncated,
}

/// Writes every parameter's value.
pub fn save(params: &dyn Params) -> Vec<u8> {
    let list = params.params();
    let mut out = Vec::with_capacity(8 + list.len() * 12);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(list.len() as u32).to_le_bytes());
    for p in list {
        out.extend_from_slice(&p.id().to_le_bytes());
        out.extend_from_slice(&p.normalized().to_le_bytes());
    }
    out
}

/// Reads values written by [`save`] and applies them. Returns how many were applied.
pub fn load(params: &dyn Params, bytes: &[u8]) -> Result<usize, StateError> {
    if bytes.len() < 8 || &bytes[..4] != MAGIC {
        return Err(StateError::BadHeader);
    }
    let count = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let body = &bytes[8..];
    if body.len() < count.saturating_mul(12) {
        return Err(StateError::Truncated);
    }
    let list = params.params();
    let mut applied = 0;
    for entry in body.chunks_exact(12).take(count) {
        let id = u32::from_le_bytes(entry[..4].try_into().unwrap());
        let value = f64::from_le_bytes(entry[4..].try_into().unwrap());
        if let Some(p) = list.iter().find(|p| p.id() == id) {
            if value.is_finite() {
                p.set_normalized(value);
                applied += 1;
            }
        }
    }
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{BoolParam, FloatParam, FloatRange, Param};

    struct P {
        a: FloatParam,
        b: BoolParam,
    }
    impl Default for P {
        fn default() -> Self {
            Self {
                a: FloatParam::new(
                    1,
                    "A",
                    0.0,
                    FloatRange::Linear {
                        min: 0.0,
                        max: 10.0,
                    },
                ),
                b: BoolParam::new(2, "B", false),
            }
        }
    }
    impl Params for P {
        fn params(&self) -> Vec<&dyn Param> {
            vec![&self.a, &self.b]
        }
    }

    #[test]
    fn round_trip() {
        let p = P::default();
        p.a.set_value(7.5);
        p.b.set_value(true);
        let bytes = save(&p);
        let q = P::default();
        assert_eq!(load(&q, &bytes), Ok(2));
        assert_eq!(q.a.value(), 7.5);
        assert!(q.b.value());
    }

    #[test]
    fn rejects_garbage() {
        let p = P::default();
        assert_eq!(load(&p, b"nope"), Err(StateError::BadHeader));
        let mut bytes = save(&p);
        bytes.truncate(15);
        assert_eq!(load(&p, &bytes), Err(StateError::Truncated));
    }
}
