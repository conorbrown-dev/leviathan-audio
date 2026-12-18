//! A minimal gain plugin. It exists only so CI can run Steinberg's VST3 validator against the
//! Leviathan wrapper; it isn't meant to ship.

use leviathan::prelude::*;

pub struct GainParams {
    gain: FloatParam,
    bypass: BoolParam,
}

impl Default for GainParams {
    fn default() -> Self {
        Self {
            gain: FloatParam::new(
                1,
                "Gain",
                0.0,
                FloatRange::Linear {
                    min: -24.0,
                    max: 24.0,
                },
            )
            .with_unit("dB"),
            bypass: BoolParam::new(2, "Bypass", false).as_bypass(),
        }
    }
}

impl Params for GainParams {
    fn params(&self) -> Vec<&dyn Param> {
        vec![&self.gain, &self.bypass]
    }
}

pub struct TestGain {
    params: Arc<GainParams>,
}

impl Plugin for TestGain {
    const INFO: PluginInfo = PluginInfo {
        name: "Leviathan Test Gain",
        vendor: "Leviathan Audio",
        url: "https://github.com/conorbrown-dev/leviathan-audio",
        email: "",
        version: env!("CARGO_PKG_VERSION"),
        class_id: [0x7E3A91C2, 0x4B6D0F58, 0xA21C7E94, 0x3D5F8B60],
        categories: "Fx",
    };
    type Params = GainParams;

    fn new(params: Arc<GainParams>) -> Self {
        Self { params }
    }

    fn prepare(&mut self, _setup: &ProcessSetup) {}

    fn process(&mut self, buffer: &mut AudioBuffer, _transport: &Transport) {
        if self.params.bypass.value() {
            return;
        }
        let gain = dsp::db_to_gain(self.params.gain.value());
        for c in 0..buffer.num_channels() {
            buffer.channel_mut(c).iter_mut().for_each(|s| *s *= gain);
        }
    }
}

leviathan::export_vst3!(TestGain);
