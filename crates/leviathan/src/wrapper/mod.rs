//! The VST3 wrapper. Plugin code doesn't use this directly; [`crate::export_vst3!`] does.
//!
//! One COM object acts as both the audio processor and the edit controller (a "single
//! component" plugin), so there is no message passing between halves to get wrong.

#![allow(non_snake_case)]
// The bindings' integer types differ between platforms, so casts that do nothing on one
// platform are needed on another.
#![allow(clippy::unnecessary_cast)]

mod component;
mod factory;
mod text;

pub use factory::Factory;
pub use vst3;

/// Exports a [`Plugin`](crate::Plugin) type as a VST3 plugin. Use it once, in the plugin
/// crate's `lib.rs`, and build the crate as a `cdylib`.
#[macro_export]
macro_rules! export_vst3 {
    ($plugin:ty) => {
        #[no_mangle]
        pub extern "system" fn GetPluginFactory() -> *mut ::std::ffi::c_void {
            $crate::wrapper::Factory::<$plugin>::create()
        }

        #[cfg(target_os = "windows")]
        #[no_mangle]
        pub extern "system" fn InitDll() -> bool {
            true
        }

        #[cfg(target_os = "windows")]
        #[no_mangle]
        pub extern "system" fn ExitDll() -> bool {
            true
        }

        #[cfg(target_os = "macos")]
        #[no_mangle]
        pub extern "system" fn BundleEntry(_bundle: *mut ::std::ffi::c_void) -> bool {
            true
        }

        #[cfg(target_os = "macos")]
        #[no_mangle]
        pub extern "system" fn BundleExit() -> bool {
            true
        }

        #[cfg(target_os = "linux")]
        #[no_mangle]
        pub extern "system" fn ModuleEntry(_library: *mut ::std::ffi::c_void) -> bool {
            true
        }

        #[cfg(target_os = "linux")]
        #[no_mangle]
        pub extern "system" fn ModuleExit() -> bool {
            true
        }
    };
}
