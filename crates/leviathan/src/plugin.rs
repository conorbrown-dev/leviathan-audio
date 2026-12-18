//! The trait a plugin implements.

use crate::buffer::AudioBuffer;
use crate::params::Params;
use std::sync::Arc;

/// Facts about the plugin that hosts show and save.
#[derive(Clone, Copy, Debug)]
pub struct PluginInfo {
    pub name: &'static str,
    pub vendor: &'static str,
    pub url: &'static str,
    pub email: &'static str,
    /// Such as "0.1.0".
    pub version: &'static str,
    /// A unique id. Make a fresh random one for every plugin and never change it once you ship,
    /// because hosts find the plugin in saved projects by it.
    pub class_id: [u32; 4],
    /// VST3 subcategories joined with '|', such as "Fx|Distortion" or "Fx|Delay".
    pub categories: &'static str,
}

/// What the host told the plugin before processing starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcessSetup {
    pub sample_rate: f32,
    /// The largest block `process` will be given.
    pub max_block_size: usize,
    /// 1 for mono or 2 for stereo. Input and output have the same number.
    pub channels: usize,
}

impl Default for ProcessSetup {
    fn default() -> Self {
        Self {
            sample_rate: 48000.0,
            max_block_size: 1024,
            channels: 2,
        }
    }
}

/// The host's transport, when it shares it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Transport {
    pub playing: bool,
    /// Beats per minute.
    pub tempo: Option<f64>,
    /// Position in quarter notes from the start of the project.
    pub position_quarters: Option<f64>,
    /// Time signature as (numerator, denominator).
    pub time_signature: Option<(i32, i32)>,
}

/// An audio effect plugin.
///
/// The framework creates one instance per plugin the host loads. `prepare` and `reset` are
/// called from the host's main thread while audio is stopped; `process` runs on the audio
/// thread and must not allocate, lock or wait.
pub trait Plugin: Send + 'static {
    const INFO: PluginInfo;
    type Params: Params + Default;

    /// Creates the plugin. `params` is shared with the host, which writes to it.
    fn new(params: Arc<Self::Params>) -> Self;

    /// Sets up for the given sample rate, block size and channel count. Allocate here.
    fn prepare(&mut self, setup: &ProcessSetup);

    /// Clears filter memories, delay lines and the like, without reallocating.
    fn reset(&mut self) {}

    /// Processes one block of audio in place.
    fn process(&mut self, buffer: &mut AudioBuffer, transport: &Transport);

    /// How many samples late the plugin's output is, so hosts can line it up.
    fn latency_samples(&self) -> u32 {
        0
    }

    /// How many samples the plugin keeps sounding after its input stops (reverb and delay
    /// tails).
    fn tail_samples(&self) -> u32 {
        0
    }
}
