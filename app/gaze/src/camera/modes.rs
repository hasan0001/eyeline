//! Which of the sizes and speeds of a camera is taken.

use super::pixels::Kind;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mode {
    pub kind: Kind,
    pub width: usize,
    pub height: usize,
    /// Pictures a second.
    pub rate: f64,
}

/// The eyes are small in the picture, so its size counts. More than this only costs time.
pub const WIDTH: usize = 1280;
pub const HEIGHT: usize = 720;
pub const RATE: f64 = 30.0;

/// With less than this the eyes are hard to follow. It is taken only from a camera that has nothing better.
const LEAST_WIDTH: usize = 640;
const LEAST_RATE: f64 = 14.5;

/// The place of the best one in the list.
pub fn best(modes: &[Mode]) -> Option<usize> {
    let costs = modes.iter().map(cost).enumerate().filter(|(_, cost)| cost.is_finite());
    costs.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(at, _)| at)
}

/// How far it is from what is wanted. Twice the size or the speed counts the same wherever it begins.
fn cost(mode: &Mode) -> f64 {
    let size = ((mode.width * mode.height) as f64 / (WIDTH * HEIGHT) as f64).ln();
    let speed = (mode.rate / RATE).ln();
    let too_little = mode.width < LEAST_WIDTH || mode.rate < LEAST_RATE;
    // A small picture is worse than one that is too large, and so is a slow one.
    (if size < 0.0 { -1.5 * size } else { size })
        + (if speed < 0.0 { -0.7 * speed } else { 0.1 * speed })
        + (if too_little { 10.0 } else { 0.0 })
        + trouble(mode.kind)
}

/// Decides between two of the same size and speed: what loses nothing and is read quickly comes first. By USB a large picture
/// often comes at full speed only as a JPEG.
fn trouble(kind: Kind) -> f64 {
    match kind {
        Kind::Jpeg => 0.05,
        Kind::Rgb | Kind::Bgr | Kind::Rgbx | Kind::Bgrx => 0.02,
        _ => 0.0,
    }
}
