//! Plugin parameters.
//!
//! Each parameter stores its value as a normalised number from 0 to 1 in an atomic, so the
//! host, the audio thread and any editor can read and write it without locks. The parameter
//! knows how to turn that number into the real ("plain") value and into text.

use std::sync::atomic::{AtomicU64, Ordering};

/// What a host may do with a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamFlags {
    /// The host may record and play back automation for it.
    pub automatable: bool,
    /// It is the plugin's bypass switch.
    pub bypass: bool,
    /// The plugin sets it and the host only shows it.
    pub read_only: bool,
}

impl Default for ParamFlags {
    fn default() -> Self {
        Self {
            automatable: true,
            bypass: false,
            read_only: false,
        }
    }
}

/// The interface every parameter kind shares. Hosts and wrappers only talk to this.
pub trait Param: Send + Sync {
    /// A stable number the host saves in projects. Never change it once you ship.
    fn id(&self) -> u32;
    fn name(&self) -> &str;
    fn short_name(&self) -> &str;
    fn unit(&self) -> &str;
    /// 0 for a continuous parameter, otherwise the number of steps (options minus one).
    fn step_count(&self) -> i32;
    fn flags(&self) -> ParamFlags;
    /// True when the host should show the values as a list of choices.
    fn is_list(&self) -> bool {
        false
    }
    fn default_normalized(&self) -> f64;
    fn normalized(&self) -> f64;
    fn set_normalized(&self, value: f64);
    fn normalized_to_plain(&self, normalized: f64) -> f64;
    fn plain_to_normalized(&self, plain: f64) -> f64;
    /// Text for a normalised value, without the unit.
    fn format_normalized(&self, normalized: f64) -> String;
    /// Reads text typed by the user and returns the normalised value, if it makes sense.
    fn parse_normalized(&self, text: &str) -> Option<f64>;
}

/// The set of parameters a plugin has. The order of the list is the order hosts show.
pub trait Params: Send + Sync + 'static {
    fn params(&self) -> Vec<&dyn Param>;
}

/// Checks that no two parameters share an id. Wrappers call it when a plugin loads.
pub fn check_unique_ids(params: &dyn Params) -> Result<(), u32> {
    let mut seen = std::collections::HashSet::new();
    for p in params.params() {
        if !seen.insert(p.id()) {
            return Err(p.id());
        }
    }
    Ok(())
}

struct AtomicF64(AtomicU64);

impl AtomicF64 {
    fn new(v: f64) -> Self {
        Self(AtomicU64::new(v.to_bits()))
    }
    fn load(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }
    fn store(&self, v: f64) {
        self.0.store(v.to_bits(), Ordering::Relaxed)
    }
}

/// How a float parameter's 0-1 position maps to its real value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FloatRange {
    /// Evenly spread from `min` to `max`.
    Linear { min: f32, max: f32 },
    /// Spread with a curve. A `factor` below 1 gives the low end more of the knob's travel
    /// (good for frequencies and times); above 1 gives the high end more.
    Skewed { min: f32, max: f32, factor: f32 },
}

impl FloatRange {
    /// A skewed range whose knob midpoint lands on `center`.
    pub fn skewed_around(min: f32, max: f32, center: f32) -> Self {
        let frac = ((center - min) / (max - min)).clamp(1.0e-6, 1.0 - 1.0e-6);
        Self::Skewed {
            min,
            max,
            factor: 0.5f32.ln() / frac.ln(),
        }
    }

    pub fn min(&self) -> f32 {
        match *self {
            Self::Linear { min, .. } | Self::Skewed { min, .. } => min,
        }
    }

    pub fn max(&self) -> f32 {
        match *self {
            Self::Linear { max, .. } | Self::Skewed { max, .. } => max,
        }
    }

    pub fn to_plain(&self, normalized: f64) -> f64 {
        let n = normalized.clamp(0.0, 1.0);
        match *self {
            Self::Linear { min, max } => min as f64 + (max - min) as f64 * n,
            Self::Skewed { min, max, factor } => {
                min as f64 + (max - min) as f64 * n.powf(1.0 / factor as f64)
            }
        }
    }

    pub fn to_normalized(&self, plain: f64) -> f64 {
        let (min, max) = (self.min() as f64, self.max() as f64);
        let frac = ((plain - min) / (max - min)).clamp(0.0, 1.0);
        match *self {
            Self::Linear { .. } => frac,
            Self::Skewed { factor, .. } => frac.powf(factor as f64),
        }
    }
}

/// A continuous parameter such as gain, frequency or mix.
pub struct FloatParam {
    id: u32,
    name: String,
    short_name: String,
    unit: String,
    range: FloatRange,
    default: f32,
    digits: usize,
    display: Option<fn(f32) -> String>,
    flags: ParamFlags,
    value: AtomicF64,
}

impl FloatParam {
    pub fn new(id: u32, name: &str, default: f32, range: FloatRange) -> Self {
        let normalized = range.to_normalized(default as f64);
        Self {
            id,
            name: name.to_owned(),
            short_name: name.to_owned(),
            unit: String::new(),
            range,
            default,
            digits: 2,
            display: None,
            flags: ParamFlags::default(),
            value: AtomicF64::new(normalized),
        }
    }

    /// Sets the unit hosts show after the value, such as "dB" or "Hz".
    pub fn with_unit(mut self, unit: &str) -> Self {
        self.unit = unit.to_owned();
        self
    }

    /// Sets a shorter name for hosts with little room.
    pub fn with_short_name(mut self, short: &str) -> Self {
        self.short_name = short.to_owned();
        self
    }

    /// Sets how many decimal places the value shows with.
    pub fn with_digits(mut self, digits: usize) -> Self {
        self.digits = digits;
        self
    }

    /// Replaces the number shown with your own text, such as "Off" at the bottom of a range.
    pub fn with_display(mut self, display: fn(f32) -> String) -> Self {
        self.display = Some(display);
        self
    }

    pub fn with_flags(mut self, flags: ParamFlags) -> Self {
        self.flags = flags;
        self
    }

    /// The current real value. Cheap enough to call every block.
    pub fn value(&self) -> f32 {
        self.range.to_plain(self.value.load()) as f32
    }

    /// Sets the real value from inside the plugin.
    pub fn set_value(&self, plain: f32) {
        self.value.store(self.range.to_normalized(plain as f64));
    }

    pub fn default_value(&self) -> f32 {
        self.default
    }

    pub fn range(&self) -> FloatRange {
        self.range
    }
}

impl Param for FloatParam {
    fn id(&self) -> u32 {
        self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn short_name(&self) -> &str {
        &self.short_name
    }
    fn unit(&self) -> &str {
        &self.unit
    }
    fn step_count(&self) -> i32 {
        0
    }
    fn flags(&self) -> ParamFlags {
        self.flags
    }
    fn default_normalized(&self) -> f64 {
        self.range.to_normalized(self.default as f64)
    }
    fn normalized(&self) -> f64 {
        self.value.load()
    }
    fn set_normalized(&self, value: f64) {
        self.value.store(value.clamp(0.0, 1.0));
    }
    fn normalized_to_plain(&self, normalized: f64) -> f64 {
        self.range.to_plain(normalized)
    }
    fn plain_to_normalized(&self, plain: f64) -> f64 {
        self.range.to_normalized(plain)
    }
    fn format_normalized(&self, normalized: f64) -> String {
        let plain = self.range.to_plain(normalized) as f32;
        match self.display {
            Some(f) => f(plain),
            None => format!("{:.*}", self.digits, plain),
        }
    }
    fn parse_normalized(&self, text: &str) -> Option<f64> {
        let text = text.trim();
        let text = text.strip_suffix(self.unit.as_str()).unwrap_or(text).trim();
        let plain: f64 = text.parse().ok()?;
        plain.is_finite().then(|| self.range.to_normalized(plain))
    }
}

/// An on/off switch.
pub struct BoolParam {
    id: u32,
    name: String,
    default: bool,
    flags: ParamFlags,
    value: AtomicF64,
}

impl BoolParam {
    pub fn new(id: u32, name: &str, default: bool) -> Self {
        Self {
            id,
            name: name.to_owned(),
            default,
            flags: ParamFlags::default(),
            value: AtomicF64::new(if default { 1.0 } else { 0.0 }),
        }
    }

    /// Marks it as the plugin's bypass switch, so hosts can use it for their bypass button.
    pub fn as_bypass(mut self) -> Self {
        self.flags.bypass = true;
        self
    }

    pub fn value(&self) -> bool {
        self.value.load() >= 0.5
    }

    pub fn set_value(&self, on: bool) {
        self.value.store(if on { 1.0 } else { 0.0 });
    }
}

impl Param for BoolParam {
    fn id(&self) -> u32 {
        self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn short_name(&self) -> &str {
        &self.name
    }
    fn unit(&self) -> &str {
        ""
    }
    fn step_count(&self) -> i32 {
        1
    }
    fn flags(&self) -> ParamFlags {
        self.flags
    }
    fn default_normalized(&self) -> f64 {
        if self.default {
            1.0
        } else {
            0.0
        }
    }
    fn normalized(&self) -> f64 {
        self.value.load()
    }
    fn set_normalized(&self, value: f64) {
        self.value.store(if value >= 0.5 { 1.0 } else { 0.0 });
    }
    fn normalized_to_plain(&self, normalized: f64) -> f64 {
        if normalized >= 0.5 {
            1.0
        } else {
            0.0
        }
    }
    fn plain_to_normalized(&self, plain: f64) -> f64 {
        if plain >= 0.5 {
            1.0
        } else {
            0.0
        }
    }
    fn format_normalized(&self, normalized: f64) -> String {
        if normalized >= 0.5 { "On" } else { "Off" }.to_owned()
    }
    fn parse_normalized(&self, text: &str) -> Option<f64> {
        match text.trim().to_ascii_lowercase().as_str() {
            "on" | "true" | "yes" | "1" => Some(1.0),
            "off" | "false" | "no" | "0" => Some(0.0),
            _ => None,
        }
    }
}

/// A pick from a fixed list, such as an amp channel or a cab model.
pub struct ChoiceParam {
    id: u32,
    name: String,
    options: Vec<String>,
    default: usize,
    flags: ParamFlags,
    value: AtomicF64,
}

impl ChoiceParam {
    pub fn new(id: u32, name: &str, options: &[&str], default: usize) -> Self {
        assert!(options.len() >= 2, "a choice needs at least two options");
        let default = default.min(options.len() - 1);
        let p = Self {
            id,
            name: name.to_owned(),
            options: options.iter().map(|s| (*s).to_owned()).collect(),
            default,
            flags: ParamFlags::default(),
            value: AtomicF64::new(0.0),
        };
        p.set_index(default);
        p
    }

    /// The index of the chosen option.
    pub fn index(&self) -> usize {
        self.index_of(self.value.load())
    }

    pub fn set_index(&self, index: usize) {
        self.value.store(self.normalized_of(index));
    }

    pub fn options(&self) -> &[String] {
        &self.options
    }

    fn index_of(&self, normalized: f64) -> usize {
        let steps = (self.options.len() - 1) as f64;
        (normalized.clamp(0.0, 1.0) * steps).round() as usize
    }

    fn normalized_of(&self, index: usize) -> f64 {
        index.min(self.options.len() - 1) as f64 / (self.options.len() - 1) as f64
    }
}

impl Param for ChoiceParam {
    fn id(&self) -> u32 {
        self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn short_name(&self) -> &str {
        &self.name
    }
    fn unit(&self) -> &str {
        ""
    }
    fn step_count(&self) -> i32 {
        (self.options.len() - 1) as i32
    }
    fn flags(&self) -> ParamFlags {
        self.flags
    }
    fn is_list(&self) -> bool {
        true
    }
    fn default_normalized(&self) -> f64 {
        self.normalized_of(self.default)
    }
    fn normalized(&self) -> f64 {
        self.value.load()
    }
    fn set_normalized(&self, value: f64) {
        self.value.store(self.normalized_of(self.index_of(value)));
    }
    fn normalized_to_plain(&self, normalized: f64) -> f64 {
        self.index_of(normalized) as f64
    }
    fn plain_to_normalized(&self, plain: f64) -> f64 {
        self.normalized_of(plain.max(0.0).round() as usize)
    }
    fn format_normalized(&self, normalized: f64) -> String {
        self.options[self.index_of(normalized)].clone()
    }
    fn parse_normalized(&self, text: &str) -> Option<f64> {
        let text = text.trim();
        self.options
            .iter()
            .position(|o| o.eq_ignore_ascii_case(text))
            .map(|i| self.normalized_of(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_ranges_round_trip() {
        let lin = FloatParam::new(
            0,
            "Gain",
            0.0,
            FloatRange::Linear {
                min: -12.0,
                max: 12.0,
            },
        );
        assert_eq!(lin.normalized(), 0.5);
        lin.set_normalized(0.75);
        assert_eq!(lin.value(), 6.0);
        let skew = FloatRange::skewed_around(20.0, 20000.0, 1000.0);
        assert!((skew.to_plain(0.5) - 1000.0).abs() < 0.01);
        for n in [0.0, 0.1, 0.33, 0.9, 1.0] {
            assert!((skew.to_normalized(skew.to_plain(n)) - n).abs() < 1e-9);
        }
    }

    #[test]
    fn text_round_trips() {
        let p = FloatParam::new(
            1,
            "Level",
            -6.0,
            FloatRange::Linear {
                min: -30.0,
                max: 6.0,
            },
        )
        .with_unit("dB")
        .with_digits(1);
        assert_eq!(p.format_normalized(p.normalized()), "-6.0");
        let n = p.parse_normalized("3 dB").unwrap();
        assert!((p.normalized_to_plain(n) - 3.0).abs() < 1e-6);
        assert!(p.parse_normalized("loud").is_none());

        let b = BoolParam::new(2, "Cab", true);
        assert_eq!(b.format_normalized(b.normalized()), "On");
        assert_eq!(b.parse_normalized("off"), Some(0.0));

        let c = ChoiceParam::new(3, "Stack", &["American", "British"], 1);
        assert_eq!(c.index(), 1);
        assert_eq!(c.format_normalized(0.2), "American");
        assert_eq!(c.parse_normalized("british"), Some(1.0));
    }

    #[test]
    fn duplicate_ids_are_caught() {
        struct Two(FloatParam, BoolParam);
        impl Params for Two {
            fn params(&self) -> Vec<&dyn Param> {
                vec![&self.0, &self.1]
            }
        }
        let two = Two(
            FloatParam::new(5, "A", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 }),
            BoolParam::new(5, "B", false),
        );
        assert_eq!(check_unique_ids(&two), Err(5));
    }
}
