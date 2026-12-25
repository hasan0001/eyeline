//! What one picture of the webcam tells about the eyes. The picture itself is forgotten.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Eye {
    /// Where the iris is, seen from the middle between the corners of the eye, in widths of the eye. The line between the
    /// corners counts as level, so a tilted head changes nothing.
    pub iris: [f64; 2],
    /// How far it is open, in widths of the eye: what is inside of the line around it, spread over the width.
    pub open: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// In seconds.
    pub time: f64,
    pub left: Eye,
    pub right: Eye,
    /// How the head is turned, in radians. Each has the sign of the iris: who turns the head or the eyes to the same side
    /// changes `yaw` and `iris[0]` in the same direction, and down is more for `pitch` and `iris[1]`.
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    /// The middle between the eyes, 0 to 1 in the picture, and how far apart they are, in widths of the picture. That is how
    /// near the person sits.
    pub place: [f64; 2],
    pub span: f64,
}

impl Reading {
    pub fn open(&self) -> f64 {
        (self.left.open + self.right.open) / 2.0
    }
}

#[cfg(test)]
pub(crate) mod sitter;
