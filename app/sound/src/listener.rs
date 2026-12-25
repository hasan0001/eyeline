use crate::follow::{Change, Ended, Follower};
use crate::names::Names;
use crate::nearness::{Loudness, Nearness, parts_of};
use crate::notes::HearingNotes;
use crate::own_voice::OwnVoice;
use crate::owner::ENOUGH;
use crate::slicer::Piece;
use crate::tidy::{is_speech, tidy};
use crate::transcript::Transcript;
use crate::turn::{Step, Turn};
use crate::words::Reading;
use eye_core::words::means_stop;
use parts::{Heard, Tell};
use std::collections::VecDeque;

/// Writes down what the person says. It gets the sound in pieces of 50 ms and has no clock, no thread and no microphone of its
/// own: `ask` sends sound to somebody who reads it, and the words come back through `take`.
pub struct Listener {
    names: Names,
    tell: Tell<Heard>,
    ask: Box<dyn FnMut(Ask) + Send>,
    turn: Turn,
    /// Those whose words are not complete yet. The person speaks in the last one, if it is not over.
    talks: VecDeque<Talk>,
    /// The last sound before somebody speaks, so that their first word is whole.
    before: VecDeque<Piece>,
    level: f32,
    /// So many pieces have come.
    count: u64,
    voice: OwnVoice,
    /// For so many seconds the voice of the eye has not come out of the loudspeakers.
    since_voice: f64,
    /// The talk whose sound is being read, and for how many seconds of sound that has been so.
    reading: Option<(u64, f64)>,
    last: u64,
    troubles: usize,
    /// Among others it follows only the owner, if it knows their voice. Who has taught it none is told from others by how near
    /// they are.
    follower: Follower,
    nearness: Nearness,
    /// Nobody knows yet whose Eyeline it is, and the first sentences that are for it tell that. The last ones wait here with
    /// their speech, until it is clear whether they were.
    seeks_owner: bool,
    waiting: VecDeque<(String, Vec<f32>)>,
    /// That is known now, and counts from the next sentence on.
    has_found_owner: bool,
    /// This computer is slow, and reads only in the pauses.
    is_patient: bool,
    notes: Option<HearingNotes>,
}

/// What the reader has to do.
#[derive(Debug, PartialEq)]
pub enum Ask {
    /// Somebody begins to speak: words will be needed.
    Ready,
    /// These names may be said.
    Know(Vec<String>),
    /// This sound belongs to the talk with this number.
    Read(u64, Vec<f32>),
    /// Is this the owner? The answer belongs into `see`.
    Look(Which, Vec<f32>),
    /// A sentence is over that was the owner's, or somebody else's.
    Ended(bool),
    /// This is the speech of a sentence that was for Eyeline, and the owner is not known yet.
    Meet(Vec<f32>),
}

/// What is looked at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    /// Whoever speaks now.
    Now,
    /// The talk with this number, which is over and was too short to be sure.
    Talk(u64),
}

/// The words of a talk, or none if it could not be read, and how many seconds that took.
pub struct Answer {
    pub talk: u64,
    pub words: Option<Reading>,
    pub seconds: f64,
}

/// What somebody says from one silence to the next.
struct Talk {
    number: u64,
    transcript: Transcript,
    words: String,
    /// They are a guess.
    is_unsure: bool,
    /// What it could have been, when the only words so far may be a noise.
    guess: Option<String>,
    is_over: bool,
    /// The words after so many may be nobody's but the voice's, because it began to speak then, and whether it was audible or
    /// had just ended when they began. Until there are words of the person, nobody is told that a talk has begun.
    voice_from: Option<(usize, bool)>,
    is_told: bool,
    /// What there is to tell of it once the talk before it has been told.
    held: Vec<Heard>,
    /// The "stop" that was told before it was clear whose it is.
    stop: Option<String>,
    loudness: Loudness,
    /// Somebody else in the room says something, and nobody is told.
    is_far: bool,
    /// The voice of the eye spoke at the same time, so its loudness says nothing.
    is_beside_voice: bool,
    /// Whose it was, when it is over, and whether a last look at that is on its way.
    ended: Option<Ended>,
    awaits_look: bool,
    /// Without the pauses, while the owner is not known.
    speech: Vec<f32>,
}

/// So many quiet pieces are kept: 0.3 seconds. Among others the owner may be heard a little late, and it is more.
const BEFORE: usize = 6;
/// So many sentences wait until it is clear whether they were for Eyeline.
const WAITING: usize = 4;
const BEFORE_IN_A_CROWD: usize = 16;
/// A bump against the microphone is over sooner than so many pieces: half a second.
const LONGEST_BUMP: usize = 10;
/// So long after its last sound the voice can still be heard in the room, and so long some of its words can still arrive: in
/// some computers sound is on its way for a while.
const AUDIBLE: f64 = 0.3;
const NEAR: f64 = 1.0;
/// No sentence takes this long to read. Something is broken.
const TOO_SLOW: f64 = 30.0;
pub const BROKEN: &str = "Speech recognition stopped working. Switch the microphone on again.";

impl Listener {
    /// `names` are written the way they are given here: "ClickUp", not "click up".
    pub fn new(names: &[String], tell: Tell<Heard>, ask: impl FnMut(Ask) + Send + 'static) -> Self {
        Self {
            names: Names::new(names),
            tell,
            ask: Box::new(ask),
            turn: Turn::default(),
            talks: VecDeque::new(),
            before: VecDeque::new(),
            level: 0.0,
            count: 0,
            voice: OwnVoice::default(),
            since_voice: f64::INFINITY,
            reading: None,
            last: 0,
            troubles: 0,
            follower: Follower::new(false),
            nearness: Nearness::default(),
            seeks_owner: false,
            waiting: VecDeque::new(),
            has_found_owner: false,
            is_patient: false,
            notes: None,
        }
    }

    /// From now on it follows the owner among others: `ask` can look at voices.
    pub fn follow_owner(&mut self, notes: Option<HearingNotes>) {
        (self.follower, self.notes) = (Follower::new(true), notes);
    }

    /// Nobody's voice is known. It tells `ask` how those sound who talk to Eyeline.
    pub fn seek_owner(&mut self, notes: Option<HearingNotes>) {
        (self.seeks_owner, self.notes) = (true, notes);
    }

    /// `ask` knows the owner now. It follows them from the next sentence on.
    pub fn has_found_owner(&mut self) {
        (self.seeks_owner, self.has_found_owner) = (false, true);
        self.waiting.clear();
    }

    /// This computer needs long to read, and does it only in the pauses.
    pub fn be_patient(&mut self, is_patient: bool) {
        self.is_patient = is_patient;
    }

    /// From now on it listens to everybody, or to its owner again.
    pub fn hear_anybody(&mut self, anybody: bool) {
        self.follower.hear_anybody(anybody);
    }

    /// Forgets everything. Words that are still on their way come to nothing.
    pub fn stop(&mut self) {
        self.turn = Turn::default();
        self.talks.clear();
        self.before.clear();
        self.follower.stop();
        (self.level, self.troubles) = (0.0, 0);
    }

    /// Words will soon be needed.
    pub fn get_ready(&mut self) {
        (self.ask)(Ask::Ready);
        if self.follower.is_on() {
            // The first look takes longer, and nobody should have to wait for it. No talk has this number.
            (self.ask)(Ask::Look(Which::Talk(0), vec![0.0; 16_000]));
            (self.ask)(Ask::Ended(false));
        }
    }

    /// Names that may be said from now on.
    pub fn know(&mut self, names: Vec<String>) {
        (self.ask)(Ask::Know(names));
    }

    /// Whether this sentence was for Eyeline, or somebody else's in the room.
    pub fn learn(&mut self, sentence: &str, was_for_eyeline: bool) {
        self.nearness.judge(sentence, was_for_eyeline);
        let parts = parts_of(sentence, &self.waiting);
        let parts: Vec<_> = parts.into_iter().filter_map(|at| self.waiting.remove(at)).collect();
        // Whoever wants everybody to be heard does not want to be followed.
        if was_for_eyeline && !self.follower.hears_anybody() {
            parts.into_iter().rev().for_each(|(_, speech)| (self.ask)(Ask::Meet(speech)));
        }
    }

    /// The voice of the eye will say this. `is_first`: it was silent before.
    pub fn expect(&mut self, sentence: &str, is_first: bool) {
        self.voice.say(sentence, is_first);
    }

    /// `since_voice`: for so many seconds the voice of the eye has not come out of the loudspeakers.
    pub fn hear_beside(&mut self, piece: Piece, since_voice: f64) -> Result<(), &'static str> {
        self.since_voice = since_voice;
        if since_voice < AUDIBLE
            && let Some(talk) = self.current().filter(|talk| talk.voice_from.is_none())
        {
            // The person had said something before.
            talk.voice_from = Some((talk.words.split_whitespace().count(), true));
        }
        self.hear(piece)
    }

    fn hear(&mut self, mut piece: Piece) -> Result<(), &'static str> {
        if self.has_found_owner && self.current().is_none() {
            self.has_found_owner = false;
            self.follower.know_owner();
        }
        self.count += 1;
        piece.number = self.count;
        let is_other = self.follower.hear(&piece, self.turn.is_loud(piece.loudness), self.turn.is_idle());
        self.look(false);
        self.follow(piece, is_other);
        self.read_on();
        match &mut self.reading {
            Some((_, seconds)) if *seconds > TOO_SLOW => {
                self.reading = None;
                Err(BROKEN)
            }
            Some((_, seconds)) => {
                *seconds += Piece::SECONDS;
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn follow(&mut self, piece: Piece, is_other: bool) {
        let step = self.turn.hear(piece.loudness, Piece::SECONDS, is_other);
        self.show(if matches!(step, Step::Speech | Step::Begin | Step::Resume) { piece.loudness } else { -100.0 });
        match step {
            Step::Quiet | Step::Pause => {
                self.before.push_back(piece);
                let most = if self.follower.is_in_a_crowd() { BEFORE_IN_A_CROWD } else { BEFORE };
                self.before.drain(..self.before.len().saturating_sub(most));
                // Without words there is nothing to say yet.
                if step == Step::Pause && self.is_understood() {
                    self.tell_of_owner(Heard::Pause(self.turn.words().to_owned()));
                }
            }
            Step::Begin | Step::Resume => {
                if step == Step::Begin {
                    self.begin();
                }
                self.tell_of_owner(Heard::Begins);
                self.measure(&piece);
                let before = std::mem::take(&mut self.before);
                before.into_iter().chain([piece]).for_each(|piece| self.add(&piece));
            }
            Step::Speech => {
                self.measure(&piece);
                self.add(&piece);
            }
            Step::Breath => {
                self.add(&piece);
                if let Some(talk) = self.current() {
                    talk.transcript.flush();
                }
                self.look(true);
            }
            Step::Over => self.finish(),
        }
    }

    pub fn take(&mut self, answer: Answer) -> Result<(), &'static str> {
        if self.reading.is_none_or(|(talk, _)| talk != answer.talk) {
            return Ok(());
        }
        self.reading = None;
        let is_last = self.current().is_some_and(|talk| talk.number == answer.talk);
        if let Some(talk) = self.talks.iter_mut().find(|talk| talk.number == answer.talk) {
            match &answer.words {
                Some(words) => talk.transcript.take(words, answer.seconds),
                None => talk.transcript.give_up(),
            }
            let text = tidy(&talk.transcript.text);
            let text = match talk.voice_from {
                Some((count, is_audible)) => {
                    let (before, after) = split_after(&text, count);
                    format!("{before}{}", self.voice.leave_out(after, is_audible))
                }
                None => text,
            };
            let text = self.names.correct(text.trim());
            // Once its first words have been told, the rest is told too.
            let is_new = is_speech(&text) && talk.words.is_empty() && !self.follower.knows_owner();
            talk.is_far = is_new && self.nearness.is_somebody_else(&text, &talk.loudness);
            let is_unsure = talk.transcript.is_unsure;
            // A noise has no voice, so what the owner says is no noise. But it does not replace what was understood.
            let is_theirs = is_last && self.follower.is_on() && self.follower.is_owner();
            let is_a_stop = is_last && self.follower.may_say_stop() && means_stop(&text);
            let counts = !is_unsure || is_a_stop || (is_theirs && (talk.words.is_empty() || talk.is_unsure));
            talk.guess = Some(&text).filter(|text| !counts && is_speech(text)).cloned();
            if counts && is_speech(&text) && !talk.is_far && text != talk.words {
                talk.words.clone_from(&text);
                talk.is_unsure = is_unsure;
                let was_told = std::mem::replace(&mut talk.is_told, true);
                if is_last {
                    self.turn.set_words(text.clone());
                    if !was_told {
                        self.tell_of_owner(Heard::Begins);
                    }
                    self.tell_of_owner(Heard::Words(text));
                    self.tell_of_stop();
                }
            }
        }
        if answer.words.is_none() {
            self.troubles += 1;
            if self.troubles > 3 {
                return Err(BROKEN);
            }
            // The words that it had are passed on.
            if is_last {
                self.finish();
            }
        } else if is_last {
            self.settle();
        }
        self.tell_what_is_complete();
        self.read_on();
        Ok(())
    }

    /// Whose voice that is: the answer to `Ask::Look`. No likeness: it could not be looked at.
    pub fn see(&mut self, which: Which, likeness: Option<f32>) {
        match which {
            Which::Now => {
                if let Some(seen) = self.follower.see(likeness, self.turn.words()) {
                    if let Some(notes) = &mut self.notes {
                        let (is_beside_voice, answer) = (self.since_voice < AUDIBLE, self.follower.whose.answer);
                        notes.write("look", seen.seconds, likeness, seen.level, is_beside_voice, answer);
                    }
                    self.change(seen.change);
                    self.tell_of_stop();
                }
            }
            Which::Talk(number) => {
                if let Some(talk) = self.talks.iter_mut().find(|talk| talk.number == number) {
                    talk.awaits_look = false;
                    if let (Some(ended), Some(likeness)) = (&mut talk.ended, likeness) {
                        ended.whose.look(likeness, ended.seconds());
                    }
                }
                self.tell_what_is_complete();
            }
        }
        self.read_on();
    }

    fn change(&mut self, change: Change) {
        match change {
            Change::Nothing => {}
            Change::Found => {
                // Until there are words of a person beside the voice of the eye, nobody is told that a talk has begun.
                if self.turn.is_idle() || self.current().is_none_or(|talk| !talk.is_told) {
                    return;
                }
                self.tell_of_owner(Heard::Begins);
                let words = self.turn.words().to_owned();
                if words.is_empty() {
                    return;
                }
                self.tell_of_owner(Heard::Words(words.clone()));
                if !self.is_understood() {
                    return;
                }
                if self.turn.is_settled && self.turn.is_still() {
                    self.tell_of_owner(Heard::Breath(words.clone()));
                }
                if self.turn.is_paused() {
                    self.tell_of_owner(Heard::Pause(words));
                }
            }
            Change::Dropped => {
                if let Some(stop) = self.current().and_then(|talk| talk.stop.take()) {
                    // It has stopped already, and nobody may wait for the end of that sentence.
                    self.tell_of_last(Heard::Said(stop));
                }
                self.talks.pop_back_if(|talk| !talk.is_over);
                self.before.clear();
                // How somebody else pauses says nothing.
                self.turn.set_words(String::new());
                self.turn = Turn::after(&self.turn);
            }
            Change::Lost(from) => {
                if let Some(talk) = self.current() {
                    talk.transcript.cut(from);
                }
            }
            Change::From(number) => {
                if let Some(talk) = self.current() {
                    talk.transcript.begin(number);
                }
            }
            Change::Back(pieces) => {
                // It has taken them for somebody else, and hears them once more. Their sentence may even be over by now.
                self.before.clear();
                pieces.into_iter().for_each(|piece| self.follow(piece, false));
            }
        }
    }

    /// Asks whose voice it is, when that is due.
    fn look(&mut self, is_breath: bool) {
        if let Some(sound) = self.follower.next_look(is_breath, self.since_voice < AUDIBLE) {
            (self.ask)(Ask::Look(Which::Now, sound));
        }
    }

    /// Only what can be seen, and only when it changes: this is called 20 times a second, all day.
    fn show(&mut self, loudness: f32) {
        let level = (((loudness + 55.0) / 45.0).clamp(0.0, 1.0) * 16.0).round() / 16.0;
        if level != self.level {
            self.level = level;
            (self.tell)(Heard::Level(level));
        }
    }

    fn begin(&mut self) {
        self.last += 1;
        self.talks.push_back(Talk {
            number: self.last,
            transcript: Transcript::new(self.is_patient),
            words: String::new(),
            is_unsure: false,
            guess: None,
            is_over: false,
            voice_from: (self.since_voice < NEAR).then_some((0, self.since_voice < AUDIBLE)),
            is_told: self.since_voice >= NEAR,
            held: Vec::new(),
            stop: None,
            loudness: Loudness::default(),
            is_far: false,
            is_beside_voice: false,
            ended: None,
            awaits_look: false,
            speech: Vec::new(),
        });
        (self.ask)(Ask::Ready);
    }

    /// The one in which the person speaks.
    fn current(&mut self) -> Option<&mut Talk> {
        self.talks.back_mut().filter(|talk| !talk.is_over)
    }

    fn measure(&mut self, piece: &Piece) {
        let (is_beside_voice, seeks_owner) = (self.since_voice < AUDIBLE, self.seeks_owner);
        if let Some(talk) = self.current() {
            talk.loudness.add(piece.near, is_beside_voice);
            talk.is_beside_voice |= is_beside_voice;
            if seeks_owner && talk.speech.len() < ENOUGH {
                talk.speech.extend_from_slice(&piece.samples);
            }
        }
    }

    fn add(&mut self, piece: &Piece) {
        if let Some(talk) = self.current() {
            talk.transcript.add(piece);
        }
    }

    /// All words before a breath are known.
    fn settle(&mut self) {
        let is_caught_up = self.current().is_some_and(|talk| talk.transcript.is_caught_up);
        if is_caught_up && self.turn.is_still() && !self.turn.is_settled {
            self.turn.is_settled = true;
            if self.is_understood() {
                self.tell_of_owner(Heard::Breath(self.turn.words().to_owned()));
            }
        }
    }

    /// There are words, and they are no guess. Nothing is done at once for one.
    fn is_understood(&mut self) -> bool {
        !self.turn.words().is_empty() && self.current().is_some_and(|talk| !talk.is_unsure)
    }

    fn finish(&mut self) {
        self.turn = Turn::after(&self.turn);
        if let Some(talk) = self.talks.back_mut().filter(|talk| !talk.is_over) {
            talk.is_over = true;
            talk.transcript.finish();
            if self.follower.is_on() {
                let ended = self.follower.finish();
                if let Some(sound) = ended.last_look() {
                    talk.awaits_look = true;
                    (self.ask)(Ask::Look(Which::Talk(talk.number), sound));
                }
                talk.ended = Some(ended);
            }
        }
        self.tell_what_is_complete();
    }

    fn read_on(&mut self) {
        if self.reading.is_some() {
            return;
        }
        let next = self.talks.iter_mut().find_map(|talk| Some((talk.number, talk.transcript.next()?)));
        if let Some((number, sound)) = next {
            self.reading = Some((number, 0.0));
            (self.ask)(Ask::Read(number, sound));
        }
    }

    /// Only the owner's words and pauses are told at once. What is kept back comes when a look has found the owner.
    fn tell_of_owner(&mut self, heard: Heard) {
        if self.follower.is_owner() && self.current().is_some_and(|talk| talk.is_told) {
            self.tell_of_last(heard);
        }
    }

    /// "Stop" does not wait until it is clear whose it is.
    fn tell_of_stop(&mut self) {
        let text = self.turn.words().to_owned();
        if self.follower.is_owner() || !self.follower.may_say_stop() || !means_stop(&text) {
            return;
        }
        if let Some(talk) = self.current().filter(|talk| talk.is_told && talk.stop.as_ref() != Some(&text)) {
            talk.stop = Some(text.clone());
            self.tell_of_last(Heard::Words(text));
        }
    }

    /// One talk is told after the other, also when the next one has begun before the words of the last are complete.
    fn tell_of_last(&mut self, heard: Heard) {
        let is_first = self.talks.len() < 2;
        match self.talks.back_mut() {
            Some(talk) if !is_first => talk.held.push(heard),
            _ => (self.tell)(heard),
        }
    }

    fn tell_what_is_complete(&mut self) {
        let is_complete = |talk: &mut Talk| talk.is_over && talk.transcript.is_done() && !talk.awaits_look;
        while let Some(mut talk) = self.talks.pop_front_if(is_complete) {
            // Beside the voice of the eye it may be what is left of that.
            let is_speech = talk.loudness.count() >= LONGEST_BUMP && !talk.is_beside_voice;
            let counts = !talk.is_far && (self.follower.is_on() || is_speech);
            if talk.words.is_empty()
                && let Some(guess) = talk.guess.take_if(|guess| counts || means_stop(guess))
            {
                // Somebody who has said something must not be left without an answer.
                (talk.words, talk.is_unsure) = (guess, true);
            }
            if talk.words.is_empty()
                && let Some((notes, ended)) =
                    self.notes.as_mut().zip(talk.ended.as_ref().filter(|ended| ended.whose.was_owner))
            {
                let best = Some(ended.whose.best);
                let (seconds, level) = (ended.seconds(), ended.level());
                notes.write("no words", seconds, best, level, talk.is_beside_voice, ended.whose.answer);
            }
            if !talk.words.is_empty() {
                self.troubles = 0;
                if self.is_owners(&talk) {
                    self.nearness.hear(&talk.words, &talk.loudness);
                    // Something of the voice of the eye could be in the others.
                    if self.seeks_owner && !talk.is_beside_voice {
                        self.waiting.push_back((talk.words.clone(), talk.speech));
                        self.waiting.drain(..self.waiting.len().saturating_sub(WAITING));
                    }
                    let is_guess = talk.is_unsure;
                    (self.tell)(if is_guess { Heard::Guess(talk.words) } else { Heard::Said(talk.words) });
                } else if let Some(stop) = talk.stop {
                    (self.tell)(Heard::Said(stop));
                }
            } else if talk.is_far {
                self.nearness.refuse();
            }
            if let Some(next) = self.talks.front_mut() {
                next.held.drain(..).for_each(|heard| (self.tell)(heard));
            }
        }
    }

    /// Whether a sentence that is over was for Eyeline, as far as the voice tells.
    fn is_owners(&mut self, talk: &Talk) -> bool {
        let Some(ended) = &talk.ended else { return true };
        let is_owners = self.follower.is_owners(&talk.words, ended, talk.is_beside_voice);
        (self.ask)(Ask::Ended(ended.whose.was_owner));
        if let Some(notes) = &mut self.notes {
            let what = if is_owners { "said" } else { "left out" };
            let best = Some(ended.whose.best);
            notes.write(what, ended.seconds(), best, ended.level(), talk.is_beside_voice, ended.whose.answer);
        }
        is_owners
    }
}

/// The first words, and the others.
fn split_after(text: &str, count: usize) -> (&str, &str) {
    let mut at = 0;
    for word in text.split_inclusive(' ').take(count) {
        at += word.len();
    }
    text.split_at(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parakeet::LONGEST;
    use crate::slicer::SIZE;
    use std::sync::{Arc, Mutex};

    /// Somebody who speaks to a listener. Each piece of what they say has a name of its own, "b7", and the reader writes down
    /// the names that it finds in the sound.
    struct Person {
        listener: Listener,
        asked: Arc<Mutex<Vec<Ask>>>,
        heard: Arc<Mutex<Vec<Heard>>>,
        said: usize,
        /// The reader answers at once.
        is_quick: bool,
        since_voice: f64,
        volume: f32,
        reads: fn(&[f32]) -> Option<String>,
        /// The words are a guess.
        is_unsure: bool,
        /// Somebody else speaks now, who is not at all like the owner.
        is_stranger: bool,
        looks: bool,
        /// So much the voice is like the owner's, whoever speaks.
        likeness: Option<f32>,
        /// A look at a voice takes as long as so many pieces of sound. These are not finished: when, and what they will find.
        look_takes: usize,
        looking: Vec<(usize, Which, Option<f32>)>,
        /// So many pieces have come.
        count: usize,
    }

    fn names_in(sound: &[f32]) -> Option<String> {
        assert!(sound.len() <= LONGEST && sound.len().is_multiple_of(SIZE));
        let names =
            sound.chunks(SIZE).filter(|piece| piece[1] > 0.0).map(|piece| format!("b{}", (piece[1] * 1e6).round()));
        Some(names.collect::<Vec<_>>().join(" "))
    }

    impl Person {
        fn new() -> Self {
            let (asked, heard) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
            let (ask, tell) = (Arc::clone(&asked), Arc::clone(&heard));
            let listener = Listener::new(
                &["ClickUp".into()],
                Arc::new(move |heard| tell.lock().unwrap().push(heard)),
                move |what| ask.lock().unwrap().push(what),
            );
            Self {
                listener,
                asked,
                heard,
                said: 0,
                is_quick: true,
                since_voice: f64::INFINITY,
                volume: 0.2,
                reads: names_in,
                is_unsure: false,
                is_stranger: false,
                looks: true,
                likeness: None,
                look_takes: 0,
                looking: Vec::new(),
                count: 0,
            }
        }

        fn hear(&mut self, piece: Vec<f32>) -> Result<(), &'static str> {
            self.count += 1;
            for (_, which, likeness) in self.looking.extract_if(.., |(at, ..)| *at <= self.count) {
                self.listener.see(which, likeness);
            }
            self.listener.hear_beside(Piece::new(piece), self.since_voice)?;
            if self.is_quick { self.read() } else { Ok(()) }
        }

        /// The reader does what it was asked for.
        fn read(&mut self) -> Result<(), &'static str> {
            loop {
                let next = self.asked.lock().unwrap().pop();
                match next {
                    Some(Ask::Read(talk, sound)) => {
                        let words = (self.reads)(&sound).map(|text| Reading { text, is_unsure: self.is_unsure });
                        self.listener.take(Answer { talk, words, seconds: 0.1 })?;
                    }
                    Some(Ask::Look(which, sound)) => {
                        let owners = sound.chunks(SIZE).filter(|piece| piece[2] > 0.0).count();
                        let likeness = 0.6 * owners as f32 / (sound.len() / SIZE) as f32;
                        let likeness = self.likeness.unwrap_or(likeness);
                        let likeness = self.looks.then_some(likeness);
                        match self.look_takes {
                            0 => self.listener.see(which, likeness),
                            pieces => self.looking.push((self.count + pieces, which, likeness)),
                        }
                    }
                    Some(Ask::Ready | Ask::Know(_) | Ask::Ended(_) | Ask::Meet(_)) => {}
                    None => return Ok(()),
                }
            }
        }

        fn speak(&mut self, seconds: f64) -> Result<(), &'static str> {
            for _ in 0..(seconds * 20.0) as usize {
                self.said += 1;
                // There are short holes in all speech. What goes on without any is a fan.
                let mut piece = vec![if self.said.is_multiple_of(10) { -0.0004 } else { -self.volume }; SIZE];
                piece[1] = self.said as f32 / 1e6;
                piece[2] = if self.is_stranger { -1e-6 } else { 1e-6 };
                self.hear(piece)?;
            }
            Ok(())
        }

        fn be_quiet(&mut self, seconds: f64) -> Result<(), &'static str> {
            (0..(seconds * 20.0) as usize).try_for_each(|_| self.hear(vec![-0.0004; SIZE]))
        }

        /// Everything but how loud it was.
        fn heard(&self) -> Vec<Heard> {
            let is_level = |heard: &Heard| matches!(heard, Heard::Level(_));
            self.heard.lock().unwrap().iter().filter(|heard| !is_level(heard)).cloned().collect()
        }

        fn told(&self) -> Vec<String> {
            self.heard()
                .into_iter()
                .filter_map(|heard| if let Heard::Said(text) | Heard::Guess(text) = heard { Some(text) } else { None })
                .collect()
        }
    }

    /// "b1 b2 b3"
    fn pieces(numbers: std::ops::RangeInclusive<usize>) -> String {
        numbers.map(|number| format!("b{number}")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn hears_one_thought_over_a_pause_and_then_the_next() {
        let mut person = Person::new();
        person.speak(1.0).unwrap();
        person.be_quiet(0.6).unwrap();
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), [pieces(1..=40), pieces(41..=60)]);
        // Nothing comes twice.
        let words: Vec<Heard> = person.heard().into_iter().filter(|heard| matches!(heard, Heard::Words(_))).collect();
        assert!(words.len() > 3 && words.windows(2).all(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn brings_all_words_in_a_breath_before_the_turn_is_over() {
        let mut person = Person::new();
        person.be_quiet(0.5).unwrap();
        person.speak(0.4).unwrap();
        person.be_quiet(0.3).unwrap();
        let all = pieces(1..=8);
        let heard = person.heard();
        assert_eq!(heard[0], Heard::Begins);
        let end = [Heard::Words(all.clone()), Heard::Breath(all.clone()), Heard::Pause(all.clone())];
        assert_eq!(heard[heard.len() - 3..], end);
        person.be_quiet(1.0).unwrap();
        assert_eq!(person.heard().last(), Some(&Heard::Said(all)));
        let heard = person.heard.lock().unwrap();
        let levels: Vec<&Heard> = heard.iter().filter(|heard| matches!(heard, Heard::Level(_))).collect();
        assert!(levels.len() > 1 && levels.last() == Some(&&Heard::Level(0.0)));
    }

    /// A bump begins like a sentence, and nobody knows its words.
    #[test]
    fn a_pause_without_words_is_none() {
        let mut person = Person::new();
        person.reads = |_| Some("Um.".into());
        person.speak(0.5).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.heard(), [Heard::Begins]);
    }

    #[test]
    fn leaves_a_film_in_the_room_to_itself() {
        let mut person = Person::new();
        for _ in 0..4 {
            person.speak(1.0).unwrap();
            person.be_quiet(2.6).unwrap();
        }
        let known = person.told();
        assert_eq!(known.len(), 4);
        known.iter().for_each(|sentence| person.listener.learn(sentence, true));
        // Thirty decibels less: from the other end of the room.
        person.volume = 0.006;
        person.heard.lock().unwrap().clear();
        person.speak(1.0).unwrap();
        person.be_quiet(2.6).unwrap();
        assert_eq!(person.heard(), [Heard::Begins]);
        person.reads = |_| Some("Eyeline, come here.".into());
        person.speak(1.0).unwrap();
        person.be_quiet(2.6).unwrap();
        assert_eq!(person.told(), ["Eyeline, come here."]);
        // The person goes on.
        (person.volume, person.reads) = (0.2, names_in);
        person.speak(1.0).unwrap();
        person.be_quiet(2.6).unwrap();
        assert_eq!(person.told().len(), 2);
    }

    #[test]
    fn hears_nothing_in_a_quiet_room() {
        let mut person = Person::new();
        person.be_quiet(5.0).unwrap();
        assert!(person.heard.lock().unwrap().is_empty() && person.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn is_silent_once_stopped() {
        let mut person = Person::new();
        person.is_quick = false;
        person.speak(1.0).unwrap();
        person.listener.stop();
        person.heard.lock().unwrap().clear();
        person.read().unwrap();
        assert!(person.heard.lock().unwrap().is_empty());
        // And it can begin again.
        person.is_quick = true;
        person.speak(0.5).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), [pieces(21..=30)]);
    }

    #[test]
    fn loses_nothing_of_a_long_story() {
        let mut person = Person::new();
        person.speak(22.0).unwrap();
        person.be_quiet(0.4).unwrap();
        person.speak(18.0).unwrap();
        person.be_quiet(0.4).unwrap();
        person.speak(1.0).unwrap();
        person.be_quiet(2.0).unwrap();
        assert!(person.told() == [pieces(1..=820)], "{:?}", person.told());
    }

    #[test]
    fn a_slow_reader_mixes_nothing_up() {
        let mut person = Person::new();
        person.is_quick = false;
        person.speak(0.4).unwrap();
        person.be_quiet(1.7).unwrap();
        person.speak(0.4).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.heard(), [Heard::Begins]);
        person.read().unwrap();
        assert_eq!(person.told(), [pieces(1..=8), pieces(9..=16)]);
        let begins = person.heard().iter().rposition(|heard| *heard == Heard::Begins);
        assert!(begins > person.heard().iter().position(|heard| matches!(heard, Heard::Said(_))));
    }

    #[test]
    fn a_reader_that_stumbles_loses_no_words_and_one_that_is_broken_is_given_up() {
        let mut person = Person::new();
        person.speak(0.7).unwrap();
        person.reads = |_| None;
        person.speak(0.7).unwrap();
        assert_eq!(person.told(), [pieces(1..=12)]);
        person.reads = names_in;
        person.speak(0.5).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told().len(), 2);
        person.reads = |_| None;
        assert_eq!(person.speak(10.0), Err(BROKEN));
    }

    #[test]
    fn a_reader_that_never_answers_is_given_up() {
        let mut person = Person::new();
        person.is_quick = false;
        person.speak(1.0).unwrap();
        assert_eq!(person.be_quiet(40.0), Err(BROKEN));
    }

    #[test]
    fn writes_names_their_way_and_leaves_out_what_is_no_speech() {
        let mut person = Person::new();
        person.reads = |_| Some("Um, open click up.".into());
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        person.reads = |_| Some("Um.".into());
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told().len(), 1);
        assert!(person.told()[0].ends_with("open ClickUp."), "{:?}", person.told());
    }

    #[test]
    fn the_voice_of_the_eye_is_nobody() {
        let mut person = Person::new();
        person.listener.expect("That did not work.", true);
        person.reads = |_| Some("That didn't".into());
        person.since_voice = 0.0;
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.heard(), []);
        // The same words later are the person's.
        person.since_voice = 5.0;
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), ["That didn't"]);
    }

    #[test]
    fn what_was_said_before_the_voice_began_stays() {
        let mut person = Person::new();
        person.listener.expect("That did not work.", true);
        person.reads = |_| Some("Open the folder.".into());
        person.speak(1.0).unwrap();
        person.be_quiet(0.3).unwrap();
        person.since_voice = 0.0;
        person.reads = |_| Some("Open the folder. That didn't work".into());
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), ["Open the folder."]);
    }

    /// Somebody whose voice it knows, and who can fall silent for a stranger.
    fn owner() -> Person {
        let mut person = Person::new();
        person.listener.follow_owner(None);
        person
    }

    impl Person {
        fn stranger_speaks(&mut self, seconds: f64) {
            (self.is_stranger, self.volume) = (true, 0.08);
            self.speak(seconds).unwrap();
            (self.is_stranger, self.volume) = (false, 0.2);
        }
    }

    #[test]
    fn tells_nothing_of_what_others_say() {
        let mut person = owner();
        person.stranger_speaks(3.0);
        person.be_quiet(1.7).unwrap();
        person.stranger_speaks(0.4);
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.heard(), []);
        // The owner is told, and nothing is missing from the beginning.
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), [pieces(69..=88)]);
        assert_eq!(person.heard()[0], Heard::Begins);
    }

    #[test]
    fn how_others_pause_says_nothing_about_the_owner() {
        let mut person = owner();
        for _ in 0..8 {
            person.stranger_speaks(1.5);
            person.be_quiet(1.5).unwrap();
        }
        person.speak(1.0).unwrap();
        person.be_quiet(1.4).unwrap();
        assert_eq!(person.told().len(), 1, "it does not wait longer for them");
    }

    /// On a slow computer it is only clear after some words that the owner speaks, and then all of them have to be there.
    #[test]
    fn loses_no_word_of_its_owner_among_others_however_long_a_look_takes() {
        for look_takes in [0, 4, 8, 14] {
            let mut person = owner();
            person.look_takes = look_takes;
            person.stranger_speaks(3.0);
            person.speak(2.0).unwrap();
            person.stranger_speaks(3.0);
            person.be_quiet(2.6).unwrap();
            let told = person.told();
            assert_eq!(told.len(), 1, "{look_takes} pieces: {told:?}");
            assert!(told[0].contains(&pieces(61..=100)), "{look_takes} pieces: {told:?}");
            let count = told[0].split(' ').count();
            assert!(count < 40 + 14, "{look_takes} pieces: {count}, {told:?}");
        }
    }

    /// Nobody has been heard before, so all of it is a sentence until a look finds the owner in it.
    #[test]
    fn a_few_words_of_somebody_else_right_before_its_owner_are_left_out() {
        for look_takes in [0, 4, 8] {
            let mut person = owner();
            person.look_takes = look_takes;
            person.stranger_speaks(0.8);
            person.speak(3.0).unwrap();
            person.be_quiet(2.6).unwrap();
            let told = person.told();
            assert_eq!(told.len(), 1, "{look_takes} pieces: {told:?}");
            assert!(told[0].ends_with(&pieces(17..=76)), "{look_takes} pieces: {told:?}");
            let count = told[0].split(' ').count();
            assert!(count < 60 + 8, "{look_takes} pieces: {count}, {told:?}");
        }
    }

    /// The looks were never sure enough to give the sentence up, so its beginning is still there when the owner is found.
    #[test]
    fn a_sentence_that_somebody_else_has_begun_is_cut_where_its_owner_begins() {
        let mut person = owner();
        person.stranger_speaks(0.8);
        person.likeness = Some(0.22);
        person.speak(0.2).unwrap();
        person.likeness = Some(0.6);
        person.speak(0.2).unwrap();
        person.likeness = None;
        person.speak(2.0).unwrap();
        person.be_quiet(2.6).unwrap();
        let told = person.told();
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].ends_with(&pieces(17..=64)) && told[0].split(' ').count() < 48 + 8, "{told:?}");
    }

    #[test]
    fn hears_its_owner_among_others_who_talk_all_the_time() {
        let mut person = owner();
        person.stranger_speaks(3.0);
        person.speak(3.0).unwrap();
        person.stranger_speaks(3.0);
        person.be_quiet(1.7).unwrap();
        let told = person.told();
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains(&pieces(61..=120)), "{told:?}");
        let count = told[0].split(' ').count();
        assert!(count < 60 + 8, "{count} pieces, {told:?}");
    }

    #[test]
    fn a_short_order_is_looked_at_once_more_when_it_is_over() {
        let mut person = owner();
        person.speak(0.4).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), [pieces(1..=8)]);
    }

    /// It is too short to be sure whose it is, and must not wait for that.
    #[test]
    fn a_short_stop_counts_when_nobody_knows_whose_it_is() {
        let mut person = owner();
        person.likeness = Some(0.1);
        person.reads = |_| Some("Stop.".into());
        person.speak(0.4).unwrap();
        person.be_quiet(0.3).unwrap();
        assert_eq!(person.heard(), [Heard::Words("Stop.".into())], "before the sentence is over");
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), ["Stop."]);
        person.reads = |_| Some("Open it.".into());
        person.speak(0.4).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), ["Stop."], "nothing else does");
        // So short that it is looked at only when it is over.
        person.reads = |_| Some("Stop.".into());
        person.speak(0.3).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), ["Stop.", "Stop."]);
    }

    /// What the owner says is no noise, however unclear it is.
    #[test]
    fn loses_no_unclear_word_of_the_owner() {
        let mut person = owner();
        person.is_unsure = true;
        person.reads = |_| Some("Go bag.".to_string());
        person.speak(0.4).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), ["Go bag."]);
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), ["Go bag.", "Go bag."]);
        // Nothing is done at once for a guess.
        let is_early = |heard: &Heard| matches!(heard, Heard::Breath(_) | Heard::Pause(_) | Heard::Said(_));
        assert!(!person.heard().iter().any(is_early), "{:?}", person.heard());
        person.stranger_speaks(1.0);
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told().len(), 2, "but a noise or somebody else is nothing");
    }

    #[test]
    fn a_guess_does_not_replace_what_was_understood() {
        let mut person = owner();
        person.reads = |_| Some("Open the folder.".into());
        person.speak(1.0).unwrap();
        person.is_unsure = true;
        person.reads = |_| Some("Oh.".to_string());
        person.speak(0.3).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), ["Open the folder."]);
        // The other way round it does.
        person.speak(1.0).unwrap();
        person.is_unsure = false;
        person.reads = |_| Some("Oh, open the mail.".to_string());
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told()[1..], ["Oh, open the mail."]);
    }

    /// Nobody has told it whose Eyeline it is yet.
    #[test]
    fn a_bump_is_shorter_than_an_unclear_word() {
        let mut person = Person::new();
        person.is_unsure = true;
        person.reads = |_| Some("Please.".to_string());
        person.speak(0.3).unwrap();
        person.be_quiet(1.7).unwrap();
        assert!(person.told().is_empty(), "{:?}", person.told());
        person.speak(0.8).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), ["Please."]);
        person.reads = |_| Some("Stop.".to_string());
        person.speak(0.3).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), ["Please.", "Stop."], "no bump sounds like that");
        // What is left of the voice of the eye is unclear too.
        person.since_voice = 0.0;
        person.reads = |_| Some("Please.".to_string());
        person.speak(0.8).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told().len(), 2);
    }

    /// Whoever was told of its words waits for its end.
    #[test]
    fn a_stop_that_was_told_has_an_end() {
        let mut person = owner();
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        person.heard.lock().unwrap().clear();
        // As loud as the owner, and only at the end it is clear that it was hardly them.
        (person.likeness, person.is_quick) = (Some(0.0), false);
        person.reads = |_| Some("Stop.".into());
        person.speak(0.4).unwrap();
        person.be_quiet(0.3).unwrap();
        person.is_quick = true;
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.heard(), [Heard::Words("Stop.".into()), Heard::Said("Stop.".into())]);
    }

    #[test]
    fn somebody_else_cannot_stop_it() {
        let mut person = owner();
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        person.heard.lock().unwrap().clear();
        person.reads = |_| Some("Stop.".into());
        for seconds in [0.4, 2.0] {
            (person.is_stranger, person.volume) = (true, 0.02);
            person.speak(seconds).unwrap();
            person.be_quiet(1.7).unwrap();
            assert_eq!(person.heard(), [], "from far away");
        }
        // As loud as the owner, it can be them until a look says otherwise. Then that sentence has an end too.
        person.volume = 0.2;
        person.speak(0.4).unwrap();
        person.reads = |_| Some("Stop the car, mum.".into());
        person.speak(2.0).unwrap();
        person.be_quiet(1.7).unwrap();
        let heard = person.heard();
        assert!(heard.is_empty() || heard == [Heard::Words("Stop.".into()), Heard::Said("Stop.".into())], "{heard:?}");
    }

    #[test]
    fn whoever_calls_it_by_its_name_is_heard() {
        let mut person = owner();
        person.reads = |_| Some("Hey Eyeline, stop.".into());
        person.stranger_speaks(2.0);
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), ["Hey Eyeline, stop."]);
    }

    #[test]
    fn everybody_is_heard_when_the_person_wants_that_or_nobody_can_look() {
        let mut person = owner();
        person.listener.hear_anybody(true);
        person.stranger_speaks(1.0);
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told().len(), 1);
        person.listener.hear_anybody(false);
        person.stranger_speaks(1.0);
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told().len(), 1);
        person.looks = false;
        person.stranger_speaks(1.0);
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told().len(), 2);
    }

    fn met(person: &Person) -> Vec<usize> {
        let asked = person.asked.lock().unwrap();
        asked
            .iter()
            .filter_map(|ask| if let Ask::Meet(speech) = ask { Some(speech.len() / SIZE) } else { None })
            .collect()
    }

    #[test]
    fn seeks_its_owner_in_the_sentences_that_were_for_it() {
        let mut person = Person::new();
        person.listener.seek_owner(None);
        for seconds in [1.5, 1.0, 2.0] {
            person.speak(seconds).unwrap();
            person.be_quiet(1.7).unwrap();
        }
        let told = person.told();
        assert_eq!(told.len(), 3);
        assert!(met(&person).is_empty(), "nobody has said yet whether they were");
        person.listener.learn(&told[2], true);
        person.listener.learn(&told[0], false);
        person.listener.learn("Somebody typed this.", true);
        assert_eq!(met(&person), [40]);
        person.listener.learn(&told[2], true);
        assert_eq!(met(&person), [40], "each only once");
        // Whoever wants everybody to be heard is not followed.
        person.listener.hear_anybody(true);
        person.listener.learn(&told[1], true);
        assert_eq!(met(&person), [40]);
    }

    #[test]
    fn does_not_learn_a_voice_beside_its_own() {
        let mut person = Person::new();
        person.listener.seek_owner(None);
        person.speak(1.0).unwrap();
        person.since_voice = 0.0;
        person.speak(1.0).unwrap();
        person.since_voice = f64::INFINITY;
        person.be_quiet(1.7).unwrap();
        for sentence in person.told() {
            person.listener.learn(&sentence, true);
        }
        assert!(met(&person).is_empty());
    }

    #[test]
    fn follows_its_owner_from_the_next_sentence_on() {
        let mut person = Person::new();
        person.listener.seek_owner(None);
        person.stranger_speaks(1.0);
        person.listener.has_found_owner();
        person.stranger_speaks(1.0);
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), [pieces(1..=40)], "this one had begun before");
        person.stranger_speaks(1.0);
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told().len(), 1);
        person.speak(1.0).unwrap();
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told().len(), 2);
    }

    /// Else the person's own switch would only let in those who are near.
    #[test]
    fn everybody_is_heard_also_from_far_away() {
        let mut person = owner();
        person.listener.hear_anybody(true);
        for _ in 0..5 {
            person.speak(1.0).unwrap();
            person.be_quiet(2.6).unwrap();
            let last = person.told().pop().unwrap();
            person.listener.learn(&last, true);
        }
        person.volume = 0.01;
        person.speak(1.0).unwrap();
        person.be_quiet(2.6).unwrap();
        assert_eq!(person.told().len(), 6);
    }

    #[test]
    fn a_slow_computer_reads_only_in_the_pauses() {
        let mut person = Person::new();
        person.listener.be_patient(true);
        person.speak(3.0).unwrap();
        assert_eq!(person.heard(), [Heard::Begins], "no words yet");
        person.be_quiet(1.7).unwrap();
        assert_eq!(person.told(), [pieces(1..=60)]);
    }
}
