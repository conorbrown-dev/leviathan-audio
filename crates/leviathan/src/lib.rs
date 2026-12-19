//! Leviathan: a slim framework for building audio plugins in Rust, aimed at guitar amp sims and
//! effects.
//!
//! A plugin is a type that implements [`Plugin`], with its parameters in a type that
//! implements [`Params`]. [`export_vst3!`] turns it into a VST3 plugin. DSP building blocks
//! live in [`dsp`].
//!
//! ```ignore
//! use leviathan::prelude::*;
//!
//! struct GainParams { gain: FloatParam }
//! // ... implement Default for GainParams (building each parameter), Params for GainParams
//! // and Plugin for your plugin type (see the README for a whole example), then:
//! leviathan::export_vst3!(MyGain);
//! ```

pub mod buffer;
pub mod params;
pub mod plugin;
pub mod state;

#[cfg(feature = "vst3")]
#[doc(hidden)]
pub mod wrapper;

/// The DSP building blocks from the `leviathan-dsp` crate.
pub use leviathan_dsp as dsp;

pub use buffer::AudioBuffer;
pub use params::{BoolParam, ChoiceParam, FloatParam, FloatRange, Param, ParamFlags, Params};
pub use plugin::{Plugin, PluginInfo, ProcessSetup, Transport};

/// Everything a plugin usually needs, in one import.
pub mod prelude {
    pub use crate::dsp;
    pub use crate::{
        AudioBuffer, BoolParam, ChoiceParam, FloatParam, FloatRange, Param, ParamFlags, Params,
        Plugin, PluginInfo, ProcessSetup, Transport,
    };
    pub use std::sync::Arc;
}
