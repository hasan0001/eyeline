use crate::first::middle;
use crate::owner::like;

/// How the owner sounds these days: people speak otherwise than they read aloud, and with another microphone. It learns that
/// from their sentences, but only from what is like the voice it was taught, so that it never drifts to somebody else.
#[derive(Default)]
pub struct LiveVoice {
    pub looks: Vec<Vec<f32>>,
    /// The looks at this sentence, and how much each is like the taught voice.
    pending: Vec<(Vec<f32>, f32)>,
    middle: Option<Vec<f32>>,
}

/// So many looks it needs before it says anything, and so many it remembers.
const NEEDS: usize = 4;
const MOST: usize = 40;
/// So many looks at one sentence are the most.
const PENDING: usize = 20;
/// A look has to be so much like the taught voice.
const LIKE: f32 = 0.27;
/// One lucky look is not enough. On the Mac it is three, but there they come twice as often.
const SURE: usize = 2;

impl LiveVoice {
    pub fn new(looks: Vec<Vec<f32>>) -> Self {
        Self { middle: usual(&looks), looks, pending: Vec::new() }
    }

    /// `likeness`: to the voice it was taught. What counts is the better one of both.
    pub fn see(&mut self, voice: Vec<f32>, likeness: f32) -> f32 {
        let live = self.middle.as_ref().map_or(-1.0, |middle| like(middle, &voice));
        self.pending.push((voice, likeness));
        if self.pending.len() > PENDING {
            self.pending.remove(0);
        }
        likeness.max(live)
    }

    /// True when it has learnt something.
    pub fn sentence_ended(&mut self, is_owners: bool) -> bool {
        let pending = std::mem::take(&mut self.pending);
        let count = pending.len();
        let sure: Vec<Vec<f32>> =
            pending.into_iter().filter(|(_, likeness)| *likeness >= LIKE).map(|(voice, _)| voice).collect();
        // Most of it has to be sure.
        if !is_owners || sure.len() < SURE || sure.len() * 2 <= count {
            return false;
        }
        self.looks.extend(sure);
        self.looks.drain(..self.looks.len().saturating_sub(MOST));
        self.middle = usual(&self.looks);
        true
    }
}

fn usual(looks: &[Vec<f32>]) -> Option<Vec<f32>> {
    (looks.len() >= NEEDS).then(|| middle(looks.iter()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two directions are alike by the cosine of the angle between them.
    fn voice(likeness: f32, side: usize) -> Vec<f32> {
        let mut all = vec![0.0; 256];
        (all[0], all[side]) = (likeness, (1.0 - likeness * likeness).sqrt());
        all
    }

    fn say(live: &mut LiveVoice, likeness: f32, side: usize, is_owners: bool) -> bool {
        for _ in 0..4 {
            live.see(voice(likeness, side), likeness);
        }
        live.sentence_ended(is_owners)
    }

    #[test]
    fn learns_how_the_owner_sounds_now() {
        let mut live = LiveVoice::default();
        assert_eq!(live.see(voice(0.3, 1), 0.3), 0.3);
        assert!(!live.sentence_ended(true), "one look is not enough");
        assert!(say(&mut live, 0.3, 1, true));
        assert!(live.see(voice(0.2, 1), 0.2) > 0.9 && live.see(voice(0.1, 2), 0.1) < 0.15);
    }

    #[test]
    fn never_learns_somebody_else() {
        let mut live = LiveVoice::default();
        assert!(!say(&mut live, 0.3, 1, false) && !say(&mut live, 0.2, 2, true) && live.looks.is_empty());
        // Once it knows the owner's way of speaking, only the taught voice decides what it learns.
        say(&mut live, 0.35, 1, true);
        assert!(!say(&mut live, 0.2, 1, true) && live.looks.len() == 4);
    }

    #[test]
    fn forgets_what_is_long_ago() {
        let mut live = LiveVoice::default();
        for _ in 0..20 {
            say(&mut live, 0.4, 1, true);
        }
        assert_eq!(live.looks.len(), 40);
    }
}
