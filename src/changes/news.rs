//! What newly appears in a part of the screen, for a step that presses it at once. macOS sends a picture only when something
//! changes, so one picture has to be enough to see that something is there: after it there may be none for seconds.

use super::{Cell, Changed, Changes, Color, Kept, Ms, NOISE, SEEN, Squares, around, boxed, connected, far, squares};
use crate::hub::lock;
use crate::quiet::{Point, Rect};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A square that differs by more than this from how it was shows something else.
const OTHER: i32 = SEEN * 2;
/// Something that differs less than this may still be fading in, so the next picture is waited for, but no longer than this.
/// A small thing fills no square to its edges, so there all of them count together.
const CLEAR: i32 = 90;
const CLEAR_IN_ALL: i32 = 180;
const LITTLE: usize = 3;
const FADES: Duration = Duration::from_millis(60);
/// So much changes at most when the pointer that rests there turns into a hand: a few hundred points, from black to white.
const HAND: f64 = 300.0 * 255.0;
/// Whether something moves all the time shows only after a moment.
const KNOWN: Ms = 300;
/// How often the one who waits is asked whether it still should.
const CHECKS: Duration = Duration::from_millis(25);
/// How long something that was pressed may take to go, after the next one was pressed.
const GOES: Ms = 600;

/// A place where something has appeared, in points of the desktop. `x` and `y` are the middle of what is seen there.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// When the picture came that shows it.
    pub at: Instant,
    /// The same as a box of squares.
    around: Squares,
}

/// What the hand has pressed. It is not told again until it has gone and come back, or something has appeared elsewhere.
struct Own {
    /// Where it was pressed, as a square, and its box if that is known.
    at: (usize, usize),
    around: Option<Squares>,
    /// Since something else was pressed, only so long.
    until: Option<Ms>,
}

impl Own {
    fn is_at(&self, i: usize, cols: usize) -> bool {
        self.at.1 * cols + self.at.0 == i
    }
}

/// Waits for what newly appears in an area. New is what was not there when this was made, so make it before the step that
/// brings something about. Somebody has to watch meanwhile (`Hub::watch`), else no picture comes.
pub struct News {
    changes: Arc<Changes>,
    area: Rect,
    /// How each square looked before anything appeared there, and how it looked before that was pressed.
    was: Vec<Option<Color>>,
    behind: Vec<Option<Color>>,
    own: Vec<Own>,
    /// Pressed before the first look.
    early: Vec<Point>,
}

/// Something that was not there before.
struct Found {
    place: Place,
    /// How much it differs from what was there, whether that is enough, and how large it is.
    differs: i32,
    is_clear: bool,
    size: usize,
}

impl Changes {
    pub fn news(self: &Arc<Self>, area: Rect) -> News {
        let was = lock(&self.kept).looks_now();
        News { changes: self.clone(), area, behind: was.clone(), was, own: Vec::new(), early: Vec::new() }
    }
}

impl News {
    /// The next thing that appears, the largest if there are several, or nothing until then. `goes_on` is asked again and again
    /// and ends this with an error.
    pub fn next<E>(&mut self, until: Instant, mut goes_on: impl FnMut() -> Result<(), E>) -> Result<Option<Place>, E> {
        let changes = self.changes.clone();
        let (mut kept, mut seen) = (lock(&changes.kept), 0);
        // Since when it is there without being clear, and how it looked then.
        let mut faint: Option<(Instant, i32, usize)> = None;
        let mut asked = Instant::now();
        loop {
            let now = Instant::now();
            let is_late = faint.is_some_and(|(since, ..)| now >= since + FADES);
            let time = kept.time(now).max(kept.last());
            if time >= KNOWN && (kept.count != seen || is_late) {
                seen = kept.count;
                let found = self.find(&kept, time);
                match (&found, faint) {
                    (Some(one), _) if one.is_clear => return Ok(Some(one.place)),
                    // It has not become any clearer, so it always looks like this.
                    (Some(one), Some((_, differs, size))) if one.differs <= differs + NOISE && one.size <= size => {
                        return Ok(Some(one.place));
                    }
                    (Some(one), None) => faint = Some((now, one.differs, one.size)),
                    (Some(one), Some((since, ..))) => faint = Some((since, one.differs, one.size)),
                    (None, _) => faint = None,
                }
            }
            if now >= until {
                return Ok(None);
            }
            if asked.elapsed() >= CHECKS {
                drop(kept);
                goes_on()?;
                asked = Instant::now();
                kept = lock(&changes.kept);
                continue;
            }
            let next = faint.map_or(until, |(since, ..)| until.min(since + FADES));
            let wait = next.saturating_duration_since(now).min(CHECKS);
            kept = changes.looked.wait_timeout(kept, wait).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// This one is pressed now, or is to be left alone.
    pub fn pressed(&mut self, place: &Place) {
        self.takes((place.x, place.y), Some(place.around));
    }

    /// The hand has pressed here without having been told of a place.
    pub fn pressed_at(&mut self, at: Point) {
        self.takes(at, None);
    }

    fn takes(&mut self, at: Point, around: Option<Squares>) {
        let changes = self.changes.clone();
        let kept = lock(&changes.kept);
        if kept.count == 0 {
            return self.early.push(at);
        }
        self.follow(&kept);
        let now = kept.time(Instant::now());
        self.own.iter_mut().for_each(|own| {
            own.until.get_or_insert(now + GOES);
        });
        if let Some(((left, top), (right, bottom))) = around {
            let (cols, rows) = kept.grid;
            // The screen may have become smaller since then.
            let (right, bottom) = (right.min(cols), bottom.min(rows));
            for i in (top..bottom).flat_map(|row| (left..right).map(move |col| row * cols + col)) {
                let Cell { is_known, last, .. } = kept.cells[i];
                if is_known && self.was[i].is_none_or(|was| far(last, was) > OTHER) {
                    self.behind[i] = self.was[i].replace(last);
                }
            }
        }
        self.own.push(Own { at: kept.square_of(at), around, until: None });
    }

    /// Begin anew at the first look, and when the screen has another size.
    fn follow(&mut self, kept: &Kept) {
        if self.was.len() != kept.cells.len() {
            self.was = kept.looks_now();
            self.behind = self.was.clone();
            let early = std::mem::take(&mut self.early);
            let own = |at: &Point| Own { at: kept.square_of(*at), around: None, until: None };
            self.own = early.iter().map(own).collect();
        }
    }

    /// What is there now and was not before.
    fn find(&mut self, kept: &Kept, now: Ms) -> Option<Found> {
        self.follow(kept);
        let (cols, _) = kept.grid;
        self.own.retain(|own| own.until.is_none_or(|until| now < until));
        let ((left, top), (right, bottom)) = squares(&self.area, (kept.size, kept.screen), kept.side, kept.grid);
        let mut others = vec![false; kept.cells.len()];
        for i in (top..bottom).flat_map(|row| (left..right).map(move |col| row * cols + col)) {
            let cell = &kept.cells[i];
            if !cell.is_known || kept.hidden[i] {
                continue;
            }
            let was = *self.was[i].get_or_insert(cell.last);
            if far(cell.last, was) <= OTHER || kept.is_restless(i, kept.last()) {
                continue;
            }
            // What was pressed there has gone.
            if self.behind[i].is_some_and(|behind| far(cell.last, behind) <= OTHER) {
                self.was[i] = Some(cell.last);
                self.own.retain(|own| !own.is_at(i, cols));
                continue;
            }
            others[i] = true;
        }
        let mut best: Option<Found> = None;
        for first in 0..others.len() {
            let piece = connected(&mut others, first, kept.grid);
            if piece.is_empty() {
                continue;
            }
            for found in self.new_of(kept, piece) {
                if best.as_ref().is_none_or(|best| best.size < found.size) {
                    best = Some(found);
                }
            }
        }
        best
    }

    /// What of these squares, which lie side by side, shows something new. What looks like the ground around it now is where
    /// something has gone.
    fn new_of(&mut self, kept: &Kept, piece: Vec<usize>) -> Vec<Found> {
        let cols = kept.grid.0;
        let ground = self.ground(kept, &piece);
        let (gone, new): (Vec<usize>, Vec<usize>) = match ground {
            Some(ground) => piece.into_iter().partition(|&i| far(kept.cells[i].last, ground) <= OTHER),
            None => (Vec::new(), piece),
        };
        for &i in &gone {
            self.was[i] = Some(kept.cells[i].last);
            self.own.retain(|own| !own.is_at(i, cols));
        }
        let new = self.changed(kept, new);
        let of = kept.apart(&new);
        let part =
            |which: usize| new.iter().zip(&of).filter(move |(_, of)| **of == which).map(|(one, _)| one.cell).collect();
        let parts = 0..=of.iter().copied().max().unwrap_or_default();
        parts.filter_map(|which| self.one_of(kept, part(which), ground)).collect()
    }

    /// How much these squares differ from what was there.
    fn changed(&self, kept: &Kept, squares: Vec<usize>) -> Vec<Changed> {
        let changed = |cell: usize| {
            let is = kept.cells[cell].last;
            Changed { cell, much: self.was[cell].map_or(0, |was| far(is, was)), is }
        };
        squares.into_iter().map(changed).collect()
    }

    /// The same for the squares of one thing: what is new there, unless the hand has pressed it.
    fn one_of(&mut self, kept: &Kept, mut new: Vec<usize>, ground: Option<Color>) -> Option<Found> {
        let cols = kept.grid.0;
        let holds = |((left, top), (right, bottom)): Squares, i: &usize| {
            let (col, row) = (i % cols, i / cols);
            // It may shine or lift a little when it is pressed.
            col + 1 >= left && col <= right && row + 1 >= top && row <= bottom
        };
        for own in &mut self.own {
            let is_there = |i: &usize| (i % cols).abs_diff(own.at.0) <= 1 && (i / cols).abs_diff(own.at.1) <= 1;
            match own.around {
                Some(around) if new.iter().all(|i| holds(around, i)) => {
                    if ground.is_none() {
                        new.iter().for_each(|&i| self.was[i] = Some(kept.cells[i].last));
                    }
                    return None;
                }
                Some(around) if ground.is_none() => new.retain(|i| !holds(around, i)),
                None if new.iter().any(is_there) => {
                    // Nobody has said how large it is. This shows it.
                    own.around = Some(boxed(&new, cols));
                    for &i in &new {
                        let last = kept.cells[i].last;
                        match (ground, self.was[i]) {
                            (None, _) => self.was[i] = Some(last),
                            // There was nothing before, so it has come and not only lit up. It has gone when that is seen again.
                            (Some(ground), Some(was)) if far(was, ground) <= OTHER => {
                                self.behind[i] = self.was[i].replace(last);
                            }
                            _ => {}
                        }
                    }
                    return None;
                }
                _ => {}
            }
        }
        let new = self.changed(kept, new);
        let differs = new.iter().map(|one| one.much).max()?;
        if new.len() < 2 && differs < CLEAR {
            return None;
        }
        let (x, y) = kept.middle(&new);
        let around = boxed(&new.iter().map(|one| one.cell).collect::<Vec<_>>(), cols);
        let is_little = around.1.0 - around.0.0 <= LITTLE && around.1.1 - around.0.1 <= LITTLE;
        let in_all: i32 = new.iter().map(|one| one.much).sum();
        let is_clear = differs >= CLEAR || is_little && in_all >= CLEAR_IN_ALL;
        let square = kept.on_desktop(((0, 0), (1, 1)));
        if kept.is_at_pointer(around) && f64::from(in_all) * square.w * square.h <= HAND {
            return None;
        }
        let whole = kept.on_desktop(around);
        let place = Place { x, y, w: whole.w, h: whole.h, at: kept.last_look(), around };
        Some(Found { place, differs, is_clear, size: new.len() })
    }

    /// The colour all around these squares, if it is one.
    fn ground(&self, kept: &Kept, piece: &[usize]) -> Option<Color> {
        let mut ring = vec![None; kept.cells.len()];
        piece.iter().for_each(|&i| ring[i] = Some(false));
        for &i in piece {
            if around(i, 1, kept.grid).any(|near| ring[near] != Some(false)) {
                around(i, 2, kept.grid).for_each(|near| {
                    ring[near].get_or_insert(true);
                });
            }
        }
        let is_calm = |i: &usize| {
            let (cell, was) = (&kept.cells[*i], self.was[*i]);
            cell.is_known && was.is_none_or(|was| far(cell.last, was) <= OTHER)
        };
        let ring = (0..ring.len()).filter(|&i| ring[i] == Some(true));
        let colors: Vec<Color> = ring.filter(is_calm).map(|i| kept.cells[i].last).collect();
        let middle = |k: usize| {
            let mut all: Vec<u8> = colors.iter().map(|color| color[k]).collect();
            all.sort_unstable();
            all.get(all.len() / 2).copied()
        };
        let ground = [middle(0)?, middle(1)?, middle(2)?];
        let alike = colors.iter().filter(|color| far(**color, ground) <= OTHER).count();
        (colors.len() >= 4 && alike * 4 >= colors.len() * 3).then_some(ground)
    }
}

impl Kept {
    fn looks_now(&self) -> Vec<Option<Color>> {
        self.cells.iter().map(|cell| cell.is_known.then_some(cell.last)).collect()
    }

    /// When the last look was.
    fn last(&self) -> Ms {
        self.looks.back().copied().unwrap_or_default()
    }

    fn last_look(&self) -> Instant {
        let since = Duration::from_millis(u64::from(self.last()).saturating_sub(1));
        self.began.map_or_else(Instant::now, |began| began + since)
    }

    fn square_of(&self, at: Point) -> (usize, usize) {
        let (x, y) = self.square(at);
        (x.max(0.0) as usize, y.max(0.0) as usize)
    }
}
