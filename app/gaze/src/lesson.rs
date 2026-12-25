//! Eyeline learns the eyes of one person: they look at dots, close their eyes once, and look at a few more dots.

use crate::Place;
use crate::fit::{Fit, Sample, is_open, middle, opens};
use crate::reading::Reading;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Good,
    /// It works with large buttons and with the choice of several.
    Rough,
    Poor,
}

impl Verdict {
    fn of(error: f64) -> Verdict {
        match error {
            ..=0.09 => Verdict::Good,
            ..=0.17 => Verdict::Rough,
            _ => Verdict::Poor,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    /// They look at this dot. `filled`: 0 to 1, how much of it is known.
    Dot {
        place: Place,
        filled: f64,
    },
    CloseEyes,
    /// `error`: how far beside it is, in heights of the screen.
    Done {
        verdict: Verdict,
        error: f64,
    },
    /// The eyes could not be learnt.
    Failed,
}

/// What they have to know while they look at a dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    /// It cannot see their eyes at the moment, and waits.
    Blind,
    /// They keep the head still and move only their eyes.
    KeepStill,
}

/// The whole screen, the corners first: the eyes find the way from one to the next by themselves.
const DOTS: [Place; 13] = [
    [0.5, 0.5],
    [0.06, 0.08],
    [0.5, 0.08],
    [0.94, 0.08],
    [0.72, 0.29],
    [0.28, 0.29],
    [0.06, 0.5],
    [0.28, 0.71],
    [0.06, 0.92],
    [0.5, 0.92],
    [0.72, 0.71],
    [0.94, 0.92],
    [0.94, 0.5],
];
/// They come after a pause, and tell how well it went.
const CHECKS: [Place; 4] = [[0.78, 0.18], [0.2, 0.4], [0.62, 0.6], [0.36, 0.84]];

/// The eyes need so long to get to a dot, and what they see on the way teaches something wrong.
const ARRIVES: f64 = 0.7;
/// So long when there is something to read under it.
const READS: f64 = 2.5;
const PICTURES: usize = 22;
/// When closed eyes are measured, and when they may open again.
const CLOSES: std::ops::Range<f64> = 1.0..2.2;
/// Who has turned the head by so much has not moved only the eyes, in radians.
const TURNED: f64 = 0.16;

/// They are to open their eyes.
#[derive(Clone, Copy, Debug)]
struct Waits {
    /// How far they are open at least when they are not shut.
    half: f64,
    /// They are open for so long already.
    since: Option<f64>,
}

/// About 40 seconds.
#[derive(Clone, Debug)]
pub struct Lesson {
    aspect: f64,
    page: Page,
    is_blind: bool,
    fit: Option<Fit>,
    step: usize,
    began: Option<f64>,
    last_seen: Option<f64>,
    gathered: Vec<Sample>,
    learnt: Vec<Sample>,
    checked: Vec<Sample>,
    /// How far their eyes were open lately while they looked at dots, also in a blink, as it would be in the middle of the screen.
    opens: VecDeque<f64>,
    /// How far they were open while they should have been closed.
    shut: Vec<f64>,
    waits: Option<Waits>,
    /// When they are told next that they may open their eyes.
    tells: Option<f64>,
    /// How the head was turned at the first dot.
    head: Option<[f64; 2]>,
    keeps_still: bool,
    reminded: usize,
}

impl Lesson {
    /// `aspect`: how many heights the screen is wide.
    pub fn new(aspect: f64) -> Lesson {
        Lesson {
            aspect,
            page: Page::Dot { place: DOTS[0], filled: 0.0 },
            is_blind: false,
            fit: None,
            step: 0,
            began: None,
            last_seen: None,
            gathered: Vec::new(),
            learnt: Vec::new(),
            checked: Vec::new(),
            opens: VecDeque::new(),
            shut: Vec::new(),
            waits: None,
            tells: None,
            head: None,
            keeps_still: true,
            reminded: 0,
        }
    }

    pub fn page(&self) -> Page {
        self.page
    }

    /// It cannot see their eyes at the moment. It waits.
    pub fn hint(&self) -> Option<Hint> {
        match self.is_blind {
            true => Some(Hint::Blind),
            false => self.says_to_keep_still().then_some(Hint::KeepStill),
        }
    }

    pub fn is_blind(&self) -> bool {
        self.is_blind
    }

    /// What was learnt, once it is done.
    pub fn fit(&self) -> Option<&Fit> {
        self.fit.as_ref()
    }

    /// What was seen at the dots, and at those that were only for checking: numbers, for finding out how it could be better.
    pub fn seen(&self) -> (&[Sample], &[Sample]) {
        (&self.learnt, &self.checked)
    }

    pub fn is_over(&self) -> bool {
        matches!(self.page, Page::Done { .. } | Page::Failed)
    }

    /// How much of the whole is done, 0 to 1.
    pub fn progress(&self) -> f64 {
        if self.is_over() { 1.0 } else { self.step as f64 / (DOTS.len() + 1 + CHECKS.len()) as f64 }
    }

    /// They should read under this dot that they keep the head still and move only their eyes: at the first one, and once more when
    /// they have turned it. It waits until they have read it, and then the words go away, or they would look at those.
    pub fn says_to_keep_still(&self) -> bool {
        self.keeps_still && matches!(self.page, Page::Dot { filled: 0.0, .. })
    }

    /// They may open their eyes, and cannot see that: a sound for them. True at once, and then once a second until they do.
    pub fn wants_open_eyes(&mut self, time: f64) -> bool {
        if self.tells.is_none_or(|then| time < then) {
            return false;
        }
        self.tells = self.waits.map(|_| time + 1.0);
        true
    }

    /// `time`: now, in seconds, also when there is no reading.
    pub fn see(&mut self, reading: Option<&Reading>, time: f64) {
        if self.is_over() {
            return;
        }
        let began = *self.began.get_or_insert(time);
        self.is_blind = reading.is_none() && time - self.last_seen.unwrap_or(began) > 0.4;
        if reading.is_some() {
            self.last_seen = Some(time);
        }
        if self.waits.is_some() {
            return self.wait(reading.map(Reading::open), time);
        }
        if self.step == DOTS.len() {
            // Also when it does not find closed eyes: they cannot read that it waits.
            return self.close(reading, time);
        }
        match reading {
            Some(reading) => self.look(reading, time - began),
            // What was seen while they turned away does not count.
            None if self.is_blind => {
                self.began = Some(time);
                self.gathered.clear();
            }
            None => {}
        }
    }

    fn dot(&self) -> Place {
        if self.step < DOTS.len() { DOTS[self.step] } else { CHECKS[self.step - DOTS.len() - 1] }
    }

    fn look(&mut self, reading: &Reading, gone: f64) {
        let place = self.dot();
        self.opens.push_back(reading.open() / opens(place[1]));
        // Ten seconds. Who begins to squint is not waited for much longer.
        if self.opens.len() > 300 {
            self.opens.pop_front();
        }
        let arrives = if self.keeps_still { READS } else { ARRIVES };
        // Closed eyes say nothing about the place, and half closed ones something wrong.
        if gone < arrives || !is_open(reading.open(), self.usually(), place[1]) {
            return;
        }
        self.gathered.push(Sample { dot: place, reading: *reading });
        self.page = Page::Dot { place, filled: self.gathered.len() as f64 / PICTURES as f64 };
        if self.gathered.len() < PICTURES {
            return;
        }
        self.watch_the_head();
        let known = if self.step < DOTS.len() { &mut self.learnt } else { &mut self.checked };
        known.append(&mut self.gathered);
        self.next();
    }

    /// How far their eyes are open while they look at dots.
    fn usually(&self) -> f64 {
        middle(self.opens.iter().copied())
    }

    fn watch_the_head(&mut self) {
        let of = |sign: fn(&Reading) -> f64| middle(self.gathered.iter().map(|sample| sign(&sample.reading)));
        let (yaw, pitch) = (of(|r| r.yaw), of(|r| r.pitch));
        let first = *self.head.get_or_insert([yaw, pitch]);
        self.keeps_still = (yaw - first[0]).hypot(pitch - first[1]) > TURNED && self.reminded < 2;
        self.reminded += usize::from(self.keeps_still);
    }

    fn close(&mut self, reading: Option<&Reading>, time: f64) {
        let gone = time - self.began.unwrap_or(time);
        if let Some(reading) = reading.filter(|_| gone >= CLOSES.start) {
            self.shut.push(reading.open());
        }
        if gone < CLOSES.end {
            return;
        }
        self.tells = Some(time);
        self.fit = Fit::learn(&self.learnt, self.aspect);
        let Some(fit) = &mut self.fit else {
            self.page = Page::Failed;
            return;
        };
        // Who did not close them has taught nothing about it.
        let shut = middle(self.shut.iter().copied());
        fit.closed = (self.shut.len() >= 5 && shut < 0.75 * fit.open).then_some(shut);
        let shut = fit.closed.unwrap_or(0.4 * fit.open);
        self.waits = Some(Waits { half: shut + 0.35 * (fit.open - shut), since: None });
    }

    /// Until their eyes are open. They may have missed the sound, and nobody sees a dot with closed eyes.
    fn wait(&mut self, open: Option<f64>, time: f64) {
        let usually = self.usually();
        let Some(waits) = &mut self.waits else { return };
        let Some(open) = open.filter(|open| *open >= waits.half) else {
            waits.since = None;
            return;
        };
        let gone = time - *waits.since.get_or_insert(time);
        // Some open them less far than before.
        if gone >= 1.0 || (gone >= 0.1 && is_open(open, usually, 0.5)) {
            (self.waits, self.tells) = (None, self.tells.filter(|then| time >= *then));
            self.next();
        }
    }

    fn next(&mut self) {
        self.step += 1;
        self.began = None;
        self.gathered.clear();
        self.page = match self.step {
            step if step == DOTS.len() => Page::CloseEyes,
            step if step > DOTS.len() + CHECKS.len() => self.finish(),
            _ => Page::Dot { place: self.dot(), filled: 0.0 },
        };
    }

    fn finish(&mut self) -> Page {
        let closed = self.fit.as_ref().and_then(|fit| fit.closed);
        self.fit = Fit::learn_and_check(&self.learnt, &self.checked, self.aspect);
        let Some(fit) = &mut self.fit else { return Page::Failed };
        fit.closed = closed;
        Page::Done { verdict: Verdict::of(fit.error), error: fit.error }
    }
}

#[cfg(test)]
mod tests;
