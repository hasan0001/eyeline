use crate::words::Fault;
use eyeline_voice::orders::Orders;
use eyeline_voice::speaker::Speaker;
use std::path::PathBuf;
use std::time::Duration;

/// Gets the number of an order and the next piece of its sound, and no sound when the order is done.
pub type Give<'a> = dyn FnMut(u32, &[f32]) -> Result<(), Fault> + 'a;

/// Turns sentences into sound, `RATE` samples a second.
pub trait Mouth: Send {
    /// Says what is ordered until nothing has come for a while.
    fn speak(&mut self, orders: &Orders, give: &mut Give) -> Result<(), Fault>;
}

pub use eyeline_voice::speaker::RATE;

/// The voices beside the model.
pub const SPEAKERS: [&str; 10] =
    ["miles", "easton", "trevor", "micah", "russell", "harper", "hadley", "marlowe", "zoey", "everly"];

/// The one with this name, or else the first.
pub fn speaker(chosen: Option<&str>) -> &'static str {
    let chosen = chosen.map(str::to_lowercase);
    SPEAKERS.into_iter().find(|speaker| chosen.as_deref() == Some(speaker)).unwrap_or(SPEAKERS[0])
}

/// The natural voice, Phonon by Gradium.
pub struct Phonon {
    pub folder: PathBuf,
    pub speaker: &'static str,
}

/// After so long without a sentence the memory is worth more to others. It is back in a fifth of a second.
const REST: Duration = Duration::from_secs(60);

impl Mouth for Phonon {
    fn speak(&mut self, orders: &Orders, give: &mut Give) -> Result<(), Fault> {
        let speaker = Speaker::load(&self.folder, self.speaker)?;
        eyeline_voice::carry_out(orders, &speaker, REST, give)
    }
}
