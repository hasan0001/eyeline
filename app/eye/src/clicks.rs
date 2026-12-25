//! Clicking with the eyes. They look at something, which is marked, and close both eyes for half a second. The same as
//! `bar/Sources/Panel/EyeClicks.swift`.
//!
//! A webcam only knows roughly where somebody looks, usually within 2 to 4 cm. So nothing is ever clicked at a place: Eyeline
//! knows what can be clicked in the window, and marks the nearest of it. When several could be meant, or when it would be hard to
//! take back, these are shown large, and a second blink chooses.

use crate::canvas::{Canvas, circle, round};
use crate::look::{Look, Taste, fade, hex};
use crate::pieces::{Spot, Touch};
use crate::place::Rect;
use crate::text::{Font, lay_centred, lay_start};
use eye_core::{Thing, Things};
use eye_gaze::Place;
use eye_gaze::aim::{Aim, Answer, Target};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tiny_skia::Color;

/// From the top left of the main screen, in points.
type Point = [f64; 2];

/// So old may the list be from which the mark is chosen. A click reads it anew. Each reading costs the app in front a little.
const FRESH: Duration = Duration::from_secs(2);
/// An engine that has not answered by then will not answer.
const PATIENCE: Duration = Duration::from_secs(6);
/// A click that comes so long after the blink would surprise them.
const LATE: Duration = Duration::from_secs(3);
/// So long the large ones wait to be chosen.
const STAYS: Duration = Duration::from_secs(12);
/// So sure is it where they looked: after one blink, and after a second one that has chosen.
const ONCE: f64 = 0.1;
const TWICE: f64 = 0.35;

/// What it wants from the rest of the program.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// Find out what can be clicked now. The answer comes with this number.
    Look(u64),
    Press(Thing),
    /// They have looked at `real` when it took them to look at `guess`.
    Learn {
        guess: Place,
        real: Place,
        trust: f64,
    },
    /// "Click this" means that now, or nothing.
    LooksAt(Option<Thing>),
    /// Their eyes are closed for long enough: they may open them.
    Tap,
}

#[derive(Default)]
pub struct EyeClicks {
    /// The main screen, in points, and how far beside it usually is, in heights of it.
    pub screen: (f64, f64),
    pub error: f64,
    aim: Aim,
    things: HashMap<u64, Thing>,
    targets: Vec<Target>,
    looked: Option<Instant>,
    /// The number of the last look, and when it was asked for, until it is answered.
    asked: (u64, Option<Instant>),
    /// They have blinked at this place, and this look shows what is there now.
    clicking: Option<(u64, Place, Instant)>,
    /// Where they look, when nothing can be clicked there.
    eyes: Option<Point>,
    is_armed: bool,
    choice: Option<Choice>,
    /// What the rest of the program believes that they look at.
    told: Option<Thing>,
    wants: Vec<Want>,
}

/// What could be meant, shown so large and so far apart that a webcam can tell which one they look at.
struct Choice {
    offered: Vec<(Target, Thing)>,
    /// Where they looked when they blinked first.
    place: Place,
    frames: Vec<Rect>,
    lit: Option<usize>,
    until: Instant,
}

impl EyeClicks {
    pub fn wants(&mut self) -> Vec<Want> {
        let marked = self.marked().cloned();
        if marked != self.told {
            self.told.clone_from(&marked);
            self.wants.push(Want::LooksAt(marked));
        }
        std::mem::take(&mut self.wants)
    }

    /// What is marked now.
    fn marked(&self) -> Option<&Thing> {
        let target = self.aim.chosen().filter(|_| self.choice.is_none())?;
        self.things.get(&target.id)
    }

    /// How far beside it usually is, in points.
    fn reach(&self) -> f64 {
        (self.error * self.screen.1).max(30.0)
    }

    /// It is not known any more where they look.
    pub fn clear(&mut self) {
        self.aim.forget();
        (self.eyes, self.is_armed, self.choice) = (None, false, None);
    }

    /// Nobody clicks with their eyes any more.
    pub fn end(&mut self) {
        self.clear();
        self.things.clear();
        self.targets.clear();
        (self.looked, self.clicking) = (None, None);
    }

    // Looking.

    pub fn look(&mut self, place: Place, now: Instant) {
        let (point, reach) = (self.point(place), self.reach());
        self.is_armed = false;
        if let Some(choice) = &mut self.choice {
            choice.lit = choice.near(point);
            return;
        }
        let is_waited_for = self.asked.1.is_some_and(|since| now < since + PATIENCE);
        if !is_waited_for && self.looked.is_none_or(|looked| now >= looked + FRESH) {
            self.ask(now);
        }
        self.aim.look(point, &self.targets, reach);
        self.eyes = Some(point);
    }

    /// From the top left of the screen, in points.
    fn point(&self, place: Place) -> Point {
        [place[0] * self.screen.0, place[1] * self.screen.1]
    }

    fn ask(&mut self, now: Instant) -> u64 {
        self.asked = (self.asked.0 + 1, Some(now));
        self.wants.push(Want::Look(self.asked.0));
        self.asked.0
    }

    /// What can be clicked, or None when that cannot be known.
    pub fn saw(&mut self, id: u64, things: Option<Things>, now: Instant) {
        if id == self.asked.0 {
            self.asked.1 = None;
        }
        // The choice speaks of what was there when it came.
        if self.choice.is_some() {
            return;
        }
        self.looked = Some(now);
        (self.targets, self.things) = targets(things, self.screen);
        if let Some((_, place, since)) = self.clicking.take_if(|(look, ..)| *look == id)
            && now < since + LATE
        {
            self.click_now(place, now);
        }
    }

    // Clicking.

    pub fn arm(&mut self) {
        if self.choice.is_some() || self.aim.chosen().is_some() {
            self.is_armed = true;
            self.wants.push(Want::Tap);
        }
    }

    pub fn click(&mut self, place: Place, now: Instant) {
        self.is_armed = false;
        if let Some(choice) = &self.choice {
            let number = choice.near(self.point(place));
            return self.choose(number);
        }
        // Something may have moved since the last look.
        self.clicking = Some((self.ask(now), place, now));
    }

    fn click_now(&mut self, place: Place, now: Instant) {
        match self.aim.click(self.point(place), &self.targets, self.reach()) {
            Answer::Nothing => {}
            Answer::One(target) => {
                let Some(thing) = self.things.get(&target.id).cloned() else { return };
                if thing.is_risky() {
                    return self.offer(&[target], place, now);
                }
                self.learn(place, target, ONCE);
                self.wants.push(Want::Press(thing));
            }
            Answer::Several(some) => self.offer(&some, place, now),
        }
    }

    /// Shows them large.
    fn offer(&mut self, targets: &[Target], place: Place, now: Instant) {
        let known = targets.iter().filter_map(|target| Some((*target, self.things.get(&target.id)?.clone())));
        let offered: Vec<(Target, Thing)> = known.collect();
        if offered.is_empty() {
            return;
        }
        let frames = places(offered.len(), self.screen, self.reach());
        self.clear();
        self.choice = Some(Choice { offered, place, frames, lit: None, until: now + STAYS });
    }

    /// None: they want none of them.
    pub fn choose(&mut self, number: Option<usize>) {
        let Some(choice) = self.choice.take() else { return };
        self.looked = None;
        let Some((target, thing)) = number.and_then(|number| choice.offered.into_iter().nth(number)) else { return };
        // Now it is certain where they looked when they blinked first.
        self.learn(choice.place, target, TWICE);
        self.wants.push(Want::Press(thing));
    }

    /// Who sits a little differently than in the beginning is followed.
    fn learn(&mut self, guess: Place, target: Target, trust: f64) {
        let [left, top, width, height] = target.frame;
        // In a large one nobody knows where they looked.
        if width < 400.0 && height < 200.0 {
            let real = [(left + width / 2.0) / self.screen.0, (top + height / 2.0) / self.screen.1];
            self.wants.push(Want::Learn { guess, real, trust });
        }
    }

    // Time, and what is to be seen.

    pub fn next(&self) -> Option<Instant> {
        self.choice.as_ref().map(|choice| choice.until)
    }

    pub fn wake(&mut self, now: Instant) {
        self.choice.take_if(|choice| now >= choice.until);
    }

    /// The mark and its place on the screen.
    pub fn mark(&self) -> Option<(Mark, Rect)> {
        const DOT: f64 = 18.0;
        if self.choice.is_some() {
            return None;
        }
        let target = self.aim.chosen().map(|target| target.frame);
        let [x, y, width, height] = match (target, self.eyes?) {
            (Some(frame), _) => frame,
            (None, [x, y]) => [x - DOT / 2.0, y - DOT / 2.0, DOT, DOT],
        };
        let mark = Mark { size: (width, height), is_thing: target.is_some(), is_armed: self.is_armed };
        Some((mark, Rect::new(x, y, width, height)))
    }

    /// It lies over the whole screen.
    pub fn large(&self, touch: Touch) -> Option<Large> {
        let choice = self.choice.as_ref()?;
        let labels = choice.offered.iter().map(|(_, thing)| name(thing)).collect();
        Some(Large { size: self.screen, labels, frames: choice.frames.clone(), lit: choice.lit, touch })
    }
}

impl Choice {
    /// None: they look beside all of them.
    fn near(&self, at: Point) -> Option<usize> {
        // Inside of one it is nothing.
        let far = |frame: &Rect| {
            let (x, y) = ((frame.x - at[0]).max(at[0] - frame.right()), (frame.y - at[1]).max(at[1] - frame.bottom()));
            x.max(0.0).hypot(y.max(0.0))
        };
        let all = self.frames.iter().enumerate();
        let (number, best) = all.min_by(|(_, a), (_, b)| far(a).total_cmp(&far(b)))?;
        (far(best) < 0.6 * best.height).then_some(number)
    }
}

/// Where the things are on the screen, in points. The list counts in pixels of the picture that the AI gets.
fn targets(seen: Option<Things>, screen: (f64, f64)) -> (Vec<Target>, HashMap<u64, Thing>) {
    let size = |things: &Things| things.picture.filter(|picture| picture.w > 0.0 && picture.h > 0.0);
    let Some((seen, picture)) = seen.and_then(|seen| size(&seen).map(|picture| (seen, picture))) else {
        return Default::default();
    };
    let (wide, high) = (screen.0 / picture.w, screen.1 / picture.h);
    // What lies on another screen cannot be looked at here.
    let is_here = |thing: &Thing| (0.0..=picture.w).contains(&thing.x) && (0.0..=picture.h).contains(&thing.y);
    let is_usable = |thing: &Thing| thing.enabled && thing.w > 0.0 && thing.h > 0.0 && is_here(thing);
    let frame = |thing: &Thing| {
        [(thing.x - thing.w / 2.0) * wide, (thing.y - thing.h / 2.0) * high, thing.w * wide, thing.h * high]
    };
    let usable: Vec<Thing> = seen.elements.into_iter().filter(is_usable).collect();
    let targets = usable.iter().map(|thing| Target { id: thing.id, frame: frame(thing) }).collect();
    (targets, usable.into_iter().map(|thing| (thing.id, thing)).collect())
}

fn name(thing: &Thing) -> String {
    let label = thing.label.split_whitespace().collect::<Vec<_>>().join(" ");
    if label.is_empty() { format!("A {} without a name", thing.role) } else { label }
}

/// Around the middle of the screen, where the eyes are followed best. Their middles are two misses apart, if there is room.
fn places(count: usize, (wide, high): (f64, f64), reach: f64) -> Vec<Rect> {
    const GAP: f64 = 32.0;
    let columns = match count {
        0..=3 => count.max(1),
        4 => 2,
        _ => 3,
    };
    let rows = count.div_ceil(columns);
    let whole = |count: usize, side: f64| count as f64 * (side + GAP) - GAP;
    let side = |least: f64, room: f64, count: usize| {
        (2.2 * reach).max(least).min((room - GAP * (count - 1) as f64) / count as f64)
    };
    let (width, height) = (side(320.0, wide - 160.0, columns), side(170.0, high - 220.0, rows));
    let place = |number: usize| {
        let row = number / columns;
        let in_row = columns.min(count - row * columns);
        let x = (wide - whole(in_row, width)) / 2.0 + (number % columns) as f64 * (width + GAP);
        Rect::new(x, (high - whole(rows, height)) / 2.0 + row as f64 * (height + GAP), width, height)
    };
    (0..count).map(place).collect()
}

/// Shows what their eyes rest on: a teal line around it, or a faint dot where nothing can be clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    size: (f64, f64),
    is_thing: bool,
    /// Their eyes are closed for long enough, and it is clicked when they open them.
    is_armed: bool,
}

pub const TEAL: u32 = 0x19B5C4;

impl Mark {
    /// The line lies around the thing and not on it.
    pub const MARGIN: f64 = 8.0;

    pub fn size(&self) -> (f64, f64) {
        self.size
    }

    pub fn draw(&self, dots: f64) -> Canvas {
        let (width, height) = (self.size.0 + 2.0 * Mark::MARGIN, self.size.1 + 2.0 * Mark::MARGIN);
        let mut canvas = Canvas::new((width, height), dots);
        let inside = Rect::new(0.0, 0.0, width, height).grown(-Mark::MARGIN / 2.0);
        let line = if self.is_thing { round(inside, 8.0) } else { circle(inside.middle(), inside.width / 2.0) };
        let (strong, ground) = if self.is_thing { (1.0, 0.1) } else { (0.45, 0.15) };
        canvas.fill(&line, fade(hex(TEAL), if self.is_armed { 0.45 } else { ground }));
        // It is to be seen on anything.
        canvas.line(&line, 5.5, fade(Color::BLACK, 0.3 * strong));
        canvas.line(&line, 3.0, fade(hex(TEAL), strong));
        canvas
    }
}

/// How the choice looks. They look at one and blink again, or click it as usual.
#[derive(Clone, Debug, PartialEq)]
pub struct Large {
    pub size: (f64, f64),
    pub labels: Vec<String>,
    pub frames: Vec<Rect>,
    /// The one that they look at.
    pub lit: Option<usize>,
    pub touch: Touch,
}

/// Always dark, and nothing of the page behind shines through a button.
pub fn dark() -> Look {
    Look::new(Taste { dark: true, opaque: true, ..Taste::default() })
}

impl Large {
    pub fn spots(&self) -> Vec<(Rect, Spot)> {
        let all = self.frames.iter().enumerate().map(|(number, frame)| (*frame, Spot::One(number)));
        // A click beside them leaves it.
        all.chain([(Rect::new(0.0, 0.0, self.size.0, self.size.1), Spot::Back)]).collect()
    }

    pub fn draw(&self, dots: f64) -> Canvas {
        const NAME: Font = Font::strong(26.0);
        let look = dark();
        let mut canvas = Canvas::new(self.size, dots);
        canvas.wash(fade(Color::BLACK, 0.72));
        for (number, (label, frame)) in self.labels.iter().zip(&self.frames).enumerate() {
            let is_lit = self.lit == Some(number) || self.touch.over == Some(Spot::One(number));
            canvas.round(*frame, 22.0, if is_lit { look.accent } else { look.surface });
            let (edge, wide) = if is_lit { (hex(0x5FE0EC), 3.0) } else { (look.edge, 1.0) };
            canvas.line(&round(frame.grown(-wide / 2.0), 22.0 - wide / 2.0), wide, edge);
            let room = frame.width - 48.0;
            let words = lay_centred(label, NAME, room);
            // Nobody needs more to know it again.
            let words = if words.lines() > 3 { lay_start(label, NAME, room) } else { words };
            let place = (frame.x + 24.0, frame.middle().1 - words.height / 2.0);
            canvas.words(&words, place, if is_lit { look.on_accent } else { look.ink });
        }
        let says = if self.labels.len() == 1 {
            "Look at it and blink long to click it. Look away and blink long to leave it."
        } else {
            "Which one? Look at it and blink long."
        };
        let top = self.frames.iter().map(|frame| frame.y).fold(f64::MAX, f64::min);
        let words = lay_centred(says, Font::regular(20.0), self.size.0 - 80.0);
        canvas.words(&words, (40.0, (top - 36.0 - words.height).max(8.0)), look.quiet);
        canvas
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::Rect;

    #[test]
    fn the_large_choices_fit_on_every_screen() {
        for screen in [(1920.0, 1080.0), (1280.0, 800.0), (1280.0, 720.0), (1470.0, 956.0), (3440.0, 1440.0)] {
            for count in 1..=6 {
                let all = places(count, screen, 0.12 * screen.1);
                let room = Rect::new(40.0, 60.0, screen.0 - 80.0, screen.1 - 120.0);
                let is_seen = |frame: &Rect| (room.shares(frame) - frame.width * frame.height).abs() < 1e-6;
                assert!(all.len() == count && all.iter().all(is_seen), "{count} on {screen:?}: {all:?}");
                for (at, one) in all.iter().enumerate() {
                    assert!(all[at + 1..].iter().all(|other| other.shares(one) == 0.0), "{count} on {screen:?}");
                }
            }
        }
    }

    /// There are two screens, and an engine that does not say how large its picture is knows no places.
    #[test]
    fn only_what_lies_on_the_main_screen_can_be_looked_at() {
        let thing = |id, x, enabled| Thing { id, x, y: 50.0, w: 20.0, h: 10.0, enabled, ..Thing::default() };
        let elements = vec![thing(1, 50.0, true), thing(2, 150.0, true), thing(3, 60.0, false), thing(4, -20.0, true)];
        let picture = Some(eye_core::Extent { w: 100.0, h: 100.0 });
        let seen = Things { elements: elements.clone(), picture, ..Things::default() };
        let (all, things) = targets(Some(seen), (1000.0, 500.0));
        assert_eq!(all, [Target { id: 1, frame: [400.0, 225.0, 200.0, 50.0] }]);
        assert_eq!(things.len(), 1);
        let (all, _) = targets(Some(Things { elements, ..Things::default() }), (1000.0, 500.0));
        assert!(all.is_empty());
    }
}
