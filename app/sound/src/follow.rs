use crate::slicer::Piece;
use eye_core::words::means_stop;
use parts::calls_by_name;
use std::collections::VecDeque;

/// Whether the one who speaks now is the owner, from looks at their voice. The longer the piece, the surer a look: with 1.2
/// seconds, the right voice mostly gets 0.3 to 0.8, and another one less than 0.3.
#[derive(Clone, Debug, PartialEq)]
pub struct Whose {
    pub answer: Answer,
    /// It was the owner at some time, whoever goes on now.
    pub was_owner: bool,
    /// The likest look so far.
    pub best: f32,
    against: f64,
    /// Below this it is somebody else.
    other: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Unknown,
    Owner,
    Other,
}

/// From here on it is the owner, and below this it is somebody else.
const OWNER: f32 = 0.3;
const OTHER: f32 = 0.18;
/// Whoever is usually found much more clearly than that is told from others who are a little like them: by this share of how
/// clear they usually are, but never above that.
const SHARE: f32 = 0.35;
const MOST_LIKE_OTHER: f32 = 0.25;
/// "Stop" is too short to be sure whose it is, and must not wait for that. This is enough for it.
const FOR_A_STOP: f32 = 0.08;
/// A moment has to be quieter by so many decibels to be taken for the end of somebody else, for each piece that it lies among
/// what seems to be the owner's.
const INTO_THEIRS: f32 = 7.0;
/// In doubt so many pieces of the other one stay: that does less harm than half a word of the owner that is missing.
const LEAN: usize = 3;
/// A look at less than so many seconds is less sure.
const SHORT: f64 = 0.85;

impl Whose {
    fn new(is_other: bool, other: f32) -> Self {
        let answer = if is_other { Answer::Other } else { Answer::Unknown };
        Self { answer, was_owner: false, best: -1.0, against: 0.0, other }
    }

    pub fn look(&mut self, likeness: f32, seconds: f64) {
        self.best = self.best.max(likeness);
        if likeness >= if seconds < SHORT { 0.25 } else { OWNER } {
            (self.answer, self.against, self.was_owner) = (Answer::Owner, 0.0, true);
        } else if likeness < self.other {
            self.against += if seconds < SHORT { 0.5 } else { 1.0 };
            // The owner is not given up as quickly: a cough, or a word at the same time.
            if self.against >= if self.answer == Answer::Owner { 2.0 } else { 1.5 } {
                self.answer = Answer::Other;
            }
        } else {
            self.against = (self.against - 0.5).max(0.0);
        }
    }

    /// They have called Eyeline by its name, or their voice cannot be looked at.
    fn trust(&mut self) {
        (self.answer, self.was_owner) = (Answer::Owner, true);
    }

    /// A sentence is over that was too short to be sure. `is_as_loud`: as the owner usually is.
    pub fn may_be_owner(&self, is_as_loud: bool) -> bool {
        self.was_owner || (self.answer == Answer::Unknown && self.best >= if is_as_loud { 0.12 } else { 0.22 })
    }
}

/// Follows the owner among others, by what their voice is like. It gets every piece of sound, says which ones to look at, and
/// draws its conclusions from the answers. Without a voice that it knows, everybody is the owner.
pub struct Follower {
    knows_owner: bool,
    hears_anybody: bool,
    pub whose: Whose,
    /// The last seconds, and what of them was speech since the last pause.
    recent: VecDeque<Placed>,
    speech: VecDeque<Placed>,
    /// So many pieces of speech have come since the last look.
    unseen: usize,
    looking: Option<Look>,
    /// The last ones, whatever they found, and how much looks are usually like the owner: those at them, and those at others.
    looks: VecDeque<Looked>,
    likes: (f32, f32),
    /// The piece with which the owner has begun, as far as that is known.
    owner_from: u64,
    /// The owner has been found, but the first look was not like them. Somebody else may have begun, so that has to be looked at.
    doubts: bool,
    /// The first piece of speech since somebody last paused.
    begins: u64,
    /// How loud it was at the last look.
    seen_level: f32,
    /// A look that was begun before belongs to somebody who has finished.
    speaker: u64,
    quiet_for: f64,
    clock: f64,
    /// Others have been heard, and may go on until then.
    crowd_until: f64,
    owners_level: Option<f32>,
    others_level: Option<f32>,
    /// How loud the owner's last sentences were.
    levels: VecDeque<f32>,
}

/// A piece of sound and its number.
#[derive(Clone)]
struct Placed {
    at: u64,
    piece: Piece,
    /// Louder than the room.
    is_loud: bool,
}

/// A look whose answer has not come yet.
struct Look {
    speaker: u64,
    /// The numbers of its pieces.
    pieces: Vec<u64>,
    seconds: f64,
    level: f32,
    is_beside_voice: bool,
    /// It is a look back at who has begun.
    is_back: bool,
}

/// A look with its answer.
struct Looked {
    pieces: Vec<u64>,
    likeness: f32,
}

/// What an answer changes.
pub enum Change {
    Nothing,
    /// The one who speaks is the owner. What was kept back can be told.
    Found,
    /// It is somebody else, and nothing of it was for Eyeline.
    Dropped,
    /// The owner has stopped, and somebody else goes on from the piece with this number.
    Lost(u64),
    /// The owner has begun among others. This is their sound so far.
    Back(Vec<Piece>),
    /// It is the owner, but before the piece with this number it was somebody else.
    From(u64),
}

/// For the notes: what a look has shown.
pub struct Seen {
    pub change: Change,
    pub seconds: f64,
    pub level: f32,
}

/// The owner's voice can be looked at after so many pieces of speech: 0.6 seconds.
const FIRST: usize = 12;
/// The next look comes after so many more while it is not clear who speaks, and among others. Fewer would cost more there: what
/// somebody else says would be read for longer, and reading costs ten times as much as looking.
const AGAIN: usize = 6;
/// Where nobody else has been heard, the same person is looked at again after so many pieces of speech, or when it becomes
/// louder or quieter by so many decibels, because then it may be somebody else.
const LATER: usize = 40;
const JUMP: f32 = 8.0;
/// Until it has heard so many sentences of the owner it looks more often, so that it learns how they sound.
const KNOWN: usize = 10;
const TO_LEARN: usize = 12;
/// So many pieces are looked at together at the most. Whoever comes after somebody else is found sooner in a short piece.
const LONGEST: usize = 30;
const SHORTER: usize = 18;
/// In a breath these are enough.
const IN_A_BREATH: usize = 6;
/// So many of the last pieces are kept: five seconds. On a slow computer it takes long until it is clear who speaks.
const RECENT: usize = 100;
/// After so many seconds of silence it may be somebody new.
const PAUSE: f64 = 0.35;
/// Others who have been heard are expected for so many seconds.
const CROWD: f64 = 60.0;
/// So many sentences tell how loud the owner is.
const REMEMBERED: usize = 20;

impl Follower {
    pub fn new(knows_owner: bool) -> Self {
        Self {
            knows_owner,
            hears_anybody: false,
            whose: Whose::new(false, OTHER),
            recent: VecDeque::new(),
            speech: VecDeque::new(),
            unseen: 0,
            looking: None,
            looks: VecDeque::new(),
            likes: (0.5, 0.05),
            owner_from: 0,
            doubts: false,
            begins: 0,
            seen_level: -100.0,
            speaker: 0,
            quiet_for: 0.0,
            clock: 0.0,
            crowd_until: 0.0,
            owners_level: None,
            others_level: None,
            levels: VecDeque::new(),
        }
    }

    /// It has learnt the voice of its owner now.
    pub fn know_owner(&mut self) {
        self.knows_owner = true;
        self.stop();
    }

    pub fn knows_owner(&self) -> bool {
        self.knows_owner
    }

    pub fn hears_anybody(&self) -> bool {
        self.hears_anybody
    }

    /// It listens to one person only.
    pub fn is_on(&self) -> bool {
        self.knows_owner && !self.hears_anybody
    }

    /// From now on it listens to everybody, or to its owner again.
    pub fn hear_anybody(&mut self, anybody: bool) {
        self.hears_anybody = anybody;
        self.stop();
    }

    /// Forgets who has spoken, but not how loud they are.
    pub fn stop(&mut self) {
        (self.whose, self.unseen, self.speaker) = (Whose::new(false, self.other()), 0, self.speaker + 1);
        self.recent.clear();
        self.speech.clear();
    }

    pub fn is_owner(&self) -> bool {
        !self.is_on() || self.whose.answer == Answer::Owner
    }

    /// A "stop" that is heard now counts, although nobody knows yet whose it is. Only somebody else for sure cannot say it.
    pub fn may_say_stop(&self) -> bool {
        let loudest = self.speech.iter().map(|placed| placed.piece.loudness).fold(-100.0, f32::max);
        let is_as_loud = self.owners_level.is_some_and(|owners| loudest > owners - 12.0);
        self.whose.answer == Answer::Unknown && (self.whose.best >= FOR_A_STOP || is_as_loud)
    }

    /// Others are near, and the owner may be heard a little late.
    pub fn is_in_a_crowd(&self) -> bool {
        self.clock < self.crowd_until
    }

    /// True when this piece is somebody else, or as faint as those who are not at the microphone. `is_loud`: louder than the
    /// room. `is_idle`: no sentence has begun.
    pub fn hear(&mut self, piece: &Piece, is_loud: bool, is_idle: bool) -> bool {
        if !self.is_on() {
            return false;
        }
        self.clock += Piece::SECONDS;
        let placed = Placed { at: piece.number, piece: piece.clone(), is_loud };
        push(&mut self.recent, placed.clone(), RECENT);
        if !is_loud {
            self.quiet_for += Piece::SECONDS;
            return self.whose.answer == Answer::Other;
        }
        if self.quiet_for >= PAUSE {
            // Perhaps somebody new. Who has not finished their sentence stays the owner until a look says otherwise.
            self.speech.clear();
            (self.unseen, self.speaker, self.begins) = (0, self.speaker + 1, piece.number);
            if is_idle {
                self.whose = Whose::new(false, self.other());
            }
        }
        self.quiet_for = 0.0;
        push(&mut self.speech, placed, LONGEST);
        self.unseen += 1;
        self.whose.answer == Answer::Other || self.is_faint()
    }

    /// Others are near, and this is much fainter than the owner is.
    fn is_faint(&self) -> bool {
        let Some(owners) = self.owners_level.filter(|_| self.whose.answer == Answer::Owner && self.is_in_a_crowd())
        else {
            return false;
        };
        self.recent.iter().rev().take(3).all(|placed| placed.piece.loudness < owners - 16.0)
    }

    /// The sound that has to be looked at now, if any. The answer belongs into `see`, and until then there is no more.
    /// `is_breath`: the one who speaks has just stopped.
    pub fn next_look(&mut self, is_breath: bool, is_beside_voice: bool) -> Option<Vec<f32>> {
        if !self.is_on() || self.looking.is_some() || self.unseen == 0 {
            return None;
        }
        if std::mem::take(&mut self.doubts) {
            let is_speech = |placed: &&Placed| placed.at >= self.begins && placed.is_loud;
            let first: Vec<&Placed> = self.recent.iter().filter(is_speech).take(SHORTER).collect();
            if first.len() == SHORTER {
                self.looking = Some(self.look(&first, is_beside_voice, true));
                return Some(first.iter().flat_map(|placed| &placed.piece.samples).copied().collect());
            }
        }
        let is_unknown = self.whose.answer == Answer::Unknown;
        let is_due = self.speech.len() >= FIRST && self.unseen >= AGAIN;
        let is_due = is_due && (is_unknown || self.is_in_a_crowd() || self.may_be_new());
        if !is_due && !(is_breath && is_unknown && self.speech.len() >= IN_A_BREATH) {
            return None;
        }
        self.unseen = 0;
        let length = self.speech.len().min(if is_unknown { LONGEST } else { SHORTER });
        let pieces: Vec<&Placed> = self.speech.iter().skip(self.speech.len() - length).collect();
        let look = self.look(&pieces, is_beside_voice, false);
        let sound = pieces.iter().flat_map(|placed| &placed.piece.samples).copied().collect();
        (self.seen_level, self.looking) = (look.level, Some(look));
        Some(sound)
    }

    fn look(&self, pieces: &[&Placed], is_beside_voice: bool, is_back: bool) -> Look {
        Look {
            speaker: self.speaker,
            pieces: pieces.iter().map(|placed| placed.at).collect(),
            seconds: pieces.len() as f64 * Piece::SECONDS,
            level: loudness_of(pieces),
            is_beside_voice,
            is_back,
        }
    }

    /// Nobody else has been heard, and still somebody new may be speaking: it is some time since the last look, or it is louder
    /// or quieter now than it was then.
    fn may_be_new(&self) -> bool {
        let latest: Vec<&Placed> = self.speech.iter().rev().take(AGAIN).collect();
        let often = if self.levels.len() < KNOWN { TO_LEARN } else { LATER };
        (loudness_of(&latest) - self.seen_level).abs() >= JUMP || self.unseen >= often
    }

    /// The answer to the last look, and the words that the one who speaks has said. No likeness: it could not be looked at. Then
    /// everybody is heard, rather than nobody.
    pub fn see(&mut self, likeness: Option<f32>, said: &str) -> Option<Seen> {
        let look = self.looking.take()?;
        if look.speaker != self.speaker {
            return None;
        }
        if look.is_back {
            let is_other = likeness.is_some_and(|likeness| likeness < self.other());
            let likeness = likeness.filter(|_| is_other && self.whose.answer == Answer::Owner)?;
            self.looks.push_front(Looked { pieces: look.pieces, likeness });
            let from = self.recent.get(self.beginning(true))?.at;
            self.owner_from = from;
            return Some(Seen { change: Change::From(from), seconds: look.seconds, level: look.level });
        }
        if let Some(likeness) = likeness {
            if likeness >= OWNER {
                self.likes.0 = self.likes.0 * 0.8 + likeness * 0.2;
            } else if likeness < self.other() {
                self.likes.1 = self.likes.1 * 0.7 + likeness * 0.3;
            }
            self.whose.other = self.other();
            push(&mut self.looks, Looked { pieces: look.pieces, likeness }, REMEMBERED);
        }
        let was = self.whose.answer;
        match likeness {
            Some(likeness) => self.whose.look(likeness, look.seconds),
            None => self.whose.trust(),
        }
        if was == Answer::Unknown && self.whose.answer == Answer::Other && calls_by_name(said) {
            self.whose.trust();
        }
        let now = self.whose.answer;
        if now == Answer::Owner && likeness.is_some_and(|likeness| likeness >= OTHER) {
            self.owners_level = Some(look.level.max(self.owners_level.unwrap_or(look.level) - 2.0));
        }
        // The voice of the eye itself is no crowd.
        if now == Answer::Other && !look.is_beside_voice {
            self.crowd_until = self.clock + CROWD;
            self.others_level = Some(self.others_level.map_or(look.level, |level| level * 0.7 + look.level * 0.3));
        }
        let change = match (was, now) {
            (Answer::Unknown, Answer::Owner) => {
                let is_theirs = |look: &&Looked| look.pieces.first().is_some_and(|first| *first >= self.begins);
                self.doubts = self.looks.iter().filter(is_theirs).any(|look| look.likeness < self.other());
                let from =
                    if self.doubts { self.recent.get(self.beginning(true)).map(|placed| placed.at) } else { None };
                self.owner_from = from.unwrap_or(self.begins);
                Change::Found
            }
            (Answer::Unknown, Answer::Other) => Change::Dropped,
            (Answer::Owner, Answer::Other) => {
                let from = self.beginning(false);
                Change::Lost(self.recent.get(from).map_or(u64::MAX, |placed| placed.at))
            }
            (Answer::Other, Answer::Owner) => {
                let from = self.beginning(true);
                self.owner_from = self.recent.get(from).map_or(self.owner_from, |placed| placed.at);
                Change::Back(self.recent.iter().skip(from).map(|placed| placed.piece.clone()).collect())
            }
            _ => Change::Nothing,
        };
        Some(Seen { change, seconds: look.seconds, level: look.level })
    }

    /// A look that is less like the owner than this is at somebody else.
    fn other(&self) -> f32 {
        (self.likes.0 * SHARE).clamp(OTHER, MOST_LIKE_OTHER)
    }

    /// Louder than this is the owner, when they are clearly louder than the others.
    fn between(&self) -> Option<f32> {
        let (owners, others) = (self.owners_level?, self.others_level?);
        (owners - others >= 5.0).then_some((owners + others) / 2.0)
    }

    /// Where somebody has begun after somebody else, by all the last looks together: the more of a look is the owner, the more it
    /// is like them. On a slow computer that can be long ago. `is_owner`: they are the one who has begun.
    fn beginning(&self, is_owner: bool) -> usize {
        // The other looks may have been hours ago.
        let oldest = self.recent.front().map_or(0, |placed| placed.at);
        let is_recent = |look: &&Looked| look.pieces.first().is_some_and(|first| *first >= oldest);
        let mut looks: Vec<&Looked> = Vec::new();
        for look in self.looks.iter().rev().filter(is_recent).take(6) {
            looks.push(look);
            // This one was before it, wholly.
            if looks.len() > 1 && if is_owner { look.likeness < self.other() } else { look.likeness >= OWNER } {
                break;
            }
        }
        let place = |at: u64| self.recent.iter().position(|placed| placed.at >= at).unwrap_or(self.recent.len());
        let numbers = || looks.iter().flat_map(|look| &look.pieces).copied();
        let (Some(first), Some(last)) = (numbers().min(), numbers().max()) else { return self.recent.len() };
        let (usual, others) = self.likes;
        let fault = |at: u64| -> f32 {
            let of = |look: &&Looked| {
                let is_theirs =
                    |piece: &&u64| if is_owner { **piece >= at } else { (self.owner_from..at).contains(*piece) };
                let share = look.pieces.iter().filter(is_theirs).count() as f32 / look.pieces.len() as f32;
                // Two voices in one look: it goes into the direction of both together.
                let like = share / share.hypot(1.0 - share);
                (others + (usual - others) * like - look.likeness).powi(2)
            };
            looks.iter().map(of).sum()
        };
        let faults: Vec<f32> = (first..=last + 1).map(fault).collect();
        let least = faults.iter().copied().fold(f32::INFINITY, f32::min) + 0.01;
        let is_good = |fault: &f32| *fault <= least;
        let earliest = place(first + faults.iter().position(is_good).unwrap_or(0) as u64);
        let latest = place(first + faults.iter().rposition(is_good).unwrap_or(0) as u64);
        let (earliest, latest) = if is_owner {
            (earliest.saturating_sub(LEAN), latest.saturating_sub(LEAN))
        } else {
            (earliest + LEAN, latest + LEAN)
        };
        // Nobody speaks on over a pause.
        let paused = if is_owner { place(self.begins) } else { 0 };
        let near = earliest.saturating_sub(4).max(paused)..(latest + 5).min(self.recent.len());
        if let Some(limit) = self.between() {
            let is_louder = |i: &usize| self.recent[*i].piece.loudness > limit;
            let owners = if is_owner {
                (near.start.saturating_sub(6).max(paused)..self.recent.len())
                    .find(is_louder)
                    .map(|i| i.saturating_sub(2))
            } else {
                (0..near.end).rev().find(is_louder).map(|i| i + 3)
            };
            if let Some(edge) = owners {
                return edge;
            }
        }
        // Between two people it is mostly quiet for a moment.
        let quiet = |i: &usize| {
            let (before, after) = (earliest.saturating_sub(*i) as f32, i.saturating_sub(latest) as f32);
            let (theirs, others) = if is_owner { (after, before) } else { (before, after) };
            self.recent[*i].piece.loudness + theirs * INTO_THEIRS + others
        };
        near.min_by(|a, b| quiet(a).total_cmp(&quiet(b))).unwrap_or(earliest).max(paused)
    }

    /// The sentence is over. Gives who it was, and its last speech. Whoever goes on talking after the owner stays somebody else
    /// until there is a pause.
    pub fn finish(&mut self) -> Ended {
        let next = Whose::new(self.whose.answer == Answer::Other, self.other());
        let whose = std::mem::replace(&mut self.whose, next);
        (self.speaker, self.unseen, self.doubts) = (self.speaker + 1, 0, false);
        Ended { whose, speech: self.speech.iter().map(|placed| placed.piece.clone()).collect() }
    }

    /// Whether a sentence that is over was the owner's. `is_beside_voice`: its loudness says nothing.
    pub fn is_owners(&mut self, said: &str, ended: &Ended, is_beside_voice: bool) -> bool {
        if !self.is_on() {
            return true;
        }
        let level = ended.level();
        let mut usual: Vec<f32> = self.levels.iter().copied().collect();
        usual.sort_by(f32::total_cmp);
        let is_as_loud = usual.get(usual.len() / 2).is_some_and(|usual| level > usual - 10.0);
        if ended.whose.was_owner && !is_beside_voice {
            push(&mut self.levels, level, REMEMBERED);
        }
        let is_a_stop = ended.whose.answer == Answer::Unknown && ended.whose.best >= FOR_A_STOP && means_stop(said);
        ended.whose.may_be_owner(is_as_loud) || is_a_stop || calls_by_name(said)
    }
}

/// Whose a sentence was that is over, as far as that is known, and its last 1.5 seconds without the pauses.
#[derive(Clone)]
pub struct Ended {
    pub whose: Whose,
    speech: Vec<Piece>,
}

impl Ended {
    pub fn level(&self) -> f32 {
        self.speech.iter().map(|piece| piece.loudness).fold(-100.0, f32::max)
    }

    pub fn seconds(&self) -> f64 {
        self.speech.len() as f64 * Piece::SECONDS
    }

    /// It was too short to be sure whose it is. This has to be looked at once more, all of it.
    pub fn last_look(&self) -> Option<Vec<f32>> {
        let is_open = self.whose.answer == Answer::Unknown && !self.whose.was_owner && self.speech.len() >= 5;
        is_open.then(|| self.speech.iter().flat_map(|piece| &piece.samples).copied().collect())
    }
}

/// How loud speech is, without its quieter parts.
fn loudness_of(pieces: &[&Placed]) -> f32 {
    let mut levels: Vec<f32> = pieces.iter().map(|placed| placed.piece.loudness).collect();
    levels.sort_by(f32::total_cmp);
    levels.get(levels.len() * 4 / 5).copied().unwrap_or(-100.0)
}

fn push<T>(all: &mut VecDeque<T>, one: T, most: usize) {
    all.push_back(one);
    if all.len() > most {
        all.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(looks: &[(f32, f64)]) -> Whose {
        let mut whose = Whose::new(false, OTHER);
        looks.iter().for_each(|(likeness, seconds)| whose.look(*likeness, *seconds));
        whose
    }

    #[test]
    fn one_good_look_is_enough() {
        assert_eq!((after(&[(0.26, 0.6)]).answer, after(&[(0.31, 0.9)]).answer), (Answer::Owner, Answer::Owner));
        assert_eq!(after(&[(0.26, 0.9)]).answer, Answer::Unknown);
    }

    #[test]
    fn somebody_else_is_known_after_two_looks() {
        assert_eq!(after(&[(0.02, 0.6)]).answer, Answer::Unknown);
        assert_eq!(after(&[(0.02, 0.6), (0.05, 0.9)]).answer, Answer::Other);
    }

    /// A door, a cough, or a word at the same time.
    #[test]
    fn the_owner_is_not_given_up_for_one_bad_look() {
        assert_eq!(after(&[(0.6, 0.9), (0.02, 0.9)]).answer, Answer::Owner);
        let gone = after(&[(0.6, 0.9), (0.02, 0.9), (0.01, 0.9)]);
        assert!(
            gone.answer == Answer::Other && gone.was_owner && gone.may_be_owner(false),
            "the sentence is still theirs"
        );
    }

    #[test]
    fn a_word_that_was_too_short_counts_when_it_is_as_loud_as_the_owner() {
        assert!(after(&[(0.15, 0.4)]).may_be_owner(true) && !after(&[(0.15, 0.4)]).may_be_owner(false));
        assert!(!after(&[(0.05, 0.4)]).may_be_owner(true) && after(&[(0.24, 0.4)]).may_be_owner(false));
    }

    /// Speech of so many seconds and this loudness. Every look finds this likeness. Gives how many looks there were.
    fn speak(follower: &mut Follower, seconds: f64, volume: f32, likeness: f32) -> usize {
        let mut looks = 0;
        for _ in 0..(seconds * 20.0).round() as usize {
            follower.hear(&Piece::new(vec![volume; 800]), volume > 0.001, false);
            if follower.next_look(false, false).is_some() {
                looks += 1;
                follower.see(Some(likeness), "");
            }
        }
        looks
    }

    /// Somebody else, then the owner, then somebody else again, all as loud, and nobody pauses for longer than 0.1 seconds. Each
    /// answer comes after so many pieces. Gives with which piece the owner began and with which the other one went on.
    fn found(waits: usize, others: usize, owners: usize) -> (Option<u64>, Option<u64>) {
        let (begin, end) = (others as u64, (others + owners) as u64);
        let mut follower = Follower::new(true);
        let (mut answers, mut from, mut lost) = (VecDeque::new(), None, None);
        for number in 0..end + 60 {
            let is_gap = [begin, begin + 1, end, end + 1].contains(&number);
            let volume = if is_gap { 0.0005 } else { 0.2 };
            follower.hear(&Piece { number, ..Piece::new(vec![volume; 800]) }, !is_gap, false);
            if follower.next_look(false, false).is_some() {
                let look = follower.looking.as_ref().expect("a look");
                let theirs = look.pieces.iter().filter(|at| (begin..end).contains(at)).count() as f32;
                let share = theirs / look.pieces.len() as f32;
                answers.push_back((number + waits as u64, 0.05 + 0.55 * share / share.hypot(1.0 - share)));
            }
            while let Some((_, likeness)) = answers.pop_front_if(|(at, _)| *at <= number) {
                match follower.see(Some(likeness), "").map(|seen| seen.change) {
                    Some(Change::Back(pieces)) => from = pieces.first().map(|piece| piece.number),
                    Some(Change::From(number)) => from = Some(number),
                    Some(Change::Lost(number)) => lost = Some(number),
                    _ => {}
                }
            }
        }
        (from, lost)
    }

    /// On a slow computer a look takes so long that the owner has said half a sentence when it is clear that they speak.
    #[test]
    fn finds_both_ends_of_what_the_owner_says_however_long_a_look_takes() {
        for waits in [0, 4, 8, 14] {
            // Few words before the owner are taken for the beginning of their sentence at first.
            for (others, owners) in [(60, 40), (45, 60), (70, 50), (60, 10), (15, 60)] {
                let (from, lost) = found(waits, others, owners);
                let (begin, end) = (others as u64, (others + owners) as u64);
                let is_right =
                    |found: Option<u64>, right: u64| found.is_some_and(|at| (right..=right + 2).contains(&at));
                assert!(
                    is_right(from, begin) && is_right(lost, end),
                    "{waits} pieces later: {from:?} for {begin}, {lost:?} for {end}"
                );
            }
        }
    }

    /// Who is always found very clearly is not mistaken for others who are a little like them, and who is not, is not given up.
    #[test]
    fn others_who_are_a_little_like_the_owner_are_others() {
        for (usual, answer) in [(0.75, Answer::Other), (0.4, Answer::Owner)] {
            let mut follower = Follower::new(true);
            speak(&mut follower, 20.0, 0.2, usual);
            speak(&mut follower, 6.0, 0.1, 0.21);
            assert_eq!(follower.whose.answer, answer, "usually {usual}");
        }
    }

    /// Its program can run for weeks, and most of that is silence.
    #[test]
    fn what_was_heard_long_ago_does_not_count() {
        let mut follower = Follower::new(true);
        let long_after = 1 << 62;
        let mut lost = None;
        // The owner, silence, one short word of the owner, and somebody else.
        for (from, count, volume, likeness) in [
            (0, 40, 0.2, 0.6),
            (long_after, 100, 0.0, 0.0),
            (long_after + 100, 12, 0.2, 0.27),
            (long_after + 112, 50, 0.2, 0.05),
        ] {
            for number in from..from + count {
                follower.hear(
                    &Piece { number, ..Piece::new(vec![volume; 800]) },
                    volume > 0.0,
                    number == long_after + 100,
                );
                if follower.next_look(false, false).is_some()
                    && let Some(Seen { change: Change::Lost(number), .. }) = follower.see(Some(likeness), "")
                {
                    lost = Some(number - long_after);
                }
            }
        }
        assert!(lost.is_some_and(|lost| (100..140).contains(&lost)), "{lost:?}");
    }

    /// The first look is often too short to be sure of the owner.
    #[test]
    fn an_owner_who_is_alone_loses_nothing() {
        let mut follower = Follower::new(true);
        let (mut looks, mut changes) = (0, Vec::new());
        for number in 0..80 {
            follower.hear(&Piece { number, ..Piece::new(vec![0.2; 800]) }, true, false);
            if follower.next_look(false, false).is_some() {
                looks += 1;
                changes.extend(follower.see(Some(if looks == 1 { 0.1 } else { 0.5 }), "").map(|seen| seen.change));
            }
        }
        let cuts = |change: &&Change| matches!(change, Change::From(_) | Change::Back(_) | Change::Lost(_));
        assert!(looks > 3 && changes.iter().filter(cuts).count() == 0);
        assert!(changes.iter().any(|change| matches!(change, Change::Found)));
    }

    #[test]
    fn hardly_looks_at_one_person_in_a_quiet_room_and_often_in_a_crowd() {
        let mut follower = Follower::new(true);
        // It has heard the owner often enough to know them.
        follower.levels = vec![-14.0; 10].into();
        assert_eq!(speak(&mut follower, 6.0, 0.2, 0.6), 3, "at the beginning, and every two seconds");
        // Somebody at the other end of the room goes on without a pause.
        assert!(speak(&mut follower, 1.0, 0.02, 0.0) >= 2, "it has become quieter");
        assert_eq!(follower.whose.answer, Answer::Other);
        assert!(speak(&mut follower, 3.0, 0.02, 0.0) >= 9);
        assert!(follower.is_in_a_crowd());
    }

    #[test]
    fn looks_more_often_until_it_knows_the_owner() {
        let mut follower = Follower::new(true);
        assert!(speak(&mut follower, 6.0, 0.2, 0.6) >= 9);
    }

    #[test]
    fn without_a_voice_that_it_knows_it_never_looks() {
        let mut follower = Follower::new(false);
        assert_eq!(speak(&mut follower, 3.0, 0.2, 0.0), 0);
        assert!(follower.is_owner());
        let mut follower = Follower::new(true);
        follower.hear_anybody(true);
        assert!(speak(&mut follower, 3.0, 0.2, 0.0) == 0 && follower.is_owner());
        follower.hear_anybody(false);
        assert!(speak(&mut follower, 3.0, 0.2, 0.0) > 0 && !follower.is_owner());
    }
}
