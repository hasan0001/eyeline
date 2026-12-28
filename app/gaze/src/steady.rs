//! Holds the place still while the eyes rest, and tells a blink that is meant from the others.

use crate::Place;
use crate::fit::middle;

/// Holds the place still while the eyes rest, and follows at once when they jump.
///
/// The eyes tremble, the webcam adds its own noise, and now and then an iris is found in the wrong place. So it takes the middle
/// one of the last few places, and then the "1 euro" filter: the slower it moves, the more it is smoothed.
#[derive(Clone, Debug, Default)]
pub struct Steady {
    lately: Vec<(f64, Place)>,
    last: Option<Last>,
}

#[derive(Clone, Copy, Debug)]
struct Last {
    time: f64,
    place: Place,
    speed: [f64; 2],
}

impl Steady {
    /// In turns per second, and how much faster it follows with speed.
    const REST: f64 = 0.7;
    const FOLLOW: f64 = 6.0;
    /// Five pictures of a good webcam. Half of it is how much later it follows.
    const GLANCE: f64 = 0.15;

    pub fn see(&mut self, place: Place, time: f64) -> Place {
        self.lately.retain(|(then, _)| (0.0..Self::GLANCE).contains(&(time - then)));
        self.lately.push((time, place));
        let place = [0, 1].map(|way| middle(self.lately.iter().map(|(_, place)| place[way])));
        let last = match self.last {
            Some(last) if time > last.time && time - last.time < 0.5 => last,
            _ => {
                self.last = Some(Last { time, place, speed: [0.0; 2] });
                return place;
            }
        };
        let gone = time - last.time;
        let share = |turns: f64| 1.0 / (1.0 + 1.0 / (std::f64::consts::TAU * turns * gone));
        let speed =
            [0, 1].map(|way| last.speed[way] + share(1.5) * ((place[way] - last.place[way]) / gone - last.speed[way]));
        let follow = share(Self::REST + Self::FOLLOW * speed[0].hypot(speed[1]));
        let place = [0, 1].map(|way| last.place[way] + follow * (place[way] - last.place[way]));
        self.last = Some(Last { time, place, speed });
        place
    }

    pub fn forget(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// They have been closed for long enough. It counts as soon as they open.
    Armed,
    /// It was meant.
    Click,
}

/// Tells a blink that is meant from the ones that everybody does all the time.
///
/// Those take 0.1 to 0.3 s. Who closes both eyes for about half a second means it, and who closes them for longer rests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blink {
    /// Between open and closed, so that it does not flicker.
    shuts: f64,
    opens: f64,
    since: Option<f64>,
    is_armed: bool,
    is_shut: bool,
}

impl Blink {
    const MEANT: std::ops::RangeInclusive<f64> = 0.4..=1.4;

    /// `closed`: `None` when that was not learnt.
    pub fn new(open: f64, closed: Option<f64>) -> Blink {
        let closed = closed.unwrap_or(open * 0.4).min(open * 0.75);
        // Looking at the bottom of the screen makes the eyes narrower by a third, and that must not click.
        let narrow = (open * 0.68).max((open + closed) / 2.0);
        let (shuts, opens) = (closed + (narrow - closed) * 0.5, closed + (narrow - closed) * 0.65);
        Blink { shuts, opens, since: None, is_armed: false, is_shut: false }
    }

    /// The eyes are shut, or have only just been. What a reading says about the place is wrong then.
    pub fn is_shut(&self) -> bool {
        self.is_shut
    }

    pub fn see(&mut self, open: f64, time: f64) -> Option<News> {
        let Some(since) = self.since else {
            self.is_shut = open < self.shuts;
            self.since = self.is_shut.then_some(time);
            return None;
        };
        let gone = time - since;
        if open > self.opens {
            self.forget();
            return Self::MEANT.contains(&gone).then_some(News::Click);
        }
        if self.is_armed || gone < *Self::MEANT.start() {
            return None;
        }
        self.is_armed = true;
        Some(News::Armed)
    }

    /// The face is gone.
    pub fn forget(&mut self) {
        (self.since, self.is_armed, self.is_shut) = (None, false, false);
    }
}

#[cfg(test)]
mod tests;
