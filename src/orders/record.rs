//! What the eye's AI has done since the last sentence, so that a routine can be made of it. It is in memory only.

use super::words::plain;
use crate::hand::Called;
use crate::hub::lock;
use crate::input::Step;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Whoever does more than this has done nothing that could be done again in the same way.
const MOST: usize = 40;
/// The same words so soon are the same sentence.
const ONE_SENTENCE: Duration = Duration::from_secs(8);

/// One thing that was done.
pub struct Seen {
    pub step: Step,
    pub app: String,
    /// What was clicked, or the field that was typed into, as `/elements` lists it.
    pub on: Option<Called>,
    /// It is a field where Return searches or opens an address.
    pub is_search: bool,
    pub is_secret: bool,
    /// It went through without the owner's mouse and keyboard.
    pub is_quiet: bool,
}

#[derive(Default)]
struct Kept {
    /// The sentence. None if nobody has asked about one, or if a part of it was done without the AI.
    text: Option<String>,
    /// The app that was in front then.
    front: Option<String>,
    seen: Vec<Seen>,
    /// Something went wrong or was stopped.
    is_spoilt: bool,
    since: Option<Instant>,
}

#[derive(Default)]
pub struct Record(Mutex<Kept>);

impl Record {
    /// Somebody has said something, and what is done from now on is done for that.
    pub fn begin(&self, text: Option<String>, front: Option<String>) {
        let mut kept = lock(&self.0);
        // The eye asks at a pause and again when the sentence is over, and the AI may be at work by then.
        let is_again = kept.since.is_some_and(|since| since.elapsed() < ONE_SENTENCE)
            && kept.text.as_deref().zip(text.as_deref()).is_some_and(|(old, new)| plain(old) == plain(new));
        if !is_again {
            *kept = Kept { text, front, since: Some(Instant::now()), ..Kept::default() };
        }
    }

    /// Whether anybody wants to know what is done.
    pub fn is_on(&self) -> bool {
        lock(&self.0).text.is_some()
    }

    pub fn add(&self, seen: Seen) {
        let mut kept = lock(&self.0);
        if kept.text.is_some() {
            kept.seen.push(seen);
            kept.is_spoilt |= kept.seen.len() > MOST;
        }
    }

    pub fn spoil(&self) {
        lock(&self.0).is_spoilt = true;
    }

    /// What was done for this sentence and the app that was in front, if it all went well. It is forgotten here.
    pub fn take(&self, text: &str) -> Option<(Vec<Seen>, Option<String>)> {
        let mut kept = lock(&self.0);
        let same = kept.text.as_deref().is_some_and(|own| plain(own) == plain(text));
        if !same {
            return None;
        }
        let kept = std::mem::take(&mut *kept);
        (!kept.is_spoilt && !kept.seen.is_empty()).then_some((kept.seen, kept.front))
    }
}
