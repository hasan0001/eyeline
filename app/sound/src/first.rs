use crate::owner::like;
use crate::whose::even;
use std::collections::VecDeque;

/// Finds out whose Eyeline it is from the first sentences that were for it, so that nobody has to read anything aloud. It
/// waits until most of them are one voice. Where several people use it by turns, it does not decide, and hears them all.
///
/// Orders are short, and two short ones of the same person are often not much alike. But each is like what lies between all the
/// others. That alone is not enough: the middle of two people is like both of them.
#[derive(Default)]
pub struct FirstVoice {
    /// One look for each sentence, at all of it.
    sentences: VecDeque<Vec<f32>>,
}

/// So many have to be one voice, and so many are remembered.
const NEEDS: usize = 6;
const MOST: usize = 15;
/// A sentence of one person is more like the middle of their others than this.
const LIKE_THE_MIDDLE: f32 = 0.4;
/// And it is more like most of them than this, one by one. Two people are less alike.
const LIKE_EACH: f32 = 0.25;
/// The search begins with those that are so much like the most usual one.
const NEAR: f32 = 0.2;

impl FirstVoice {
    /// The look at one sentence that was for Eyeline. Once it is sure, it gives the voice.
    pub fn hear(&mut self, look: Vec<f32>) -> Option<Vec<f32>> {
        self.sentences.push_back(look);
        if self.sentences.len() > MOST {
            self.sentences.pop_front();
        }
        let all: Vec<&Vec<f32>> = self.sentences.iter().collect();
        if all.len() < NEEDS {
            return None;
        }
        let friendliness = |one: &Vec<f32>| all.iter().map(|other| like(one, other)).sum::<f32>();
        let usual = *all.iter().max_by(|a, b| friendliness(a).total_cmp(&friendliness(b)))?;
        let mut one: Vec<bool> = all.iter().map(|look| like(look, usual) >= NEAR).collect();
        for _ in 0..4 {
            let next: Vec<bool> = (0..all.len()).map(|at| is_like_the_others(&all, &one, at)).collect();
            if next == one {
                break;
            }
            one = next;
        }
        let voice: Vec<&Vec<f32>> =
            all.iter().zip(&one).filter(|(_, is_one)| **is_one).map(|(look, _)| *look).collect();
        let friends = |look: &&Vec<f32>| voice.iter().filter(|other| like(look, other) >= LIKE_EACH).count() - 1;
        let is_one_person = voice.iter().all(|look| friends(look) * 10 >= (voice.len() - 1) * 6);
        let is_most = voice.len() >= NEEDS && voice.len() * 4 >= all.len() * 3;
        (is_most && is_one_person).then(|| middle(voice.into_iter()))
    }
}

/// Whether this one is like the middle of those that have been taken for one voice.
fn is_like_the_others(all: &[&Vec<f32>], one: &[bool], at: usize) -> bool {
    let others = (0..all.len()).filter(|other| *other != at && one[*other]).map(|other| all[other]);
    like(all[at], &middle(others)) >= LIKE_THE_MIDDLE
}

/// What lies between all of these.
pub fn middle<'a>(voices: impl Iterator<Item = &'a Vec<f32>>) -> Vec<f32> {
    let mut sum = Vec::new();
    for voice in voices {
        sum.resize(voice.len(), 0.0);
        sum.iter_mut().zip(voice).for_each(|(sum, number)| *sum += number);
    }
    even(sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voice of its own for each person, and different each time: the shorter the sentence, the more.
    fn look(person: usize, time: usize, difference: f32) -> Vec<f32> {
        let mut all = vec![0.0; 256];
        (all[person], all[20 + time % 200]) = (1.0, difference);
        even(all)
    }

    fn say(first: &mut FirstVoice, person: usize, time: usize) -> Option<Vec<f32>> {
        first.hear(look(person, time, 0.6))
    }

    #[test]
    fn knows_its_owner_after_six_sentences() {
        let mut first = FirstVoice::default();
        assert!((0..5).all(|time| say(&mut first, 1, time).is_none()));
        let voice = say(&mut first, 1, 5).unwrap();
        assert!(like(&voice, &look(1, 150, 0.6)) > 0.7 && like(&voice, &look(2, 150, 0.6)) < 0.3);
    }

    #[test]
    fn a_guest_in_between_changes_nothing() {
        let mut first = FirstVoice::default();
        let voices: Vec<_> =
            [1, 1, 2, 1, 1, 1, 1].iter().enumerate().map(|(time, person)| say(&mut first, *person, time)).collect();
        assert!(like(voices[6].as_ref().unwrap(), &look(1, 150, 0.6)) > 0.7);
    }

    #[test]
    fn never_decides_where_several_people_use_it() {
        let mut first = FirstVoice::default();
        assert!((0..60).all(|time| say(&mut first, 1 + time % 2, time).is_none()));
    }

    /// "Scroll down." and "Open notes." are only a third alike, whoever says them.
    #[test]
    fn short_orders_are_enough() {
        let mut first = FirstVoice::default();
        assert!(like(&look(1, 0, 1.4), &look(1, 1, 1.4)) < 0.35);
        assert!((0..5).all(|time| first.hear(look(1, time, 1.4)).is_none()));
        assert!(like(&first.hear(look(1, 5, 1.4)).unwrap(), &look(1, 150, 0.0)) > 0.8);
    }

    /// The middle of two people is like both.
    #[test]
    fn two_people_are_never_taken_for_one() {
        let mut first = FirstVoice::default();
        let (a, b) = (look(1, 0, 0.6), look(2, 1, 0.6));
        let between = middle([&a, &b].into_iter());
        assert!(like(&between, &a) > LIKE_THE_MIDDLE && like(&between, &b) > LIKE_THE_MIDDLE);
        // By turns, but not strictly.
        for (time, person) in [1, 2, 2, 1, 2, 1, 1, 2, 1, 2, 2, 1].into_iter().enumerate() {
            assert!(say(&mut first, person, time).is_none());
        }
    }
}
