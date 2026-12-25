//! The cameras of this computer, as Zoom lists them: webcams, and those that a program such as OBS makes.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, target_os = "linux", test))]
mod modes;
#[cfg(any(windows, target_os = "linux", test))]
mod pixels;
#[cfg(any(windows, target_os = "linux", test))]
mod running;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

use crate::Picture;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Camera {
    /// The same after a restart, as far as the system allows it.
    pub id: String,
    pub name: String,
    /// It exists only in a program, such as OBS, and shows what that program sends.
    pub is_virtual: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The system does not let programs use it.
    Refused,
    /// It has gone, another program holds it, or it gives no picture that can be read.
    Missing,
}

/// Gives pictures until it is dropped. Then its light goes out.
pub trait Open: Send {}

/// What the rest of the program uses, so that tests need no camera.
pub trait Cameras: Send {
    fn list(&mut self) -> Vec<Camera>;
    /// `each` gets the newest picture on a thread of the camera. While it is busy, older ones are left out.
    fn open(&mut self, id: &str, each: Box<dyn FnMut(Picture) + Send>) -> Result<Box<dyn Open>, Trouble>;
}

/// Those of this computer.
pub fn here() -> Box<dyn Cameras> {
    #[cfg(windows)]
    return Box::new(windows::Filters);
    #[cfg(target_os = "linux")]
    return Box::new(linux::Files::default());
    // The Mac has an eye of its own, in `bar`.
    #[cfg(not(any(windows, target_os = "linux")))]
    return Box::new(None_);
}

#[cfg(not(any(windows, target_os = "linux")))]
struct None_;
#[cfg(not(any(windows, target_os = "linux")))]
impl Cameras for None_ {
    fn list(&mut self) -> Vec<Camera> {
        Vec::new()
    }
    fn open(&mut self, _: &str, _: Box<dyn FnMut(Picture) + Send>) -> Result<Box<dyn Open>, Trouble> {
        Err(Trouble::Missing)
    }
}
