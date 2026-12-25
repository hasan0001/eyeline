//! The voice of Eyeline as a library, for the program beside it and for the app in `../app`. It gives sound back and plays
//! nothing.

pub mod orders;
pub mod speaker;

use orders::Orders;
use speaker::{RATE, Speaker};
use std::time::{Duration, Instant};

pub type Fault = Box<dyn std::error::Error>;

/// Said to nobody: it brings the model into memory.
pub const WARM_UP: &str = "Ready when you are.";

/// A breath between two things that are said.
const BREATH: Duration = Duration::from_millis(280);

/// Says what is ordered until nothing has come for as long as `rest`. `give` gets the number of an order and the next piece of
/// its sound, and no sound when the order is done. After a hush nothing more comes for the orders before it.
pub fn carry_out(
    orders: &Orders,
    speaker: &Speaker,
    rest: Duration,
    mut give: impl FnMut(u32, &[f32]) -> Result<(), Fault>,
) -> Result<(), Fault> {
    speaker.say(WARM_UP, |_| true)?;
    // When what was given so far has been heard.
    let mut ends = Instant::now();
    while let Some((group, turn)) = orders.next(rest) {
        // Sentences that wait together are said together: each one knows how the last one ended.
        let text = group.iter().map(|order| order.text.trim()).collect::<Vec<_>>().join(" ");
        let number = group[0].number;
        let mut gone = Ok(());
        let mut is_first = true;
        speaker.say(&text, |samples| {
            if !orders.is_current(turn) {
                return false;
            }
            let now = Instant::now();
            if is_first && ends > now {
                gone = give(number, &vec![0.0; (BREATH.as_secs_f64() * f64::from(RATE)) as usize]);
                ends += BREATH;
            }
            is_first = false;
            ends = ends.max(now) + Duration::from_secs_f64(samples.len() as f64 / f64::from(RATE));
            if gone.is_ok() {
                gone = give(number, samples);
            }
            gone.is_ok()
        })?;
        gone?;
        if orders.is_current(turn) {
            for order in &group {
                give(order.number, &[])?;
            }
        } else {
            ends = Instant::now();
        }
    }
    Ok(())
}
