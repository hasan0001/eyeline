//! The screen of a Windows computer as it changes, through desktop duplication. Windows says when there is something
//! new, so nothing is asked or copied while the screen stands still. It lets a program do this once for each display,
//! so the still pictures and the live video share it.

#[cfg(windows)]
mod os;
#[cfg_attr(not(windows), allow(dead_code))]
mod pace;
#[cfg_attr(not(windows), allow(dead_code))]
mod picture;

#[cfg(windows)]
pub use os::{No, Picture, Stream};
#[cfg(windows)]
pub use picture::Turn;
