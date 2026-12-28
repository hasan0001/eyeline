//! The same in words, short, because an AI pays for each of them.

use super::{Changed, Changes, Color, Kept, Ms, SEEN, SLOT, Squares, Turn, WORDS, around, boxed, far};
use crate::hub::{ScreenGeom, lock};
use crate::quiet::{Point, Rect};
use serde::Serialize;
use std::time::Instant;

/// Two squares belong to one place if they changed within so long of each other, or from one look to the next.
const TOGETHER: Ms = 90;
/// The edges of a place that fades reach the colour that counts a little later than its middle.
const EDGES: Ms = 200;
/// The most changes that are told.
const MOST: usize = 30;
/// A pause in what moves all the time, in tenths of a second, and for how long it has to move to be known: when it did so
/// from the beginning to the end, when it began later, and when it has ended.
const PAUSES: u32 = 2;
const KNOWN: u32 = 7;
const LATER: u32 = 12;
const FILM: u32 = 25;
/// A clock moves again after so many tenths of a second at least and at most, and four times make one.
const TICKS: std::ops::RangeInclusive<u32> = 5..=35;
/// A place that flashes so often, always for as long and after the same time, is told in one line.
const OFTEN: usize = 5;
const EVEN: Ms = 150;
/// What the hand did shows so soon after it, and one that it did a moment before.
const ANSWERS: Ms = 300;
const EARLY: Ms = 60;
/// What has stayed for so long stays.
const STAYS: Ms = 1000;
/// A place of more than such a part of the screen is told with its size, and so is one that fills less than three quarters of its
/// box, because then nobody can say what lies in it.
const LARGE: usize = 30;

/// The picture in which an AI gives places: the part of the desktop that it shows, and how large it is.
pub struct Picture {
    pub of: ScreenGeom,
    pub size: (u32, u32),
}

/// One place that has changed as a whole. Times are seconds, and places pixels of that picture, the middle first.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub at: f64,
    /// How long it looked so before it looked again as before.
    #[serde(skip_serializing_if = "Option::is_none", rename = "for")]
    pub lasts: Option<f64>,
    pub place: String,
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
    pub from: String,
    pub to: String,
    /// The hand of the AI has just done something there.
    pub yours: bool,
}

#[derive(Debug, Serialize)]
pub struct Told {
    pub says: String,
    pub looks: usize,
    pub list: Vec<Change>,
}

/// Squares that turned together.
#[derive(Clone, Debug)]
struct Piece {
    at: Ms,
    was: Color,
    is: Color,
    around: Squares,
    /// So many squares, and their middle on the desktop. Those at the edge hold only a part of it and count for less.
    size: usize,
    middle: Point,
}

/// What became of it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    /// It looked again as before, at this time.
    Back(Ms),
    /// It turned into something else after that.
    Next,
    /// It still looks like this.
    Stays,
}

impl Piece {
    /// The same place, which may look a little larger the next time. A large one around it is another.
    fn is_at(&self, other: &Piece) -> bool {
        let along = |a: (usize, usize), b: (usize, usize)| {
            let (wide, other) = (a.1 - a.0, b.1 - b.0);
            let is_alike = wide.abs_diff(other) <= 2.max(wide.min(other) / 2);
            is_alike && (a.0 + a.1).abs_diff(b.0 + b.1) <= wide.min(other).max(2)
        };
        let ((left, top), (right, bottom)) = self.around;
        let ((x, y), (r, b)) = other.around;
        along((left, right), (x, r)) && along((top, bottom), (y, b))
    }

    fn holds(&self, other: &Piece) -> bool {
        let ((left, top), (right, bottom)) = self.around;
        let ((x, y), (r, b)) = other.around;
        left <= x + 1 && top <= y + 1 && r <= right + 1 && b <= bottom + 1
    }

    fn fills_its_box(&self) -> bool {
        let ((left, top), (right, bottom)) = self.around;
        self.size * 4 >= (right - left) * (bottom - top) * 3
    }

    /// Whether it turns the way back that the other one has come.
    fn undoes(&self, other: &Piece) -> bool {
        let is_near = |a: Color, b: Color| far(a, b) <= (2 * SEEN).max(far(other.was, other.is) / 2);
        is_near(self.is, other.was) && is_near(self.was, other.is)
    }
}

impl Changes {
    /// What has changed since `then`. `own` is what the hand has pressed meanwhile, when and at which point of the desktop.
    /// `is_there` says whether such a point can be seen in the window that the picture shows; what changed elsewhere is only
    /// counted.
    pub fn told(
        &self,
        then: Instant,
        now: Instant,
        picture: &Picture,
        own: &[(Instant, Point)],
        is_there: impl Fn(Point) -> bool,
    ) -> Told {
        let kept = lock(&self.kept);
        let own: Vec<(Ms, Point)> = own.iter().map(|(when, at)| (kept.time(*when), *at)).collect();
        let (then, now) = (kept.time(then), kept.time(now));
        let (all, has_film) = kept.pieces(then, now);
        let yours = kept.yours(&all, &own);
        let boxes: Vec<Rect> = all.iter().map(|piece| kept.on_desktop(piece.around)).collect();
        let (looks, squares) = (kept.looks.iter().filter(|look| **look >= then).count(), kept.cells.len());
        // Who lies on top at a place is not asked while a new picture waits.
        drop(kept);

        let shows = Rect {
            x: picture.of.x.into(),
            y: picture.of.y.into(),
            w: picture.of.width.into(),
            h: picture.of.height.into(),
        };
        let ends = ends(&all);
        // A place is named after the first box that it was seen in.
        let mut letters: Vec<(usize, bool)> = Vec::new();
        let mut told = Vec::new();
        for (i, end) in ends {
            if all[i].at + EARLY < then {
                continue;
            }
            // What changes at the same moment is beside it, however near.
            let known = letters.iter().position(|&(first, _)| all[first].at != all[i].at && all[first].is_at(&all[i]));
            let which = known.unwrap_or_else(|| {
                letters.push((i, shows.has(all[i].middle) && is_there(all[i].middle)));
                letters.len() - 1
            });
            told.push((i, end, which));
        }
        let changed = told.len();
        told.retain(|(.., which)| letters[*which].1);
        let here = told.len();
        let mut sizes: Vec<usize> = told.iter().map(|(i, ..)| all[*i].size).collect();
        sizes.sort_unstable_by(|a, b| b.cmp(a));
        let least = sizes.get(MOST - 1).copied().unwrap_or_default();
        told.retain(|(i, ..)| all[*i].size >= least);
        told.truncate(MOST);

        let scale = (f64::from(picture.size.0) / shows.w.max(1.0), f64::from(picture.size.1) / shows.h.max(1.0));
        let (mut named, mut list, mut lines) = (Vec::new(), Vec::new(), String::new());
        for (i, end, which) in &told {
            let (piece, first, around) = (&all[*i], &all[letters[*which].0], &boxes[letters[*which].0]);
            let before = named.iter().position(|one| one == which);
            if before.is_none() {
                named.push(*which);
            }
            let (was, is) = (name(piece.was), name(piece.is));
            let is = if was == is { shade(piece.was, piece.is).to_string() } else { is };
            let long = |until: Ms| tenths(until.saturating_sub(piece.at)).max(0.1);
            let change = Change {
                at: tenths(piece.at.saturating_sub(then)),
                lasts: if let End::Back(until) = end { Some(long(*until)) } else { None },
                place: letter(before.unwrap_or(named.len() - 1)),
                x: ((first.middle.0 - shows.x) * scale.0).round() as i64,
                y: ((first.middle.1 - shows.y) * scale.1).round() as i64,
                w: (around.w * scale.0).round() as i64,
                h: (around.h * scale.1).round() as i64,
                from: was,
                to: is,
                yours: yours.contains(i),
            };
            let mut place = change.place.clone();
            if before.is_none() {
                place += &format!(" at {}, {}", change.x, change.y);
                if first.size * LARGE > squares || !first.fills_its_box() {
                    place += &format!(" ({}x{})", change.w, change.h);
                }
            }
            let Change { at, from, to, .. } = &change;
            let even = evenly(&all, told.iter().filter(|one| one.2 == *which))
                .filter(|(flashes, _)| !flashes.iter().any(|i| yours.contains(i)));
            lines += &match (end, even) {
                // Its first flash tells of all of them.
                (End::Back(_), Some((flashes, _))) if flashes[0] != *i => String::new(),
                (End::Back(until), even) => {
                    let times =
                        even.map(|(flashes, every)| format!(", {} times, every {:.1} s", flashes.len(), tenths(every)));
                    format!("\n{at:.1} s: {place} turned {to} for {:.1} s{}", long(*until), times.unwrap_or_default())
                }
                (End::Next, _) => format!("\n{at:.1} s: {place} changed from {from} to {to}"),
                (End::Stays, _) if now.saturating_sub(piece.at) < STAYS => {
                    format!("\n{at:.1} s: {place} changed from {from} to {to} at the end")
                }
                (End::Stays, _) => format!("\n{at:.1} s: {place} changed from {from} to {to} and stays so"),
            };
            if change.yours {
                lines += " (your step)";
            }
            list.push(change);
        }
        let mut left_out = Vec::new();
        if here > told.len() {
            left_out.push(format!("{} smaller changes", here - told.len()));
        }
        if changed > here {
            left_out.push(format!("{} outside this window", changed - here));
        }
        if has_film {
            left_out.push("what moves all the time".into());
        }
        let nothing = match (list.is_empty(), left_out.is_empty()) {
            (false, _) => "",
            (true, true) => " Nothing changed.",
            (true, false) => " Nothing else changed.",
        };
        let left_out =
            if left_out.is_empty() { String::new() } else { format!("\nLeft out: {}.", left_out.join(", ")) };
        let says = format!("Watched for {:.1} s.{nothing}{lines}{left_out}", tenths(now.saturating_sub(then)));
        Told { says, looks, list }
    }
}

fn tenths(time: Ms) -> f64 {
    (f64::from(time) / 100.0).round() / 10.0
}

fn letter(i: usize) -> String {
    let one = char::from(b'A' + (i % 26) as u8);
    if i < 26 { one.to_string() } else { format!("{one}{}", i / 26) }
}

/// What a person calls it.
pub fn name([r, g, b]: Color) -> String {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let light = (high + low) / 2;
    if high - low < 28 {
        let grey = if light > 225 { "white" } else { "grey" };
        return if light < 40 { "black" } else { grey }.into();
    }
    let turn = f64::from(high - low);
    let hue = if high == r {
        (f64::from(g - b) / turn).rem_euclid(6.0)
    } else if high == g {
        f64::from(b - r) / turn + 2.0
    } else {
        f64::from(r - g) / turn + 4.0
    } * 60.0;
    let hue = match hue as i32 {
        0..=15 | 345..=360 => "red",
        16..=44 => "orange",
        45..=69 => "yellow",
        70..=165 => "green",
        166..=195 => "turquoise",
        196..=255 => "blue",
        256..=290 => "purple",
        _ => "pink",
    };
    let how = if light > 190 { "light " } else { "" };
    format!("{}{hue}", if light < 70 { "dark " } else { how })
}

fn shade(was: Color, is: Color) -> &'static str {
    let sum = |c: Color| c.iter().map(|one| i32::from(*one)).sum::<i32>();
    if sum(is) > sum(was) { "lighter" } else { "darker" }
}

impl Kept {
    /// The places that have changed since then, in the order in which they began, and whether something was left out because
    /// it moves all the time.
    fn pieces(&self, then: Ms, now: Ms) -> (Vec<Piece>, bool) {
        let mut all: Vec<Turn> = self.turns.iter().copied().collect();
        for (i, cell) in self.cells.iter().enumerate() {
            cell.open(now, |was, is, at| all.push(Turn { cell: i as u16, was, is, at }));
        }
        all.sort_by_key(|one| (one.cell, one.at));
        // What fades through a colour in which it was at rest before has turned only once.
        all.dedup_by(|next, one| {
            let goes_on = next.cell == one.cell
                && next.at - one.at <= EDGES
                && is_one_way((one.was, one.is), (next.was, next.is));
            if goes_on {
                one.is = next.is;
            }
            goes_on
        });
        all.retain(|one| far(one.was, one.is) > SEEN);
        let moves = self.moves_always(then, now, &all);
        all.retain(|one| !moves[usize::from(one.cell)]);
        all.sort_by_key(|one| one.at);
        (whole(self.grouped(&all)), moves.contains(&true))
    }

    /// Squares side by side that turned at the same time are one place.
    fn grouped(&self, all: &[Turn]) -> Vec<Piece> {
        let is_near = |a: Ms, b: Ms| a.abs_diff(b) <= TOGETHER || self.looks_between(a, b) <= 1;
        let mut of: Vec<Vec<usize>> = vec![Vec::new(); self.cells.len()];
        all.iter().enumerate().for_each(|(i, one)| of[usize::from(one.cell)].push(i));
        let (mut taken, mut found) = (vec![false; all.len()], Vec::new());
        for first in 0..all.len() {
            if std::mem::replace(&mut taken[first], true) {
                continue;
            }
            let (mut open, mut piece) = (vec![first], vec![first]);
            while let Some(i) = open.pop() {
                for near in around(usize::from(all[i].cell), 1, self.grid) {
                    for &next in &of[near] {
                        let (a, b) = (&all[first], &all[next]);
                        let is_one = is_near(a.at, b.at) && is_one_way((a.was, a.is), (b.was, b.is));
                        if is_one && !std::mem::replace(&mut taken[next], true) {
                            open.push(next);
                            piece.push(next);
                        }
                    }
                }
            }
            let changed = |i: &usize| {
                let Turn { cell, was, is, .. } = all[*i];
                Changed { cell: cell.into(), much: far(was, is), is }
            };
            let squares: Vec<_> = piece.iter().map(changed).collect();
            let of = self.apart(&squares);
            for which in 0..=of.iter().copied().max().unwrap_or_default() {
                let part = || (0..piece.len()).filter(|&k| of[k] == which);
                // The square that changed most shows its colour best: those at the edge hold a part of something else.
                let Some(best) = part().max_by_key(|&k| squares[k].much).map(|k| &all[piece[k]]) else { continue };
                let squares: Vec<_> = part().map(|k| squares[k]).collect();
                found.push(Piece {
                    at: part().map(|k| all[piece[k]].at).min().unwrap_or(best.at),
                    was: best.was,
                    is: best.is,
                    around: boxed(&squares.iter().map(|one| one.cell).collect::<Vec<_>>(), self.grid.0),
                    size: squares.len(),
                    middle: self.middle(&squares),
                });
            }
        }
        found.sort_by_key(|one| one.at);
        found
    }

    /// The squares where something moves all the time: a film, a wheel that turns, a clock. No flash goes on for so long. The
    /// turns are given square by square.
    fn moves_always(&self, then: Ms, now: Ms, all: &[Turn]) -> Vec<bool> {
        // What was there before counts too.
        let last = now / SLOT;
        let first = (then.saturating_sub(1000) / SLOT).max(last.saturating_sub(WORDS * 64 - 1));
        let time = last - first;
        let squares = self.cells.len();
        // In which of these tenths of a second any of them has moved.
        let slots = |of: &mut dyn Iterator<Item = usize>| {
            let mut words = [0u64; WORDS as usize];
            of.for_each(|i| {
                words.iter_mut().enumerate().for_each(|(k, word)| *word |= self.moved[k * squares + i]);
            });
            let has = |slot: &u32| words[(slot / 64 % WORDS) as usize] >> (slot % 64) & 1 == 1;
            (first..=last).filter(has).map(|slot| slot - first).collect::<Vec<u32>>()
        };
        let goes_on = |slots: &[u32]| {
            slots.chunk_by(|a, b| b - a <= PAUSES).any(|run| {
                let (from, to) = (run[0], run[run.len() - 1]);
                let is_over = to + PAUSES < time;
                let long = if from > PAUSES { LATER } else { KNOWN };
                to - from >= if is_over { FILM } else { long }
            })
        };
        let own: Vec<usize> = (0..squares).map(|i| slots(&mut std::iter::once(i)).len()).collect();
        // A clock and a film show something else each time. What flashes always turns as a whole, and between the same two colours.
        // Before the third turn nobody can say.
        let mut returns = vec![None; squares];
        for turns in all.chunk_by(|a, b| a.cell == b.cell).filter(|turns| turns.len() > 2) {
            let is_back = |a: &Turn, b: &Turn| far(a.was, b.is).max(far(a.is, b.was)) <= SEEN.max(far(a.was, a.is) / 5);
            returns[usize::from(turns[0].cell)] = Some(turns.windows(2).all(|two| is_back(&two[0], &two[1])));
        }
        let only_flashes = |i: usize| {
            let near: Vec<bool> = around(i, 3, self.grid).filter_map(|near| returns[near]).collect();
            returns[i] == Some(true)
                && near.iter().filter(|returns| **returns).count() * 5 >= near.len() * 4
                && own[i] * 5 >= slots(&mut around(i, 3, self.grid)).len() * 4
        };
        let flashing: Vec<bool> = (0..squares).map(only_flashes).collect();
        // Its edges belong to it.
        let flashes = |i: usize| around(i, 1, self.grid).any(|near| flashing[near]);
        // Beside a film lies something else, which moves far less than it.
        let is_film = |i: usize| {
            let moves_most = || {
                let near = slots(&mut around(i, 1, self.grid));
                own[i] * 5 >= near.len() * 2 && goes_on(&near)
            };
            self.cells[i].is_film || own[i] >= 3 && moves_most() && !flashes(i)
        };
        let films: Vec<bool> = (0..squares).map(is_film).collect();
        // A wheel is at each of its squares only now and then, and so is what moves in a dark film.
        let is_part = |i: usize| {
            let is_among = || around(i, 2, self.grid).filter(|&near| films[near]).count() >= 13;
            let is_wheel_or_clock = || {
                let near = slots(&mut around(i, 3, self.grid).filter(|&near| !films[near]));
                goes_on(&near) || own[i] * 4 >= near.len() && ticks(&near, time)
            };
            films[i] || own[i] > 0 && (is_among() || is_wheel_or_clock() && !flashes(i))
        };
        (0..squares).map(is_part).collect()
    }

    /// Which of these the hand of the AI has made: the first one at its place right after each of its steps. A change of the
    /// whole page is what came of it, and is told like any other.
    fn yours(&self, pieces: &[Piece], own: &[(Ms, Point)]) -> Vec<usize> {
        let first = |(when, at): &(Ms, Point)| {
            let (x, y) = self.square(*at);
            (0..pieces.len()).find(|&i| {
                let ((left, top), (right, bottom)) = pieces[i].around;
                let is_there = |at: f64, from: usize, to: usize| at >= from as f64 - 1.0 && at < to as f64 + 1.0;
                (*when..*when + EARLY + ANSWERS).contains(&(pieces[i].at + EARLY))
                    && is_there(x, left, right)
                    && is_there(y, top, bottom)
                    && (right - left) * 4 <= self.grid.0
                    && (bottom - top) * 4 <= self.grid.1
            })
        };
        own.iter().filter_map(first).collect()
    }
}

/// Whether something moves at even times from the beginning to the end.
fn ticks(slots: &[u32], time: u32) -> bool {
    let all: Vec<u32> = slots.chunk_by(|a, b| b - a <= 1).map(|tick| tick[0]).collect();
    let gaps = || all.windows(2).map(|two| two[1] - two[0]);
    let (Some(least), Some(most)) = (gaps().min(), gaps().max()) else { return false };
    let is_even = TICKS.contains(&least) && TICKS.contains(&most) && most - least <= (least / 4).min(2);
    all.len() >= 4 && is_even && all[0] <= most + 1 && all[all.len() - 1] + most + 1 >= time
}

/// Whether both turn in the same direction, such as from dark to light.
fn is_one_way(a: (Color, Color), b: (Color, Color)) -> bool {
    let way = |(was, is): (Color, Color), i: usize| i32::from(is[i]) - i32::from(was[i]);
    (0..3).map(|i| way(a, i) * way(b, i)).sum::<i32>() > 0
}

/// Without the scraps: the edges of a place, which were seen a little sooner or later than its middle.
fn whole(pieces: Vec<Piece>) -> Vec<Piece> {
    let is_scrap = |one: &Piece| {
        pieces.iter().any(|other| {
            one.size * 2 <= other.size
                && one.at.abs_diff(other.at) <= EDGES
                && other.holds(one)
                && is_one_way((one.was, one.is), (other.was, other.is))
        })
    };
    pieces.iter().filter(|one| !is_scrap(one)).cloned().collect()
}

/// Of what became of one place: the flashes in it and the time from one to the next, if that and how long they last is always the
/// same. A cursor that blinks takes one line then.
fn evenly<'a>(all: &[Piece], place: impl Iterator<Item = &'a (usize, End, usize)>) -> Option<(Vec<usize>, Ms)> {
    let flash = |(i, end, _): &(usize, End, usize)| if let End::Back(until) = end { Some((*i, *until)) } else { None };
    let flashes: Vec<(usize, Ms)> = place.filter_map(flash).collect();
    let is_even =
        |times: &[Ms]| times.iter().max().zip(times.iter().min()).is_some_and(|(most, least)| most - least <= EVEN);
    let long: Vec<Ms> = flashes.iter().map(|&(i, until)| until.saturating_sub(all[i].at)).collect();
    let every: Vec<Ms> = flashes.windows(2).map(|two| all[two[1].0].at - all[two[0].0].at).collect();
    let is_same = flashes.iter().all(|&(i, _)| far(all[i].is, all[flashes[0].0].is) <= 2 * SEEN);
    let is_row = flashes.len() >= OFTEN && is_same && is_even(&long) && is_even(&every);
    is_row.then(|| (flashes.iter().map(|one| one.0).collect(), every.iter().sum::<Ms>() / every.len() as Ms))
}

/// What became of each of them, without those that only undo another one.
fn ends(all: &[Piece]) -> Vec<(usize, End)> {
    let (mut is_end, mut found) = (vec![false; all.len()], Vec::new());
    for i in 0..all.len() {
        if is_end[i] {
            continue;
        }
        let is_later = |j: &usize| all[*j].at > all[i].at;
        let is_there = |j: &usize| all[*j].is_at(&all[i]) || all[*j].size > all[i].size && all[*j].holds(&all[i]);
        let later = (i + 1..all.len()).filter(is_later).find(is_there);
        let end = match later {
            Some(j) if all[j].is_at(&all[i]) && all[j].undoes(&all[i]) => {
                is_end[j] = true;
                End::Back(all[j].at)
            }
            Some(_) => End::Next,
            None => End::Stays,
        };
        found.push((i, end));
    }
    found
}
