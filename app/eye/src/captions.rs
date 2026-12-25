//! Which words are on the screen: what the AI says, or what the person says. And when they go.

use crate::look;
use crate::state::{Mode, State};
use crate::text::{self, Font};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

pub const FONT: Font = Font::medium(16.0);

/// How long words stay after they have been said.
const REST: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq)]
pub struct Caption {
    pub text: String,
    pub is_person: bool,
}

/// What decides which words are shown, at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
struct Moment {
    mode: Mode,
    heard: String,
    reply: String,
}

#[derive(Clone, Debug)]
pub struct Captions {
    shown: Option<Caption>,
    changes_at: Option<Instant>,
    /// The answer in pieces of at most two lines, and how many of them have been shown.
    cards: Vec<String>,
    next: usize,
    /// What is shown has been said, so that the next piece may take its place at any time.
    is_said: bool,
    last: Moment,
}

impl Default for Captions {
    fn default() -> Captions {
        let last = Moment::default();
        Captions { shown: None, changes_at: None, cards: Vec::new(), next: 0, is_said: true, last }
    }
}

impl Captions {
    pub fn shown(&self) -> Option<&Caption> {
        self.shown.as_ref()
    }

    /// When the next one comes, or this one goes.
    pub fn changes_at(&self) -> Option<Instant> {
        self.changes_at
    }

    pub fn see(&mut self, state: &State, now: Instant) {
        let moment = Moment { mode: state.mode, heard: state.heard.clone(), reply: state.reply.clone() };
        if moment == self.last {
            return;
        }
        let before = std::mem::replace(&mut self.last, moment.clone());
        if moment.reply != before.reply {
            if !moment.reply.starts_with(&before.reply) {
                self.next = 0;
            }
            self.cards = cards(&moment.reply);
        }
        let begins = moment.mode == Mode::Speaking && before.mode != Mode::Speaking;
        let ends = moment.mode != Mode::Speaking && before.mode == Mode::Speaking;

        if ends {
            // The voice has said all that there is, however far this has come. Or it has been interrupted.
            if let (Some(Caption { is_person: false, .. }), Some(end)) = (&self.shown, self.cards.last()) {
                self.show(Caption { text: end.clone(), is_person: false }, now + REST);
                self.is_said = true;
            }
            self.next = self.cards.len();
        }
        if moment.heard != before.heard && !moment.heard.is_empty() {
            self.show(Caption { text: moment.heard, is_person: true }, now + REST);
        } else if self.next < self.cards.len() {
            let has_room = match &self.shown {
                None => true,
                Some(shown) if shown.is_person => begins,
                Some(_) => self.is_said,
            };
            if has_room {
                self.advance(now);
            }
        }
    }

    pub fn wake(&mut self, now: Instant) {
        if self.changes_at.is_none_or(|time| now < time) {
            return;
        }
        self.changes_at = None;
        if self.next < self.cards.len() {
            self.advance(now);
        } else if self.last.mode == Mode::Speaking && self.shown.as_ref().is_some_and(|shown| !shown.is_person) {
            self.is_said = true;
        } else {
            self.shown = None;
        }
    }

    /// The person has stopped the answer.
    pub fn clear(&mut self) {
        (self.shown, self.changes_at, self.next) = (None, None, self.cards.len());
    }

    fn show(&mut self, caption: Caption, until: Instant) {
        (self.shown, self.changes_at) = (Some(caption), Some(until));
    }

    fn advance(&mut self, now: Instant) {
        let card = self.cards[self.next].clone();
        self.next += 1;
        self.is_said = false;
        let rest = if self.last.mode == Mode::Speaking { Duration::ZERO } else { REST };
        let until = now + time(&card) + rest;
        self.show(Caption { text: card, is_person: false }, until);
    }
}

/// About how long the voice needs for it. Rather a little early than late.
pub fn time(text: &str) -> Duration {
    Duration::from_secs_f64(text.chars().count() as f64 / 18.0)
}

/// An answer that is still being written ends with its last whole sentence, as the voice does.
fn cards(answer: &str) -> Vec<String> {
    let is_whole = answer.chars().last().is_none_or(char::is_whitespace);
    let text = answer.replace(['*', '`', '#'], "");
    let mut sentences: Vec<String> = Vec::new();
    for sentence in text.split_sentence_bounds() {
        let sentence = sentence.split_whitespace().collect::<Vec<_>>().join(" ");
        if sentence.is_empty() {
            continue;
        }
        // One word alone is gone before it has been read. It goes with the sentence after it.
        match sentences.last_mut() {
            Some(last) if !last.contains(' ') => *last = format!("{last} {sentence}"),
            _ => sentences.push(sentence),
        }
    }
    if !is_whole {
        sentences.pop();
    }
    sentences.iter().flat_map(|sentence| split(sentence)).collect()
}

/// A long sentence ends a piece where one would take a breath.
fn split(sentence: &str) -> Vec<String> {
    if fits(sentence, look::CAPTION) {
        return vec![sentence.to_string()];
    }
    let words: Vec<&str> = sentence.split(' ').collect();
    let mut most = (1..words.len()).take_while(|&end| fits(&words[..end].join(" "), look::CAPTION)).last().unwrap_or(0);
    if most == 0 {
        // One word of more than two lines, such as an address.
        let middle = sentence.char_indices().nth(sentence.chars().count() / 2).map_or(0, |(at, _)| at);
        if middle == 0 {
            return vec![sentence.to_string()];
        }
        let (start, end) = sentence.split_at(middle);
        return [split(start), split(end)].concat();
    }
    // Not one word alone at the end.
    if words.len() - most == 1 && most > 2 {
        most -= 1;
    }
    let late = most / 2 + 1..=most;
    let breath = (late.clone().rev().find(|&at| words[at - 1].ends_with([',', ';', ':', '–'])))
        .or_else(|| late.rev().find(|&at| words.get(at).is_some_and(|word| is_joint(word))))
        .unwrap_or(most);
    [vec![words[..breath].join(" ")], split(&words[breath..].join(" "))].concat()
}

fn is_joint(word: &str) -> bool {
    const JOINTS: [&str; 19] = [
        "and", "or", "but", "because", "so", "if", "when", "while", "which", "that", "who", "where", "with", "for",
        "from", "to", "in", "on", "at",
    ];
    JOINTS.contains(&word.to_lowercase().as_str())
}

fn fits(text: &str, width: f64) -> bool {
    text::lay(text, FONT, Some(width)).lines() <= 2
}

/// As wide as needed. Of two lines, neither is much longer than the other.
pub fn width(caption: &Caption) -> f64 {
    let even = |width: f64| (width / 2.0).ceil() * 2.0;
    let whole = even(text::lay(&caption.text, FONT, None).width + 1.0);
    if whole <= look::CAPTION || caption.is_person {
        return whole.min(look::CAPTION);
    }
    let (mut short, mut enough) = ((whole / 2.0).round(), look::CAPTION);
    while enough - short > 4.0 {
        let middle = ((short + enough) / 2.0).round();
        if fits(&caption.text, middle) { enough = middle } else { short = middle }
    }
    // An even width keeps the words on whole points when they are centred.
    even(enough)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A conversation in seconds, and the words that are on the screen.
    #[derive(Clone)]
    struct Story {
        start: Instant,
        captions: Captions,
        state: State,
    }

    impl Story {
        fn new() -> Story {
            let state = State { mode: Mode::Listening, ..State::default() };
            Story { start: Instant::now(), captions: Captions::default(), state }
        }

        fn at(&mut self, seconds: f64, change: impl FnOnce(&mut State)) {
            self.wake(seconds);
            change(&mut self.state);
            self.captions.see(&self.state, self.start + Duration::from_secs_f64(seconds));
        }

        fn wake(&mut self, until: f64) {
            let until = self.start + Duration::from_secs_f64(until);
            while let Some(time) = self.captions.changes_at().filter(|&time| time <= until) {
                self.captions.wake(time);
            }
        }

        fn shown(&self, at: f64) -> Option<String> {
            let mut story = self.clone();
            story.wake(at);
            story.captions.shown().map(|caption| caption.text.clone())
        }
    }

    fn says(text: &str) -> Option<String> {
        Some(text.to_string())
    }

    #[test]
    fn what_the_person_says_is_shown_while_they_speak() {
        let mut story = Story::new();
        story.at(0.0, |s| s.heard = "What is".into());
        assert_eq!(story.captions.shown(), Some(&Caption { text: "What is".into(), is_person: true }));
        story.at(1.0, |s| (s.heard, s.mode) = ("What is this?".into(), Mode::Thinking));
        assert_eq!(story.shown(1.0), says("What is this?"));
        assert_eq!(story.shown(2.9), says("What is this?"));
        assert_eq!(story.shown(3.0), None);
    }

    #[test]
    fn the_answer_is_shown_sentence_by_sentence() {
        let mut story = Story::new();
        story.at(0.0, |s| (s.reply, s.mode) = ("This is a map of Ro".into(), Mode::Thinking));
        assert_eq!(story.shown(1.0), None, "half a sentence, which the voice does not say yet");
        story.at(1.0, |s| (s.reply, s.mode) = ("This is a map of Rome. ".into(), Mode::Speaking));
        story.at(1.2, |s| s.reply = "This is a map of Rome. It is from 1870. ".into());
        assert_eq!(story.shown(1.5), says("This is a map of Rome."));
        assert_eq!(story.shown(2.5), says("It is from 1870."));
        // The voice is slower than expected: the words stay.
        assert_eq!(story.shown(20.0), says("It is from 1870."));
    }

    #[test]
    fn the_last_words_go_two_seconds_after_the_voice() {
        let mut story = Story::new();
        let reply = "This is a map of Rome. It is from 1870. ";
        story.at(0.0, |s| (s.reply, s.mode) = (reply.into(), Mode::Speaking));
        // Faster than expected.
        story.at(1.0, |s| s.mode = Mode::Listening);
        assert_eq!(story.shown(1.0), says("It is from 1870."));
        assert_eq!(story.shown(2.9), says("It is from 1870."));
        assert_eq!(story.shown(3.0), None);
    }

    #[test]
    fn the_answer_makes_room_for_the_person() {
        let mut story = Story::new();
        let reply = "This is a map of Rome. It is from 1870. ";
        story.at(0.0, |s| (s.reply, s.mode) = (reply.into(), Mode::Speaking));
        story.at(0.5, |s| (s.heard, s.mode) = ("Stop".into(), Mode::Listening));
        assert_eq!(story.captions.shown(), Some(&Caption { text: "Stop".into(), is_person: true }));
        assert_eq!(story.shown(3.0), None);
    }

    #[test]
    fn an_old_answer_is_not_shown_for_a_new_question() {
        let mut story = Story::new();
        story.at(0.0, |s| (s.reply, s.mode) = ("This is a map of Rome. ".into(), Mode::Speaking));
        story.at(2.0, |s| s.mode = Mode::Listening);
        story.at(9.0, |s| (s.heard, s.mode) = ("And this?".into(), Mode::Thinking));
        assert_eq!(story.shown(9.0), says("And this?"));
        assert_eq!(story.shown(12.0), None);
        story.at(13.0, |s| (s.reply, s.mode) = ("That is a bill. ".into(), Mode::Speaking));
        assert_eq!(story.shown(13.0), says("That is a bill."));
    }

    #[test]
    fn stopping_takes_the_words_away_at_once() {
        let mut story = Story::new();
        let reply = "This is a map of Rome. It is from 1870. ";
        story.at(0.0, |s| (s.reply, s.mode) = (reply.into(), Mode::Speaking));
        story.captions.clear();
        assert_eq!(story.shown(0.0), None);
        story.at(0.1, |s| s.mode = Mode::Listening);
        assert_eq!(story.shown(1.0), None);
    }

    #[test]
    fn no_piece_is_longer_than_two_lines_or_a_single_word() {
        for answer in [
            "I found three flights that fit, and the second one is forty euros cheaper, but it stops for two hours in \
             Vienna and lands late in the evening, so I would take the first one if you want to have dinner there. ",
            "Look at https://example.com/a/very/long/address/that/has/no/spaces/and/goes/on/for/more/than/two/whole/lines/\
             of/the/caption/at/this/size/whatever/one/does. ",
            "No. That is **not** it. Sure. ",
        ] {
            let cards = cards(answer);
            for card in &cards {
                let width = width(&Caption { text: card.clone(), is_person: false });
                assert!(text::lay(card, FONT, Some(width)).lines() <= 2, "{card}");
                assert!(width <= look::CAPTION + 2.0, "{card}");
            }
            let before_the_last = &cards[..cards.len() - 1];
            assert!(before_the_last.iter().all(|card| card.contains(' ') || card.len() > 40), "{cards:?}");
            // Nothing is lost.
            let plain = |text: &str| text.replace([' ', '*'], "");
            assert_eq!(plain(&cards.concat()), plain(answer));
        }
    }
}
