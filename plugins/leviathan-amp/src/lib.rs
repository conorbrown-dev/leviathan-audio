//! Leviathan Amp: a small high-gain guitar amp, as a working example of the framework.
//!
//! Signal path: input gain, noise gate, a high-pass to tighten the low end, then at four times
//! the sample rate two preamp gain stages, the tone stack and a power amp stage, then back down
//! to the host's rate, the cabinet, a presence shelf and the output level.

pub mod cab;

use leviathan::dsp::{
    shaper, Biquad, BiquadCoefs, Convolver, DcBlocker, NoiseGate, OnePoleLowPass,
};
use leviathan::dsp::{Oversampler, Smoother, ToneStack, ToneStackComponents};
use leviathan::prelude::*;

/// Parameter ids. Never change them once released: saved projects find values by id.
mod id {
    pub const GATE: u32 = 1;
    pub const GAIN: u32 = 2;
    pub const BASS: u32 = 3;
    pub const MID: u32 = 4;
    pub const TREBLE: u32 = 5;
    pub const PRESENCE: u32 = 6;
    pub const LEVEL: u32 = 7;
    pub const CAB: u32 = 8;
    pub const BYPASS: u32 = 9;
}

const GATE_OFF_DB: f32 = -90.0;
const OVERSAMPLING_STAGES: usize = 2;
const CHUNK: usize = 64;

pub struct AmpParams {
    pub gate: FloatParam,
    pub gain: FloatParam,
    pub bass: FloatParam,
    pub mid: FloatParam,
    pub treble: FloatParam,
    pub presence: FloatParam,
    pub level: FloatParam,
    pub cab: BoolParam,
    pub bypass: BoolParam,
}

fn knob(id: u32, name: &str) -> FloatParam {
    FloatParam::new(
        id,
        name,
        5.0,
        FloatRange::Linear {
            min: 0.0,
            max: 10.0,
        },
    )
    .with_digits(1)
}

impl Default for AmpParams {
    fn default() -> Self {
        Self {
            gate: FloatParam::new(
                id::GATE,
                "Gate",
                -70.0,
                FloatRange::Linear {
                    min: GATE_OFF_DB,
                    max: -20.0,
                },
            )
            .with_unit("dB")
            .with_digits(0)
            .with_display(|v| {
                if v <= GATE_OFF_DB {
                    "Off".into()
                } else {
                    format!("{v:.0}")
                }
            }),
            gain: FloatParam::new(
                id::GAIN,
                "Gain",
                6.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: 10.0,
                },
            )
            .with_digits(1),
            bass: knob(id::BASS, "Bass"),
            mid: knob(id::MID, "Mid"),
            treble: knob(id::TREBLE, "Treble"),
            presence: knob(id::PRESENCE, "Presence"),
            level: FloatParam::new(
                id::LEVEL,
                "Level",
                0.0,
                FloatRange::Linear {
                    min: -24.0,
                    max: 12.0,
                },
            )
            .with_unit("dB")
            .with_digits(1),
            cab: BoolParam::new(id::CAB, "Cabinet", true),
            bypass: BoolParam::new(id::BYPASS, "Bypass", false).as_bypass(),
        }
    }
}

impl Params for AmpParams {
    fn params(&self) -> Vec<&dyn Param> {
        vec![
            &self.gate,
            &self.gain,
            &self.bass,
            &self.mid,
            &self.treble,
            &self.presence,
            &self.level,
            &self.cab,
            &self.bypass,
        ]
    }
}

/// Everything one channel needs.
struct Channel {
    tighten: Biquad,
    oversampler: Oversampler,
    stage1_dc: DcBlocker,
    interstage: OnePoleLowPass,
    stage2_dc: DcBlocker,
    tone: ToneStack,
    cab: Convolver,
    presence: Biquad,
}

impl Channel {
    fn new(sample_rate: f64, max_block: usize, ir: &[f32]) -> Self {
        let os_rate = sample_rate * (1 << OVERSAMPLING_STAGES) as f64;
        Self {
            tighten: Biquad::new(BiquadCoefs::high_pass(sample_rate, 90.0, 0.7)),
            oversampler: Oversampler::new(OVERSAMPLING_STAGES, max_block),
            stage1_dc: DcBlocker::new(os_rate),
            interstage: OnePoleLowPass::new(os_rate, 7000.0),
            stage2_dc: DcBlocker::new(os_rate),
            tone: ToneStack::new(ToneStackComponents::british(), os_rate),
            cab: Convolver::new(ir, 128),
            presence: Biquad::new(BiquadCoefs::identity()),
        }
    }

    fn reset(&mut self) {
        self.tighten.reset();
        self.oversampler.reset();
        self.stage1_dc.reset();
        self.interstage.reset();
        self.stage2_dc.reset();
        self.tone.reset();
        self.cab.reset();
        self.presence.reset();
    }
}

/// The knob positions the filters were last set from, so they're only redesigned on change.
#[derive(Clone, Copy, PartialEq)]
struct ToneKnobs {
    bass: f32,
    mid: f32,
    treble: f32,
    presence: f32,
}

pub struct Amp {
    params: Arc<AmpParams>,
    sample_rate: f64,
    channels: Vec<Channel>,
    gate: NoiseGate,
    gate_gain: Vec<f32>,
    drive: Smoother,
    level: Smoother,
    knobs: Option<ToneKnobs>,
}

impl Amp {
    /// Gain knob (0 to 10) to preamp gain: 0 dB to +46 dB.
    fn drive_gain(gain: f32) -> f32 {
        leviathan::dsp::db_to_gain(gain * 4.6)
    }

    fn update_tone(&mut self) {
        let p = &self.params;
        let knobs = ToneKnobs {
            bass: p.bass.value(),
            mid: p.mid.value(),
            treble: p.treble.value(),
            presence: p.presence.value(),
        };
        if self.knobs == Some(knobs) {
            return;
        }
        self.knobs = Some(knobs);
        let presence = BiquadCoefs::high_shelf(
            self.sample_rate,
            3500.0,
            0.7,
            (knobs.presence as f64 - 5.0) * 1.6,
        );
        for ch in &mut self.channels {
            ch.tone.set_knobs(
                knobs.bass as f64 / 10.0,
                knobs.mid as f64 / 10.0,
                knobs.treble as f64 / 10.0,
            );
            ch.presence.set_coefs(presence);
        }
    }
}

impl Plugin for Amp {
    const INFO: PluginInfo = PluginInfo {
        name: "Leviathan Amp",
        vendor: "Leviathan Audio",
        url: "https://github.com/conorbrown-dev/leviathan-audio",
        email: "",
        version: env!("CARGO_PKG_VERSION"),
        class_id: [0x1005C114, 0xE45AED17, 0x5E5000F6, 0xD53B909A],
        categories: "Fx|Distortion",
    };
    type Params = AmpParams;

    fn new(params: Arc<AmpParams>) -> Self {
        Self {
            params,
            sample_rate: 48000.0,
            channels: Vec::new(),
            gate: NoiseGate::default(),
            gate_gain: Vec::new(),
            drive: Smoother::new(1.0),
            level: Smoother::new(1.0),
            knobs: None,
        }
    }

    fn prepare(&mut self, setup: &ProcessSetup) {
        self.sample_rate = setup.sample_rate as f64;
        let ir = cab::generate(self.sample_rate);
        let max_block = setup.max_block_size.min(CHUNK);
        self.channels = (0..setup.channels)
            .map(|_| Channel::new(self.sample_rate, max_block, &ir))
            .collect();
        self.gate
            .configure(setup.sample_rate, -70.0, 6.0, 0.5, 40.0, 60.0);
        self.gate_gain = vec![0.0; CHUNK];
        self.drive.set_ramp(setup.sample_rate, 30.0);
        self.level.set_ramp(setup.sample_rate, 30.0);
        self.knobs = None;
    }

    fn reset(&mut self) {
        self.channels.iter_mut().for_each(Channel::reset);
        self.gate.reset();
        self.drive.reset(Self::drive_gain(self.params.gain.value()));
        self.level
            .reset(leviathan::dsp::db_to_gain(self.params.level.value()));
    }

    fn process(&mut self, buffer: &mut AudioBuffer, _transport: &Transport) {
        if self.params.bypass.value() || self.channels.is_empty() {
            return;
        }
        self.update_tone();
        let gate_db = self.params.gate.value();
        self.gate.set_enabled(gate_db > GATE_OFF_DB);
        self.gate.set_threshold(gate_db, 6.0);
        self.drive
            .set_target(Self::drive_gain(self.params.gain.value()));
        self.level
            .set_target(leviathan::dsp::db_to_gain(self.params.level.value()));
        let cab_on = self.params.cab.value();

        let channels = buffer.num_channels().min(self.channels.len());
        let total = buffer.num_samples();
        let mut start = 0;
        while start < total {
            let len = (total - start).min(CHUNK);
            let mut chunk = buffer.slice_mut(start, len);
            start += len;

            // The gate listens to the loudest channel and opens or closes all of them together.
            for i in 0..len {
                let peak = (0..channels)
                    .map(|c| chunk.channel(c)[i].abs())
                    .fold(0.0, f32::max);
                self.gate_gain[i] = self.gate.next_gain(peak);
            }

            let drive_start = self.drive.current();
            let level_start = self.level.current();
            let drive_end = self.drive.skip(len as u32);
            let level_end = self.level.skip(len as u32);

            for (c, ch) in self.channels.iter_mut().enumerate().take(channels) {
                let data = chunk.channel_mut(c);
                for (i, s) in data.iter_mut().enumerate() {
                    let t = i as f32 / len as f32;
                    let drive = drive_start + (drive_end - drive_start) * t;
                    *s = ch.tighten.process_sample(*s * self.gate_gain[i]) * drive;
                }

                let os = ch.oversampler.upsample(data);
                for s in os.iter_mut() {
                    // Preamp stage one: lopsided, so it adds even harmonics like a triode.
                    let x = ch.stage1_dc.process_sample(shaper::asymmetric(*s, 0.25));
                    // Coupling between stages loses some top end.
                    let x = ch.interstage.process_sample(x) * 3.0;
                    // Preamp stage two.
                    let x = ch.stage2_dc.process_sample(shaper::asymmetric(x, 0.1));
                    // The tone stack sits after the preamp, as in most amps.
                    let x = ch.tone.process_sample(x) * 2.0;
                    // Power amp: a gentler, symmetric clip.
                    *s = shaper::soft_clip(x * 0.8);
                }
                ch.oversampler.downsample(data);

                if cab_on {
                    ch.cab.process_block(data);
                }
                for (i, s) in data.iter_mut().enumerate() {
                    let t = i as f32 / len as f32;
                    let level = level_start + (level_end - level_start) * t;
                    *s = ch.presence.process_sample(*s) * level * 0.5;
                }
            }
        }
    }
}

leviathan::export_vst3!(Amp);

#[cfg(test)]
mod tests {
    use super::*;

    fn run(amp: &mut Amp, input: &[f32]) -> Vec<f32> {
        let mut l = input.to_vec();
        let mut r = input.to_vec();
        let mut slices: [&mut [f32]; 2] = [&mut l, &mut r];
        let mut buffer = AudioBuffer::from_slices(&mut slices);
        amp.process(&mut buffer, &Transport::default());
        l
    }

    fn amp() -> Amp {
        let mut amp = Amp::new(Arc::new(AmpParams::default()));
        amp.prepare(&ProcessSetup {
            sample_rate: 48000.0,
            max_block_size: 512,
            channels: 2,
        });
        amp.reset();
        amp
    }

    #[test]
    fn ids_are_unique() {
        assert!(leviathan::params::check_unique_ids(&AmpParams::default()).is_ok());
    }

    #[test]
    fn plays_a_note() {
        let mut amp = amp();
        let input: Vec<f32> = (0..48000)
            .map(|n| 0.3 * (2.0 * std::f32::consts::PI * 110.0 * n as f32 / 48000.0).sin())
            .collect();
        let mut out = Vec::new();
        for block in input.chunks(500) {
            out.extend(run(&mut amp, block));
        }
        assert!(out.iter().all(|s| s.is_finite()));
        let rms = (out[24000..].iter().map(|s| s * s).sum::<f32>() / 24000.0).sqrt();
        assert!(rms > 0.01 && rms < 1.5, "rms {rms}");
    }

    #[test]
    fn silence_stays_silent() {
        let mut amp = amp();
        let out = run(&mut amp, &[0.0; 4096]);
        assert!(out.iter().all(|s| s.abs() < 1e-6));
    }

    #[test]
    fn gate_closes_on_quiet_hiss() {
        let mut amp = amp();
        amp.params.gate.set_value(-40.0);
        let mut seed = 1u32;
        let hiss: Vec<f32> = (0..48000)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed as f32 / u32::MAX as f32 - 0.5) * 0.002
            })
            .collect();
        let out: Vec<f32> = hiss.chunks(512).flat_map(|b| run(&mut amp, b)).collect();
        let tail = out[40000..].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(tail < 1e-3, "tail {tail}");
    }

    #[test]
    fn bypass_leaves_audio_alone() {
        let mut amp = amp();
        amp.params.bypass.set_value(true);
        let input: Vec<f32> = (0..256).map(|n| (n as f32 * 0.1).sin() * 0.5).collect();
        assert_eq!(run(&mut amp, &input), input);
    }
}
