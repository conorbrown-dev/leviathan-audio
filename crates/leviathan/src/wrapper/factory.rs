//! The plugin factory: the entry point a host calls to find and create the plugin.

use super::component::Component;
use super::text::{copy_cstr, copy_wstr};
use crate::plugin::Plugin;
use std::ffi::c_void;
use std::marker::PhantomData;
use vst3::Steinberg::Vst::SDKVersionString;
use vst3::Steinberg::*;
use vst3::{uid, Class, ComWrapper};

/// Lists one plugin class and creates instances of it.
pub struct Factory<P: Plugin> {
    _plugin: PhantomData<fn() -> P>,
}

impl<P: Plugin> Class for Factory<P> {
    type Interfaces = (IPluginFactory3,);
}

impl<P: Plugin> Factory<P> {
    /// Creates the factory and hands the host a reference to it.
    pub fn create() -> *mut c_void {
        ComWrapper::new(Self {
            _plugin: PhantomData,
        })
        .to_com_ptr::<IPluginFactory3>()
        .expect("factory implements IPluginFactory3")
        .into_raw() as *mut c_void
    }

    pub(crate) fn class_id() -> TUID {
        let [a, b, c, d] = P::INFO.class_id;
        uid(a, b, c, d)
    }

    fn sdk_version() -> &'static str {
        // The bindings export the SDK version as a pointer to a static NUL-terminated string.
        unsafe { std::ffi::CStr::from_ptr(SDKVersionString) }
            .to_str()
            .unwrap_or("VST 3")
    }
}

const AUDIO_EFFECT_CLASS: &str = "Audio Module Class";

impl<P: Plugin> IPluginFactoryTrait for Factory<P> {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        let info = &mut *info;
        copy_cstr(P::INFO.vendor, &mut info.vendor);
        copy_cstr(P::INFO.url, &mut info.url);
        copy_cstr(P::INFO.email, &mut info.email);
        info.flags = PFactoryInfo_::FactoryFlags_::kUnicode as int32;
        kResultOk
    }

    unsafe fn countClasses(&self) -> int32 {
        1
    }

    unsafe fn getClassInfo(&self, index: int32, info: *mut PClassInfo) -> tresult {
        if index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        let info = &mut *info;
        info.cid = Self::class_id();
        info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
        copy_cstr(AUDIO_EFFECT_CLASS, &mut info.category);
        copy_cstr(P::INFO.name, &mut info.name);
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        cid: FIDString,
        iid: FIDString,
        obj: *mut *mut c_void,
    ) -> tresult {
        if cid.is_null() || iid.is_null() || obj.is_null() {
            return kInvalidArgument;
        }
        *obj = std::ptr::null_mut();
        if *(cid as *const TUID) != Self::class_id() {
            return kNoInterface;
        }
        let instance = ComWrapper::new(Component::<P>::new());
        let unknown = instance
            .to_com_ptr::<FUnknown>()
            .expect("component implements FUnknown");
        let ptr = unknown.as_ptr();
        ((*(*ptr).vtbl).queryInterface)(ptr, iid as *const TUID, obj)
    }
}

impl<P: Plugin> IPluginFactory2Trait for Factory<P> {
    unsafe fn getClassInfo2(&self, index: int32, info: *mut PClassInfo2) -> tresult {
        if index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        let info = &mut *info;
        info.cid = Self::class_id();
        info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
        copy_cstr(AUDIO_EFFECT_CLASS, &mut info.category);
        copy_cstr(P::INFO.name, &mut info.name);
        info.classFlags = 0;
        copy_cstr(P::INFO.categories, &mut info.subCategories);
        copy_cstr(P::INFO.vendor, &mut info.vendor);
        copy_cstr(P::INFO.version, &mut info.version);
        copy_cstr(Self::sdk_version(), &mut info.sdkVersion);
        kResultOk
    }
}

impl<P: Plugin> IPluginFactory3Trait for Factory<P> {
    unsafe fn getClassInfoUnicode(&self, index: int32, info: *mut PClassInfoW) -> tresult {
        if index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        let info = &mut *info;
        info.cid = Self::class_id();
        info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
        copy_cstr(AUDIO_EFFECT_CLASS, &mut info.category);
        copy_wstr(P::INFO.name, &mut info.name);
        info.classFlags = 0;
        copy_cstr(P::INFO.categories, &mut info.subCategories);
        copy_wstr(P::INFO.vendor, &mut info.vendor);
        copy_wstr(P::INFO.version, &mut info.version);
        copy_wstr(Self::sdk_version(), &mut info.sdkVersion);
        kResultOk
    }

    unsafe fn setHostContext(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }
}
