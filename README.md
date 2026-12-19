# Leviathan

A slim Rust library for building audio plugins, aimed first at guitar amp sims, with room to
grow into saturation, delay, reverb and other effects. It builds VST3 plugins.

It's licensed **MIT OR Apache-2.0**, so plugins built on it can be sold closed-source.

## What's in it

| Crate | What it is |
| --- | --- |
| `leviathan-dsp` | Building blocks with no plugin-format code in them: filters, oversampling, waveshapers, a tone stack model, cabinet convolution, a noise gate, a delay line and parameter smoothing. |
| `leviathan` | The plugin side: the `Plugin` and `Params` traits, parameter types, saving and loading state, and the VST3 wrapper (`export_vst3!`). It re-exports `leviathan-dsp` as `leviathan::dsp`. |
| `testing/leviathan-test-gain` | A minimal gain plugin used only to test the VST3 wrapper with Steinberg's validator. It isn't meant to ship. |
| `xtask` | `cargo xtask bundle <crate>` packs a built plugin into a `.vst3` folder. |

### The DSP blocks

- **Biquad filters** (`Biquad`, `BiquadCoefs`): low and high pass, band pass, notch, peaking
  and shelving EQ, from Robert Bristow-Johnson's *Audio EQ Cookbook*.
- **One-pole filters and a DC blocker**: cheap smoothing and offset removal.
- **Oversampling** (`Oversampler`): 2x, 4x or 8x, using chains of all-pass filters (the
  polyphase half-band design from Valenzuela and Constantinides, 1983). Distortion creates
  new high frequencies; running it at a higher rate gives those room so they don't fold back
  down as harsh, out-of-tune tones. The first stage keeps aliasing more than 110 dB down.
- **Waveshapers** (`dsp::shaper`): tanh, a fast tanh, soft and hard clipping, arctangent, and
  a lopsided curve that adds even harmonics the way a triode does.
- **Tone stack** (`ToneStack`): a model of the classic three-knob bass/mid/treble circuit,
  from Yeh and Smith's 2006 DAFx paper, with American and British part values. The knobs
  interact the way they do on a real amp.
- **Convolution** (`Convolver`): runs a cabinet impulse response with no added latency. It
  handles the start of the response directly and the rest in FFT blocks.
- **Noise gate** (`NoiseGate`): opens and closes at different levels, so it doesn't chatter,
  with attack, hold and release.
- **Delay line** (`DelayLine`): with smooth in-between reads, ready for delay, chorus and
  reverb work.
- **Smoother**: ramps parameter changes so knob moves don't click.

## Writing a plugin

Make a parameters type and a plugin type, then export it:

```rust
use leviathan::prelude::*;

pub struct GainParams {
    gain: FloatParam,
}

impl Default for GainParams {
    fn default() -> Self {
        Self {
            gain: FloatParam::new(1, "Gain", 0.0, FloatRange::Linear { min: -24.0, max: 24.0 })
                .with_unit("dB"),
        }
    }
}

impl Params for GainParams {
    fn params(&self) -> Vec<&dyn Param> {
        vec![&self.gain]
    }
}

pub struct Gain {
    params: Arc<GainParams>,
}

impl Plugin for Gain {
    const INFO: PluginInfo = PluginInfo {
        name: "My Gain",
        vendor: "Me",
        url: "",
        email: "",
        version: "0.1.0",
        // Make your own random id and never change it after release.
        class_id: [0x12345678, 0x9ABCDEF0, 0x12345678, 0x9ABCDEF0],
        categories: "Fx",
    };
    type Params = GainParams;

    fn new(params: Arc<GainParams>) -> Self {
        Self { params }
    }

    fn prepare(&mut self, _setup: &ProcessSetup) {}

    fn process(&mut self, buffer: &mut AudioBuffer, _transport: &Transport) {
        let gain = dsp::db_to_gain(self.params.gain.value());
        for c in 0..buffer.num_channels() {
            buffer.channel_mut(c).iter_mut().for_each(|s| *s *= gain);
        }
    }
}

leviathan::export_vst3!(Gain);
```

The crate needs `crate-type = ["cdylib"]` in its `Cargo.toml`. Parameter ids are how hosts
find saved values, so keep them stable once you ship.

How the pieces fit:

- The host owns the parameter values; your plugin reads them with `.value()` each block. Reads
  are lock-free, so they're safe on the audio thread.
- `prepare` runs before audio starts, whenever the sample rate or block size changes.
  Allocate there. `process` must not allocate, lock or wait.
- Saved state is every parameter's id and value. Unknown ids are skipped when loading, so
  adding parameters later keeps old projects working.
- Mono and stereo are both supported, with the same channel count in and out.

## Building

```sh
cargo test --workspace
cargo xtask bundle <your-plugin-crate> --release
```

The bundle lands in `target/bundled/<Your Plugin Name>.vst3`, named from the crate (`my-amp` becomes `My Amp`). Copy it to your VST3 folder:

- Windows: `C:\Program Files\Common Files\VST3`
- macOS: `~/Library/Audio/Plug-Ins/VST3`
- Linux: `~/.vst3`

On macOS, plugins you sell need signing and notarising; that isn't set up here.

## Using Leviathan from your own repository

A plugin doesn't have to live in this repo. In its own workspace:

1. Depend on the library from Git:

   ```toml
   [dependencies]
   leviathan = { git = "https://github.com/conorbrown-dev/leviathan-audio", branch = "main" }
   ```

   `cargo update -p leviathan` pulls the newest `main` later.
2. Copy this repo's `xtask` folder into the workspace and add it as a member. It has no
   dependencies. It reads `version`, `edition` and `license` from your workspace's
   `[workspace.package]` table, so set those three.
3. Add the alias from this repo's `.cargo/config.toml`, so `cargo xtask bundle <your-crate> --release`
   works there too. The bundle lands in your workspace's `target/bundled`.

Give the plugin crate `crate-type = ["cdylib", "rlib"]`: the `cdylib` is what hosts load, and
the `rlib` lets tests and examples create the plugin type directly and run audio through it
with `AudioBuffer::from_slices`.

## What it doesn't do yet

- **No plugin window.** Hosts show their own generic panel of the parameters.
- **Saved state is parameter values only.** Anything else, such as which impulse response file
  was loaded, isn't saved with a project yet.
- **32-bit float audio only.** Hosts running at 64 bits convert for you.
- **VST3 only.** No standalone app, CLAP or Audio Unit.
- **The same channel count in and out**, mono or stereo.
- **No macOS signing or notarising** (see above).

## Testing with Steinberg's validator

CI builds the validator from the [VST3 SDK](https://github.com/steinbergmedia/vst3sdk)
(MIT licensed) on Windows, macOS and Linux and runs it against the test gain plugin.

## Licensing

Leviathan is yours to use under either the MIT licence or the Apache 2.0 licence. Neither asks
you to publish your plugin's source code. Each asks you to keep its copyright and licence notice
with what you ship, for example in an "about" box or a licences file.

It was written from scratch for this purpose. No code was taken from JUCE or from the earlier
AGPL port of JUCE, which now lives in its own repository,
[conorbrown-dev/juce-rust-port](https://github.com/conorbrown-dev/juce-rust-port), and is a
separate work under its own licence. (This repo's `juce-port` branch is an older copy of it,
due to be deleted.) The DSP comes from published papers and textbook methods, credited above.

Everything it depends on is under permissive licences:

| Dependency | Licence | Used for |
| --- | --- | --- |
| `vst3` (coupler-rs) | MIT OR Apache-2.0 | VST3 bindings, generated from Steinberg's MIT-licensed headers |
| `com-scrape-types` | MIT OR Apache-2.0 | COM support for the bindings |
| `realfft`, `rustfft` | MIT / MIT OR Apache-2.0 | FFTs for convolution |
| `num-complex`, `num-traits`, `num-integer`, `primal-check`, `strength_reduce`, `transpose` | MIT OR Apache-2.0 | used by `rustfft` |

No impulse response files are included. If you add recorded impulse responses later, check
each one's licence before you ship it.

The `vst3-sys` crate is GPL-licensed and is deliberately not used.

### Worth checking with a lawyer before selling

This isn't legal advice. Before selling plugins, it's worth confirming:

- **The VST name and logo.** The SDK's code is MIT, but "VST" is Steinberg's trademark. Using
  the name or logo is optional, but if you say your plugin is "VST3", Steinberg's usage
  guidelines (in the SDK as `VST3_Usage_Guidelines.pdf`) ask for their VST Compatible Logo on
  each product web page, in its documentation and packaging, and in its about box.
- **That the earlier AGPL port doesn't reach this code.** This library was written without
  copying it, and this repo's history for `main` starts fresh. If anyone else contributed to
  the AGPL port, a lawyer can confirm nothing more is needed.
- **Notices in your installers.** Include the MIT or Apache notice for Leviathan and for its
  dependencies (`cargo about` or `cargo deny` can list them).

## Adding effects

The plan is to keep plugin-format code out of `leviathan-dsp` so new effects are just more
blocks. Saturation can use the waveshapers and oversampler as they are. Delay can build on
`DelayLine` and `Smoother`. A reverb (for example a feedback delay network) would add a new
module built from `DelayLine`, `OnePoleLowPass` and all-pass filters.
