//! Whose sentence it is, for whoever has not taught it their voice: that of the person, or of somebody else in the room. The
//! listener measures with `Loudness`, asks `is_somebody_else`, and passes on what it hears and learns. Whose voice is known is
//! followed by `Follower` instead.

use eye_core::words::words;
use parts::calls_by_name;
use std::collections::VecDeque;

/// Tells the person at the microphone from a film or from others in the room, by how loud they arrive there. It learns that
/// from the sentences that were for Eyeline and those that were not. In doubt it is the person: they lean back, and whisper.
#[derive(Default)]
pub struct Nearness {
    person: Vec<f32>,
    others: Vec<f32>,
    /// So many far ones came one after the other. Perhaps the microphone is another one now.
    refused: usize,
    /// How loud the last sentences were, until it is known whether they were for Eyeline.
    waiting: VecDeque<(String, f32)>,
}

/// So many sentences can wait for that.
const WAITING: usize = 8;
const REMEMBERED: usize = 20;
/// So many decibels below the person's usual voice it is somebody else, also when nobody else is known.
const FAR: f32 = 18.0;

impl Nearness {
    /// Whoever calls it by its name is always listened to.
    pub fn is_somebody_else(&self, sentence: &str, loudness: &Loudness) -> bool {
        let is_far = loudness.at_most().is_some_and(|loudness| self.is_far(loudness));
        is_far && !calls_by_name(sentence)
    }

    /// The person is told to have said this.
    pub fn hear(&mut self, sentence: &str, loudness: &Loudness) {
        if let Some(loudness) = loudness.known() {
            self.waiting.push_back((sentence.to_owned(), loudness));
            if self.waiting.len() > WAITING {
                self.waiting.pop_front();
            }
        }
    }

    /// Whether that sentence was for Eyeline.
    pub fn judge(&mut self, sentence: &str, was_for_eyeline: bool) {
        for at in parts_of(sentence, &self.waiting) {
            if let Some((_, loudness)) = self.waiting.remove(at) {
                self.learn(loudness, was_for_eyeline);
            }
        }
    }

    /// `loudness` in decibels.
    fn learn(&mut self, loudness: f32, is_person: bool) {
        let known = if is_person { &mut self.person } else { &mut self.others };
        known.push(loudness);
        if known.len() > REMEMBERED {
            known.remove(0);
        }
        if is_person {
            self.refused = 0;
        }
    }

    fn is_far(&self, loudness: f32) -> bool {
        self.limit().is_some_and(|limit| loudness < limit)
    }

    /// Quieter than this is somebody else. None: nobody knows yet.
    fn limit(&self) -> Option<f32> {
        if self.person.len() < 4 {
            return None;
        }
        let (person, others) = (sorted(&self.person), sorted(&self.others));
        let (usual, quiet) = (person[person.len() / 2], person[person.len() / 10]);
        // Between both, but never where the person has been.
        let between = if others.len() < 2 { f32::NEG_INFINITY } else { (usual + others[others.len() / 2]) / 2.0 };
        Some(between.max(usual - FAR).min(quiet - 2.0))
    }

    /// A far one was not listened to. After some in a row everything begins anew, so that nobody has to shout.
    pub fn refuse(&mut self) {
        self.refused += 1;
        if self.refused >= 6 {
            *self = Self::default();
        }
    }
}

/// Where this sentence is among those that were said, or all its parts, the last one first: somebody who goes on after a pause
/// has said one sentence. The AI may have got it before its last comma was written.
pub fn parts_of<T>(sentence: &str, said: &VecDeque<(String, T)>) -> Vec<usize> {
    let mut left = words(sentence);
    if let Some(at) = said.iter().rposition(|(said, _)| words(said) == left) {
        return vec![at];
    }
    let mut parts = Vec::new();
    for (at, (part, _)) in said.iter().enumerate().rev() {
        let part = words(part);
        if !part.is_empty() && left.ends_with(&part) {
            left.truncate(left.len() - part.len());
            parts.push(at);
        }
    }
    if left.is_empty() { parts } else { Vec::new() }
}

fn sorted(all: &[f32]) -> Vec<f32> {
    let mut all = all.to_vec();
    all.sort_by(f32::total_cmp);
    all
}

/// How loud one sentence is, piece by piece and without its pauses.
///
/// What counts is what the microphone hears without the voice of the eye, by the gentle answer of the canceller. That takes
/// away the sound that is known to come from the loudspeakers and changes nothing else, so while they are silent it is the
/// microphone itself. Its other answer has holes in what a person says beside the voice, and would make everybody far. What the
/// gentle one leaves of the voice can only make somebody louder. So a sentence that is far with it is far for certain, but
/// nothing can be learned from it about how loud the person is.
#[derive(Default)]
pub struct Loudness {
    alone: Vec<f32>,
    beside_voice: Vec<f32>,
}

impl Loudness {
    pub fn add(&mut self, loudness: f32, is_beside_voice: bool) {
        if is_beside_voice { &mut self.beside_voice } else { &mut self.alone }.push(loudness);
    }

    /// So many pieces have come, without the pauses.
    pub fn count(&self) -> usize {
        self.alone.len() + self.beside_voice.len()
    }

    /// None when it is too short to say, or when the voice spoke all the time.
    pub fn known(&self) -> Option<f32> {
        usual(&self.alone)
    }

    /// It is not louder than this. None when it is too short to say.
    pub fn at_most(&self) -> Option<f32> {
        self.known().or_else(|| usual(&[&*self.alone, &*self.beside_voice].concat()))
    }
}

fn usual(all: &[f32]) -> Option<f32> {
    (all.len() >= 6).then(|| sorted(all)[all.len() * 7 / 10])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_is_found_with_all_its_parts() {
        let said = ["Open it.", "Open the calendar.", "He never came back.", "And show me tomorrow.", "It."];
        let said: VecDeque<(String, ())> = said.map(|said| (said.into(), ())).into();
        assert_eq!(parts_of("Open the calendar, and show me tomorrow.", &said), [3, 1]);
        assert_eq!(parts_of("Open it", &said), [0]);
        assert!(
            parts_of("Close the calendar, and show me tomorrow.", &said).is_empty() && parts_of("", &said).is_empty()
        );
    }

    fn knows(person: &[f32], others: &[f32]) -> Nearness {
        let mut nearness = Nearness::default();
        person.iter().for_each(|loudness| nearness.learn(*loudness, true));
        others.iter().for_each(|loudness| nearness.learn(*loudness, false));
        nearness
    }

    #[test]
    fn everybody_is_heard_until_it_knows_the_person() {
        assert!(!Nearness::default().is_far(-70.0) && !knows(&[-40.0, -41.0, -39.0], &[]).is_far(-70.0));
    }

    #[test]
    fn a_film_in_the_room_is_far() {
        let person = [-40.0, -42.0, -38.0, -41.0, -39.0];
        let nearness = knows(&person, &[-58.0, -56.0, -60.0]);
        assert!(nearness.is_far(-57.0) && nearness.is_far(-52.0) && !nearness.is_far(-43.0));
        // What is much quieter than the person ever was is far, also without an example.
        assert!(knows(&person, &[]).is_far(-60.0));
    }

    /// Twenty sentences, from a whisper to a loud voice.
    #[test]
    fn somebody_who_speaks_now_loud_now_quietly_is_never_far() {
        let owner = [
            -54.0, -53.0, -52.0, -51.0, -50.0, -49.0, -48.0, -47.0, -46.0, -45.0, -44.0, -43.0, -42.0, -41.0, -40.0,
            -39.0, -38.0, -37.0, -36.0, -36.0,
        ];
        let nearness = knows(&owner, &[-55.0, -54.0, -56.0]);
        assert!(owner.iter().all(|loudness| !nearness.is_far(*loudness)));
        assert!(knows(&owner, &[-62.0, -60.0, -61.0]).is_far(-61.0));
    }

    #[test]
    fn another_microphone_makes_nobody_deaf() {
        let mut nearness = knows(&[-30.0, -31.0, -29.0, -30.0], &[-50.0, -51.0]);
        (0..5).for_each(|_| nearness.refuse());
        assert!(nearness.is_far(-52.0));
        nearness.refuse();
        assert!(!nearness.is_far(-52.0));
    }

    #[test]
    fn a_sentence_beside_the_voice_is_only_known_not_to_be_louder() {
        let mut loudness = Loudness::default();
        (0..10).for_each(|_| loudness.add(-35.0, true));
        assert_eq!((loudness.known(), loudness.at_most()), (None, Some(-35.0)));
        // The voice has paused, and now it can be heard how loud they are.
        (0..5).for_each(|_| loudness.add(-50.0, false));
        assert_eq!(loudness.known(), None);
        loudness.add(-50.0, false);
        assert_eq!((loudness.known(), loudness.at_most()), (Some(-50.0), Some(-50.0)));
    }
}
