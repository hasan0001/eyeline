//! The conversation, the instant commands and the client of the engine, without windows and without sound.
//!
//! One thread owns a `Conversation`. Whatever happens anywhere reaches it as `News` through `handle`, and it asks to be
//! called again at `next_wake`. Slow things never hold it up: their answers come back as `News` too.

pub mod apps;
mod aside;
mod computer;
mod conversation;
mod draft;
pub mod ending;
mod engine;
pub mod folders;
mod habits;
mod hands;
mod http;
mod index;
pub mod likeness;
mod owner;
mod reactions;
pub mod reflexes;
pub mod risky;
pub mod sentences;
mod state;
mod system;
#[cfg(test)]
mod tests;
mod usage;
pub mod words;

pub use conversation::{Conversation, News, Parts};
pub use engine::{Engine, EngineHands, EngineScreen};
pub use hands::{Deed, Extent, Folder, Halt, Handled, Hands, Known, Outcome, Screen, Sight, Thing, Things};
pub use owner::Owner;
pub use state::{BarState, Mode, Question};
pub use system::System;
