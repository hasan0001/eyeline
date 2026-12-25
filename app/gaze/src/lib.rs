//! Where somebody looks on the screen, by an ordinary webcam. The same as `bar/Sources/Gaze` on the Mac.
//!
//! The camera is on from `Order::Start` to `Order::Stop`. Its pictures stay in memory for the moment in which the eyes are looked
//! for, and are never kept or sent anywhere. What is kept is a `Fit` for each camera: numbers from which no picture can be made.

pub mod aim;
pub mod camera;
pub mod face;
pub mod fit;
pub mod iris;
pub mod lesson;
pub mod present;
pub mod reading;
pub mod service;
pub mod steady;

/// 0 to 1 from the top left of the screen. It can lie beyond the edge.
pub type Place = [f64; 2];

/// One picture: red, green and blue for each pixel, the top row first, as the camera sees it and not as in a mirror.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}
