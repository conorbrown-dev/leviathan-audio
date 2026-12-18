//! The plugin object a host talks to: audio processing, parameters and saved state in one.

use super::text::{copy_wstr, read_wstr};
use crate::buffer::{AudioBuffer, MAX_CHANNELS};
use crate::params::{Param, Params};
use crate::plugin::{Plugin, ProcessSetup, Transport};
use crate::state;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComRef};

/// One parameter, found by id without allocating.
struct ParamEntry {
    id: u32,
    param: &'static dyn Param,
}

pub struct Component<P: Plugin> {
    // `table` borrows from `params`; it is declared first so it is dropped first.
    table: Vec<ParamEntry>,
    params: Arc<P::Params>,
    plugin: Mutex<P>,
    setup: Mutex<ProcessSetup>,
    channels: AtomicUsize,
    latency: AtomicU32,
    tail: AtomicU32,
    active: AtomicBool,
    handler: Mutex<Option<ComPtr<IComponentHandler>>>,
}

impl<P: Plugin> Class for Component<P> {
    type Interfaces = (
        IComponent,
        IAudioProcessor,
        IProcessContextRequirements,
        IEditController,
    );
}

impl<P: Plugin> Component<P> {
    pub fn new() -> Self {
        let params: Arc<P::Params> = Arc::new(P::Params::default());
        if let Err(id) = crate::params::check_unique_ids(&*params) {
            panic!("{}: parameter id {id} is used twice", P::INFO.name);
        }
        let table = params
            .params()
            .into_iter()
            .map(|p| ParamEntry {
                id: p.id(),
                // SAFETY: the parameters live inside `params`, which this struct keeps alive
                // for longer than `table` (fields drop in order), and never moves (it's in an
                // Arc).
                param: unsafe { std::mem::transmute::<&dyn Param, &'static dyn Param>(p) },
            })
            .collect();
        let plugin = P::new(params.clone());
        Self {
            table,
            params,
            plugin: Mutex::new(plugin),
            setup: Mutex::new(ProcessSetup::default()),
            channels: AtomicUsize::new(2),
            latency: AtomicU32::new(0),
            tail: AtomicU32::new(0),
            active: AtomicBool::new(false),
            handler: Mutex::new(None),
        }
    }

    fn param(&self, id: u32) -> Option<&'static dyn Param> {
        self.table.iter().find(|e| e.id == id).map(|e| e.param)
    }

    fn arrangement(&self) -> SpeakerArrangement {
        if self.channels.load(Ordering::Relaxed) == 1 {
            SpeakerArr::kMono
        } else {
            SpeakerArr::kStereo
        }
    }

    unsafe fn read_stream(stream: *mut IBStream) -> Option<Vec<u8>> {
        let stream = ComRef::from_raw(stream)?;
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let mut read = 0;
            let result = stream.read(
                chunk.as_mut_ptr() as *mut c_void,
                chunk.len() as int32,
                &mut read,
            );
            if result != kResultOk || read <= 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..read as usize]);
            if bytes.len() > 16 << 20 {
                return None;
            }
        }
        Some(bytes)
    }

    unsafe fn load_state(&self, stream: *mut IBStream) -> tresult {
        let Some(bytes) = Self::read_stream(stream) else {
            return kInvalidArgument;
        };
        match state::load(&*self.params, &bytes) {
            Ok(_) => kResultOk,
            Err(_) => kResultFalse,
        }
    }

    /// Tells the host that parameter values changed outside its control (after loading state).
    unsafe fn notify_values_changed(&self) {
        if let Ok(handler) = self.handler.lock() {
            if let Some(handler) = handler.as_ref() {
                handler.restartComponent(RestartFlags_::kParamValuesChanged as int32);
            }
        }
    }

    unsafe fn apply_param_changes(&self, changes: *mut IParameterChanges) {
        let Some(changes) = ComRef::from_raw(changes) else {
            return;
        };
        for i in 0..changes.getParameterCount() {
            let Some(queue) = ComRef::from_raw(changes.getParameterData(i)) else {
                continue;
            };
            let points = queue.getPointCount();
            if points <= 0 {
                continue;
            }
            let mut offset = 0;
            let mut value = 0.0;
            if queue.getPoint(points - 1, &mut offset, &mut value) == kResultOk {
                if let Some(p) = self.param(queue.getParameterId()) {
                    p.set_normalized(value.clamp(0.0, 1.0));
                }
            }
        }
    }
}

unsafe fn transport_from(context: *const ProcessContext) -> Transport {
    use ProcessContext_::StatesAndFlags_::*;
    let Some(ctx) = context.as_ref() else {
        return Transport::default();
    };
    let has = |flag: ProcessContext_::StatesAndFlags| ctx.state & flag as u32 != 0;
    Transport {
        playing: has(kPlaying),
        tempo: has(kTempoValid).then_some(ctx.tempo),
        position_quarters: has(kProjectTimeMusicValid).then_some(ctx.projectTimeMusic),
        time_signature: has(kTimeSigValid)
            .then_some((ctx.timeSigNumerator, ctx.timeSigDenominator)),
    }
}

impl<P: Plugin> IPluginBaseTrait for Component<P> {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        if let Ok(mut handler) = self.handler.lock() {
            *handler = None;
        }
        kResultOk
    }
}

impl<P: Plugin> IComponentTrait for Component<P> {
    unsafe fn getControllerClassId(&self, _class_id: *mut TUID) -> tresult {
        // This object is its own controller.
        kResultFalse
    }

    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, media: MediaType, _dir: BusDirection) -> int32 {
        if media == MediaTypes_::kAudio as MediaType {
            1
        } else {
            0
        }
    }

    unsafe fn getBusInfo(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: int32,
        bus: *mut BusInfo,
    ) -> tresult {
        if media != MediaTypes_::kAudio as MediaType || index != 0 || bus.is_null() {
            return kInvalidArgument;
        }
        let bus = &mut *bus;
        bus.mediaType = media;
        bus.direction = dir;
        bus.channelCount = self.channels.load(Ordering::Relaxed) as int32;
        let name = if dir == BusDirections_::kInput as BusDirection {
            "Input"
        } else {
            "Output"
        };
        copy_wstr(name, &mut bus.name);
        bus.busType = BusTypes_::kMain as BusType;
        bus.flags = BusInfo_::BusFlags_::kDefaultActive as uint32;
        kResultOk
    }

    unsafe fn getRoutingInfo(
        &self,
        _in_info: *mut RoutingInfo,
        _out_info: *mut RoutingInfo,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(
        &self,
        media: MediaType,
        _dir: BusDirection,
        index: int32,
        _state: TBool,
    ) -> tresult {
        if media == MediaTypes_::kAudio as MediaType && index == 0 {
            kResultOk
        } else {
            kInvalidArgument
        }
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        let active = state != 0;
        if active {
            let mut setup = match self.setup.lock() {
                Ok(s) => *s,
                Err(_) => return kResultFalse,
            };
            setup.channels = self.channels.load(Ordering::Relaxed);
            let Ok(mut plugin) = self.plugin.lock() else {
                return kResultFalse;
            };
            plugin.prepare(&setup);
            plugin.reset();
            let latency = plugin.latency_samples();
            let old = self.latency.swap(latency, Ordering::Relaxed);
            self.tail.store(plugin.tail_samples(), Ordering::Relaxed);
            drop(plugin);
            if old != latency {
                if let Ok(handler) = self.handler.lock() {
                    if let Some(handler) = handler.as_ref() {
                        handler.restartComponent(RestartFlags_::kLatencyChanged as int32);
                    }
                }
            }
        }
        self.active.store(active, Ordering::Relaxed);
        kResultOk
    }

    unsafe fn setState(&self, stream: *mut IBStream) -> tresult {
        let result = self.load_state(stream);
        if result == kResultOk {
            self.notify_values_changed();
        }
        result
    }

    unsafe fn getState(&self, stream: *mut IBStream) -> tresult {
        let Some(stream) = ComRef::from_raw(stream) else {
            return kInvalidArgument;
        };
        let bytes = state::save(&*self.params);
        let mut written = 0;
        let result = stream.write(
            bytes.as_ptr() as *mut c_void,
            bytes.len() as int32,
            &mut written,
        );
        if result == kResultOk && written as usize == bytes.len() {
            kResultOk
        } else {
            kResultFalse
        }
    }
}

impl<P: Plugin> IAudioProcessorTrait for Component<P> {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        num_ins: int32,
        outputs: *mut SpeakerArrangement,
        num_outs: int32,
    ) -> tresult {
        if num_ins != 1 || num_outs != 1 || inputs.is_null() || outputs.is_null() {
            return kResultFalse;
        }
        let (input, output) = (*inputs, *outputs);
        if input != output {
            return kResultFalse;
        }
        let channels = match input {
            SpeakerArr::kMono => 1,
            SpeakerArr::kStereo => 2,
            _ => return kResultFalse,
        };
        if self.active.load(Ordering::Relaxed) {
            return kResultFalse;
        }
        self.channels.store(channels, Ordering::Relaxed);
        kResultTrue
    }

    unsafe fn getBusArrangement(
        &self,
        _dir: BusDirection,
        index: int32,
        arr: *mut SpeakerArrangement,
    ) -> tresult {
        if index != 0 || arr.is_null() {
            return kInvalidArgument;
        }
        *arr = self.arrangement();
        kResultOk
    }

    unsafe fn canProcessSampleSize(&self, size: int32) -> tresult {
        if size == SymbolicSampleSizes_::kSample32 as int32 {
            kResultTrue
        } else {
            kResultFalse
        }
    }

    unsafe fn getLatencySamples(&self) -> uint32 {
        self.latency.load(Ordering::Relaxed)
    }

    unsafe fn setupProcessing(&self, setup: *mut vst3::Steinberg::Vst::ProcessSetup) -> tresult {
        let Some(setup) = setup.as_ref() else {
            return kInvalidArgument;
        };
        if setup.symbolicSampleSize != SymbolicSampleSizes_::kSample32 as int32 {
            return kResultFalse;
        }
        if setup.sampleRate <= 0.0 || setup.maxSamplesPerBlock <= 0 {
            return kInvalidArgument;
        }
        let Ok(mut current) = self.setup.lock() else {
            return kResultFalse;
        };
        current.sample_rate = setup.sampleRate as f32;
        current.max_block_size = setup.maxSamplesPerBlock as usize;
        kResultOk
    }

    unsafe fn setProcessing(&self, _state: TBool) -> tresult {
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        let Some(data) = data.as_mut() else {
            return kInvalidArgument;
        };
        self.apply_param_changes(data.inputParameterChanges);

        let num_samples = data.numSamples.max(0) as usize;
        if num_samples == 0 || data.numOutputs < 1 || data.outputs.is_null() {
            return kResultOk;
        }
        if data.symbolicSampleSize != SymbolicSampleSizes_::kSample32 as int32 {
            return kResultFalse;
        }

        let output = &mut *data.outputs;
        let out_channels = (output.numChannels.max(0) as usize).min(MAX_CHANNELS);
        let out_ptrs = output.__field0.channelBuffers32;
        if out_ptrs.is_null() || out_channels == 0 {
            return kResultOk;
        }
        let mut ptrs = [std::ptr::null_mut::<f32>(); MAX_CHANNELS];
        for (c, ptr) in ptrs.iter_mut().enumerate().take(out_channels) {
            *ptr = *out_ptrs.add(c);
            if ptr.is_null() {
                return kInvalidArgument;
            }
        }

        // Copy the input to the output so the plugin can work in place.
        let (in_ptrs, in_channels) = if data.numInputs >= 1 && !data.inputs.is_null() {
            let input = &*data.inputs;
            (
                input.__field0.channelBuffers32,
                input.numChannels.max(0) as usize,
            )
        } else {
            (std::ptr::null_mut(), 0)
        };
        for (c, &dst) in ptrs.iter().enumerate().take(out_channels) {
            let src = if c < in_channels && !in_ptrs.is_null() {
                *in_ptrs.add(c)
            } else {
                std::ptr::null_mut()
            };
            if src.is_null() {
                std::ptr::write_bytes(dst, 0, num_samples);
            } else if src != dst {
                std::ptr::copy(src, dst, num_samples);
            }
        }
        output.silenceFlags = 0;

        let transport = transport_from(data.processContext);
        // A host only calls `process` between setActive calls, so the lock is free; if it
        // somehow isn't, pass the audio through rather than wait on the audio thread.
        let Ok(mut plugin) = self.plugin.try_lock() else {
            return kResultOk;
        };
        let max_block = self
            .setup
            .try_lock()
            .map(|s| s.max_block_size)
            .unwrap_or(num_samples)
            .max(1);
        let mut buffer = AudioBuffer::from_raw(&ptrs[..out_channels], num_samples);
        let mut start = 0;
        while start < num_samples {
            let len = (num_samples - start).min(max_block);
            plugin.process(&mut buffer.slice_mut(start, len), &transport);
            start += len;
        }
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> uint32 {
        self.tail.load(Ordering::Relaxed)
    }
}

impl<P: Plugin> IProcessContextRequirementsTrait for Component<P> {
    unsafe fn getProcessContextRequirements(&self) -> uint32 {
        use IProcessContextRequirements_::Flags_::*;
        (kNeedTempo | kNeedTransportState | kNeedProjectTimeMusic | kNeedTimeSignature) as uint32
    }
}

impl<P: Plugin> IEditControllerTrait for Component<P> {
    unsafe fn setComponentState(&self, stream: *mut IBStream) -> tresult {
        // Same object, same parameters: the values are already in place after setState, but
        // a host may call this on its own, so apply them again.
        self.load_state(stream)
    }

    unsafe fn setState(&self, _stream: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getState(&self, _stream: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getParameterCount(&self) -> int32 {
        self.table.len() as int32
    }

    unsafe fn getParameterInfo(&self, index: int32, info: *mut ParameterInfo) -> tresult {
        let Some(entry) = usize::try_from(index).ok().and_then(|i| self.table.get(i)) else {
            return kInvalidArgument;
        };
        let Some(info) = info.as_mut() else {
            return kInvalidArgument;
        };
        let p = entry.param;
        info.id = p.id();
        copy_wstr(p.name(), &mut info.title);
        copy_wstr(p.short_name(), &mut info.shortTitle);
        copy_wstr(p.unit(), &mut info.units);
        info.stepCount = p.step_count();
        info.defaultNormalizedValue = p.default_normalized();
        info.unitId = 0;
        use ParameterInfo_::ParameterFlags_::*;
        let flags = p.flags();
        let mut bits = 0;
        if flags.automatable {
            bits |= kCanAutomate as int32;
        }
        if flags.bypass {
            bits |= kIsBypass as int32;
        }
        if flags.read_only {
            bits |= kIsReadOnly as int32;
        }
        if p.is_list() {
            bits |= kIsList as int32;
        }
        info.flags = bits;
        kResultOk
    }

    unsafe fn getParamStringByValue(
        &self,
        id: ParamID,
        value: ParamValue,
        string: *mut String128,
    ) -> tresult {
        let (Some(p), Some(string)) = (self.param(id), string.as_mut()) else {
            return kInvalidArgument;
        };
        copy_wstr(&p.format_normalized(value.clamp(0.0, 1.0)), string);
        kResultOk
    }

    unsafe fn getParamValueByString(
        &self,
        id: ParamID,
        string: *mut TChar,
        value: *mut ParamValue,
    ) -> tresult {
        let Some(p) = self.param(id) else {
            return kInvalidArgument;
        };
        if string.is_null() || value.is_null() {
            return kInvalidArgument;
        }
        match p.parse_normalized(&read_wstr(string)) {
            Some(v) => {
                *value = v.clamp(0.0, 1.0);
                kResultOk
            }
            None => kResultFalse,
        }
    }

    unsafe fn normalizedParamToPlain(&self, id: ParamID, value: ParamValue) -> ParamValue {
        self.param(id)
            .map_or(value, |p| p.normalized_to_plain(value))
    }

    unsafe fn plainParamToNormalized(&self, id: ParamID, plain: ParamValue) -> ParamValue {
        self.param(id)
            .map_or(plain, |p| p.plain_to_normalized(plain))
    }

    unsafe fn getParamNormalized(&self, id: ParamID) -> ParamValue {
        self.param(id).map_or(0.0, |p| p.normalized())
    }

    unsafe fn setParamNormalized(&self, id: ParamID, value: ParamValue) -> tresult {
        match self.param(id) {
            Some(p) => {
                p.set_normalized(value.clamp(0.0, 1.0));
                kResultOk
            }
            None => kInvalidArgument,
        }
    }

    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        let Ok(mut slot) = self.handler.lock() else {
            return kResultFalse;
        };
        *slot = ComRef::from_raw(handler).map(|h| h.to_com_ptr());
        kResultOk
    }

    unsafe fn createView(&self, _name: FIDString) -> *mut IPlugView {
        std::ptr::null_mut()
    }
}
