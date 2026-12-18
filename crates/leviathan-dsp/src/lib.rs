//! DSP building blocks for guitar amp sims and effects.
//!
//! Everything here is written from published DSP methods (cited in each module), with no
//! code taken from other audio frameworks. Processors are allocation free once prepared, so
//! they are safe to run on the audio thread.

pub mod biquad;
pub mod convolution;
pub mod delay;
pub mod gate;
pub mod onepole;
pub mod oversample;
pub mod shaper;
pub mod smooth;
pub mod tonestack;
pub mod util;

pub use biquad::{Biquad, BiquadCoefs};
pub use convolution::Convolver;
pub use delay::DelayLine;
pub use gate::NoiseGate;
pub use onepole::{DcBlocker, OnePoleHighPass, OnePoleLowPass};
pub use oversample::Oversampler;
pub use smooth::Smoother;
pub use tonestack::{ToneStack, ToneStackComponents};
pub use util::{db_to_gain, gain_to_db};
