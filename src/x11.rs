//! The desktop of a Linux computer that runs an X server: its windows, its pointer and its keyboard.

#[cfg(target_os = "linux")]
pub mod clipboard;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub mod layout;
#[cfg(target_os = "linux")]
mod os;

#[cfg(target_os = "linux")]
pub use os::*;
