//! What changes on the screen while somebody watches: where, when, for how long, and from which colour to which. It is kept
//! in small numbers and not in pictures, so an AI can be told in a few words what no still picture shows, and a step can
//! press what has only just appeared (`news`). Nothing here knows what is on the screen. All of it is forgotten as soon as
//! nobody watches any more.

use crate::hub::{ScreenGeom, lock};
use crate::quiet::{Point, Rect};
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[cfg(test)]
mod measure;
pub mod news;
#[cfg(test)]
pub mod tests;
mod told;
pub mod watching;

/// The screen is cut into squares, and of each so many points across and down are looked at. That is enough for its colour.
const POINTS: usize = 8;
/// No more squares than this along the longer side of the screen.
const ALONG: usize = 1280 / POINTS;
/// Less difference than this between two looks is none, and more than this from how it was is a change.
const NOISE: i32 = 4;
const SEEN: i32 = 12;
/// What has not moved for so long has come to rest, perhaps only until the end of a flash.
const HOLDS: u32 = 120;
/// A pause in what moves, and what moves for longer than this without one.
const RESTS: u32 = 400;
const FILM: u32 = 2500;
/// So many turns of single squares are kept.
const MOST: usize = 40_000;
/// In which tenths of a second a square has moved is remembered for the last 25 seconds.
const SLOT: u32 = 100;
const WORDS: u32 = 4;
/// What moves in most tenths of a second is a film, and that shows after so many of them.
const RESTLESS: u32 = 10;
/// Of things that lie side by side each has at least so many squares that it fills. More things than this are taken as one.
const LEAST: usize = 3;
const PARTS: usize = 30;
/// So large a part around the tip of the pointer is not looked at while it moves and so long after that: to the left, up, to the
/// right, down. Both the arrow and the hand hang below their tip.
const POINTER: [f64; 4] = [20.0, 20.0, 28.0, 32.0];
const LAGS: Ms = 100;

/// So long somebody still speaks who has begun to.
const SPEAKS: Duration = Duration::from_secs(1);

pub type Color = [u8; 3];

/// Times are milliseconds since the first of those who watch now has begun, and never 0, which means "not".
type Ms = u32;

/// One square of the screen.
#[derive(Clone, Copy, Default)]
struct Cell {
    /// The pointer has not lain on it at every look, and it did at the last one, when it looked like this.
    is_known: bool,
    is_covered: bool,
    under: Color,
    is_film: bool,
    /// How it looks at rest, how it looked last, and the farthest from where it came from.
    still: Color,
    last: Color,
    peak: Color,
    /// It has left its rest then.
    left: Ms,
    /// After that it has come to rest in this colour, and has left that then. Only what comes next shows whether this was a
    /// flash or is how it looks from now on.
    held: Color,
    turned: Ms,
    /// It seems to be on its way from there back to its rest.
    ebbs: bool,
    /// The colour of its last flash, and how often in a row it has flashed in the same one again. No film does that.
    flash: Color,
    again: u8,
    /// When it moved last, since when it moves without a pause, and in how many looks.
    moved: Ms,
    since: Ms,
    steps: u16,
}

/// One square has turned from one colour into another.
#[derive(Clone, Copy, Debug)]
struct Turn {
    cell: u16,
    was: Color,
    is: Color,
    at: Ms,
}

/// A square that looks different now: how much, and how.
#[derive(Clone, Copy)]
struct Changed {
    cell: usize,
    much: i32,
    is: Color,
}

impl Changed {
    /// It holds nothing else, going by the one that has changed most.
    fn is_whole(&self, most: i32) -> bool {
        self.much * 5 >= most * 4
    }
}

#[derive(Default)]
struct Kept {
    /// So many watch, and since when the first of them does.
    watchers: usize,
    began: Option<Instant>,
    /// How large the pictures are, what they show, and how wide a square is in them.
    size: (u32, u32),
    screen: ScreenGeom,
    side: usize,
    /// So many squares there are across and down.
    grid: (usize, usize),
    cells: Vec<Cell>,
    /// A bit for each tenth of a second in which a square has moved, all squares of the same 64 of them together.
    moved: Vec<u64>,
    turns: VecDeque<Turn>,
    /// When the looks were.
    looks: VecDeque<Ms>,
    count: u64,
    /// Where the pointer was at the last looks, in points of the desktop, when it was seen to have moved, and the squares around
    /// it while it moves.
    pointers: [Option<Point>; 3],
    moves: Option<Ms>,
    hidden: Vec<bool>,
}

#[derive(Default)]
pub struct Changes {
    kept: Mutex<Kept>,
    looked: Condvar,
    /// When the person has last begun to speak.
    said: Mutex<Option<Instant>>,
}

fn far(a: Color, b: Color) -> i32 {
    (0..3).map(|i| (i32::from(a[i]) - i32::from(b[i])).abs()).max().unwrap_or(0)
}

impl Changes {
    /// Somebody watches from now on. The hub says so, which also sees to it that pictures come.
    pub fn begin(&self) {
        let mut kept = lock(&self.kept);
        kept.watchers += 1;
        if kept.watchers == 1 {
            kept.began = Some(Instant::now());
        }
    }

    pub fn end(&self) {
        let mut kept = lock(&self.kept);
        kept.watchers = kept.watchers.saturating_sub(1);
        if kept.watchers == 0 {
            *kept = Kept::default();
        }
    }

    /// The owner has paused, so nothing of what was seen may stay.
    pub fn forget(&self) {
        let mut kept = lock(&self.kept);
        *kept = Kept { watchers: kept.watchers, began: kept.began, ..Kept::default() };
    }

    /// Somebody has begun to watch after `then`, and there has been no look yet.
    pub fn is_blank_since(&self, then: Instant) -> bool {
        let kept = lock(&self.kept);
        kept.count == 0 && kept.began.is_some_and(|began| began > then)
    }

    /// One more look at the screen: a picture in RGBA as it came, when that was, and where the pointer lay.
    pub fn look(&self, raw: &[u8], size: (u32, u32), screen: ScreenGeom, pointer: Option<Point>, at: Instant) {
        let mut kept = lock(&self.kept);
        if kept.watchers == 0 || size.0 == 0 || raw.len() < size.0 as usize * size.1 as usize * 4 {
            return;
        }
        let now = kept.time(at);
        kept.see(raw, size, screen, pointer, now);
        drop(kept);
        self.looked.notify_all();
    }

    /// Whether there has been a look, for which this waits so long.
    pub fn has_looked(&self, wait: Duration) -> bool {
        let waited = self.looked.wait_timeout_while(lock(&self.kept), wait, |kept| kept.count == 0);
        waited.unwrap_or_else(|e| e.into_inner()).0.count > 0
    }

    /// The person speaks to the eye. Whoever watches for its AI is to end that at once.
    pub fn hears_them(&self) {
        *lock(&self.said) = Some(Instant::now());
    }

    /// Whether they have begun to speak since then, or so shortly before it that they still do.
    pub fn speaks_since(&self, then: Instant) -> bool {
        lock(&self.said).is_some_and(|said| said + SPEAKS > then)
    }

    /// What the pictures show, and how large they are as they come.
    pub fn screen(&self) -> Option<(ScreenGeom, (u32, u32))> {
        let kept = lock(&self.kept);
        (kept.count > 0).then_some((kept.screen, kept.size))
    }

    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        let kept = lock(&self.kept);
        kept.cells.capacity() * size_of::<Cell>()
            + kept.turns.capacity() * size_of::<Turn>()
            + kept.moved.capacity() * 8
            + kept.looks.capacity() * 4
            + kept.hidden.capacity()
    }
}

/// Add up the colours along one line of the picture, square by square.
fn add<const STEP: usize>(line: &[u8], sums: &mut [[u32; 3]]) {
    for (sum, square) in sums.iter_mut().zip(line.chunks(STEP * POINTS * 4)) {
        for pixel in square.chunks(STEP * 4) {
            sum[0] += u32::from(pixel[0]);
            sum[1] += u32::from(pixel[1]);
            sum[2] += u32::from(pixel[2]);
        }
    }
}

fn add_any(line: &[u8], step: usize, sums: &mut [[u32; 3]]) {
    for (sum, square) in sums.iter_mut().zip(line.chunks(step * POINTS * 4)) {
        square.chunks(step * 4).for_each(|pixel| (0..3).for_each(|i| sum[i] += u32::from(pixel[i])));
    }
}

impl Kept {
    fn time(&self, at: Instant) -> Ms {
        self.began.map_or(1, |began| at.saturating_duration_since(began).as_millis() as Ms + 1)
    }

    fn see(&mut self, raw: &[u8], size: (u32, u32), screen: ScreenGeom, pointer: Option<Point>, now: Ms) {
        if (self.size, self.screen) != (size, screen) {
            self.side = POINTS * (size.0.max(size.1) as usize).div_ceil(ALONG * POINTS);
            self.grid = ((size.0 as usize).div_ceil(self.side), (size.1 as usize).div_ceil(self.side));
            let squares = self.grid.0 * self.grid.1;
            (self.size, self.screen) = (size, screen);
            self.cells = vec![Cell::default(); squares];
            self.moved = vec![0; squares * WORDS as usize];
            self.turns.clear();
        }
        self.count += 1;
        let before = self.looks.back().copied().unwrap_or_default();
        self.looks.push_back(now);
        if self.looks.len() > 2048 {
            self.looks.pop_front();
        }
        self.hide(pointer, now);
        let (squares, slot) = (self.cells.len(), now / SLOT);
        // The tenths of a second between the two looks begin anew, 64 of them at a time.
        for word in (before / SLOT / 64 + 1..=slot / 64).rev().take(WORDS as usize) {
            self.moved[(word % WORDS) as usize * squares..][..squares].fill(0);
        }
        let marks = &mut self.moved[(slot / 64 % WORDS) as usize * squares..][..squares];
        let (w, h, step) = (size.0 as usize, size.1 as usize, self.side / POINTS);
        let (cols, rows) = self.grid;
        let mut sums = vec![[0u32; 3]; cols];
        for row in 0..rows {
            sums.fill([0; 3]);
            let lines = (row * self.side..((row + 1) * self.side).min(h)).step_by(step);
            let down = lines.len();
            for y in lines {
                let line = &raw[y * w * 4..][..w * 4];
                match step {
                    1 => add::<1>(line, &mut sums),
                    2 => add::<2>(line, &mut sums),
                    3 => add::<3>(line, &mut sums),
                    4 => add::<4>(line, &mut sums),
                    _ => add_any(line, step, &mut sums),
                }
            }
            for (col, sum) in sums.iter().enumerate() {
                let i = row * cols + col;
                let across = ((w - col * self.side).min(self.side)).div_ceil(step);
                let is = sum.map(|sum| (sum / (across * down) as u32) as u8);
                if self.hidden[i] {
                    (self.cells[i].is_covered, self.cells[i].under) = (true, is);
                    continue;
                }
                let turns = &mut self.turns;
                let mut tell = |was, is, at| turns.push_back(Turn { cell: i as u16, was, is, at });
                if self.cells[i].see(is, now, &mut tell) {
                    marks[i] |= 1 << (slot % 64);
                }
            }
        }
        if self.turns.len() > MOST {
            self.make_room(now);
        }
    }

    /// A film that fills the screen says far more than all the rest.
    fn make_room(&mut self, now: Ms) {
        let restless: Vec<bool> = (0..self.cells.len()).map(|i| self.is_restless(i, now)).collect();
        self.turns.retain(|one| !restless[usize::from(one.cell)]);
        while self.turns.len() > MOST {
            self.turns.pop_front();
        }
    }

    /// Whether this square has moved in most tenths of the last second.
    fn is_restless(&self, i: usize, now: Ms) -> bool {
        let slots = (now / SLOT + 1).min(RESTLESS);
        let moved = (0..slots).filter(|ago| self.has_moved(i, now / SLOT - ago)).count() as u32;
        moved >= 3.max(slots * 3 / 5)
    }

    fn has_moved(&self, i: usize, slot: u32) -> bool {
        self.moved[(slot / 64 % WORDS) as usize * self.cells.len() + i] >> (slot % 64) & 1 == 1
    }

    /// Find the squares around the pointer. The picture is a moment older than what is known of the pointer, so all of its way
    /// since the look before the last one counts. One that rests changes nothing, and what lights up under it is to be seen.
    fn hide(&mut self, pointer: Option<Point>, now: Ms) {
        self.pointers.rotate_right(1);
        self.pointers[0] = pointer;
        if self.pointers[1].is_some_and(|before| pointer != Some(before)) {
            self.moves = Some(now);
        }
        let (cols, rows) = self.grid;
        self.hidden.clear();
        self.hidden.resize(cols * rows, false);
        if self.moves.is_none_or(|at| now > at + LAGS) {
            return;
        }
        let mut hide = |at: Point| {
            let part = around_pointer(at);
            let ((left, top), (right, bottom)) = squares(&part, (self.size, self.screen), self.side, self.grid);
            (top..bottom).for_each(|row| self.hidden[row * cols + left..row * cols + right].fill(true));
        };
        self.pointers.iter().flatten().for_each(|at| hide(*at));
        for way in self.pointers.windows(2) {
            let (Some(a), Some(b)) = (way[0], way[1]) else { continue };
            let steps = ((a.0 - b.0).hypot(a.1 - b.1) / POINTER[0]).ceil();
            // Nobody moves it so far between two looks. It was put there.
            if steps < 40.0 {
                (1..steps as u32).map(|i| f64::from(i) / steps).for_each(|part| {
                    hide((a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part));
                });
            }
        }
    }

    /// The square in which this point of the desktop lies, also beside the screen.
    fn square(&self, at: Point) -> (f64, f64) {
        let (x, y) = to_pixels(at, (self.size, self.screen));
        (x / self.side as f64, y / self.side as f64)
    }

    /// A box of squares in points of the desktop.
    fn on_desktop(&self, ((left, top), (right, bottom)): Squares) -> Rect {
        let (sx, sy) = scale((self.size, self.screen));
        let at = |col: usize, row: usize| {
            let (x, y) = ((col * self.side) as f64, (row * self.side) as f64);
            let (x, y) = (x.min(self.size.0.into()), y.min(self.size.1.into()));
            (f64::from(self.screen.x) + x / sx, f64::from(self.screen.y) + y / sy)
        };
        let ((x, y), (r, b)) = (at(left, top), at(right, bottom));
        Rect { x, y, w: r - x, h: b - y }
    }

    /// Where on the desktop somebody presses who means these squares. That is their middle, where those at the edge count for less
    /// because they hold only a part of what is there. But if that lies beside all of it, such as between two things, it is the
    /// nearest square that has really changed.
    fn middle(&self, squares: &[Changed]) -> Point {
        let cols = self.grid.0;
        let place = |i: usize| self.on_desktop(((i % cols, i / cols), (i % cols + 1, i / cols + 1))).middle();
        let sum = squares.iter().fold([0.0; 3], |sum, one| {
            let ((x, y), much) = (place(one.cell), f64::from(one.much));
            [sum[0] + x * much, sum[1] + y * much, sum[2] + much]
        });
        let middle = (sum[0] / sum[2].max(1.0), sum[1] / sum[2].max(1.0));
        let Some(best) = squares.iter().max_by_key(|one| one.much) else { return middle };
        let (x, y) = self.square(middle);
        let (col, row) = (x as usize, y as usize);
        let is_good = match squares.iter().find(|one| one.cell == row * cols + col) {
            // Where something was before that looked much like it, it has changed less and is there all the same.
            Some(there) => there.much * 3 >= best.much * 2 || far(there.is, best.is) * 4 < best.much,
            // What has not changed itself can have a frame around it that has.
            None => {
                let any = |lies: &dyn Fn(usize, usize) -> bool| {
                    squares.iter().any(|one| lies(one.cell % cols, one.cell / cols))
                };
                any(&|c, r| r == row && c < col)
                    && any(&|c, r| r == row && c > col)
                    && any(&|c, r| c == col && r < row)
                    && any(&|c, r| c == col && r > row)
            }
        };
        if is_good {
            return middle;
        }
        let far = |at: &Point| (at.0 - middle.0).hypot(at.1 - middle.1);
        let whole = squares.iter().filter(|one| one.is_whole(best.much)).map(|one| place(one.cell));
        whole.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(middle)
    }

    /// Things that have changed together can lie so close that the squares between them hold a part of both. This says for each
    /// square to which thing it belongs. They are told apart only where that is plain to see: each of them is about a box of
    /// squares that have changed as much as any, and all the rest are edges of these. Otherwise all is one thing.
    fn apart(&self, squares: &[Changed]) -> Vec<usize> {
        let (one, cols) = (vec![0; squares.len()], self.grid.0);
        if squares.len() < 2 * LEAST {
            return one;
        }
        let most = squares.iter().map(|one| one.much).max().unwrap_or_default();
        let mut whole = vec![false; self.cells.len()];
        squares.iter().for_each(|one| whole[one.cell] = one.is_whole(most));
        let parts = squares.iter().map(|one| connected(&mut whole, one.cell, self.grid));
        let parts: Vec<_> = parts.filter(|part| part.len() >= LEAST).collect();
        if !(2..=PARTS).contains(&parts.len()) {
            return one;
        }
        let boxes: Vec<_> = parts.iter().map(|part| boxed(part, cols)).collect();
        let is_box = |(part, ((left, top), (right, bottom))): (&Vec<usize>, &Squares)| {
            part.len() * 3 >= (right - left) * (bottom - top) * 2
        };
        let overlap =
            |a: &Squares, b: &Squares| a.0.0.max(b.0.0) < a.1.0.min(b.1.0) && a.0.1.max(b.0.1) < a.1.1.min(b.1.1);
        let is_plain = parts.iter().zip(&boxes).all(is_box)
            && (1..boxes.len()).all(|i| boxes[..i].iter().all(|other| !overlap(other, &boxes[i])));
        if !is_plain {
            return one;
        }
        let mut of = vec![None; self.cells.len()];
        parts.iter().enumerate().for_each(|(which, part)| part.iter().for_each(|&i| of[i] = Some(which)));
        let nearest = |one: &Changed| of[one.cell].or_else(|| around(one.cell, 1, self.grid).find_map(|near| of[near]));
        squares.iter().map(nearest).collect::<Option<_>>().unwrap_or(one)
    }

    /// Whether these squares lie where the pointer is.
    fn is_at_pointer(&self, ((left, top), (right, bottom)): Squares) -> bool {
        self.pointers[0].is_some_and(|at| {
            let (from, to) = squares(&around_pointer(at), (self.size, self.screen), self.side, self.grid);
            left >= from.0 && top >= from.1 && right <= to.0 && bottom <= to.1
        })
    }

    /// How many looks lie between two times.
    fn looks_between(&self, a: Ms, b: Ms) -> usize {
        let place = |time: Ms| self.looks.partition_point(|look| *look < time);
        place(a).abs_diff(place(b))
    }
}

/// What the pointer may cover whose tip is here.
fn around_pointer(at: Point) -> Rect {
    let [left, up, right, down] = POINTER;
    Rect { x: at.0 - left, y: at.1 - up, w: left + right, h: up + down }
}

/// A box of squares: its first column and row, and those behind its last.
type Squares = ((usize, usize), (usize, usize));

/// Pixels for each point of the desktop, across and down.
fn scale((size, screen): ((u32, u32), ScreenGeom)) -> (f64, f64) {
    (f64::from(size.0) / f64::from(screen.width.max(1)), f64::from(size.1) / f64::from(screen.height.max(1)))
}

fn to_pixels(at: Point, of: ((u32, u32), ScreenGeom)) -> (f64, f64) {
    let (sx, sy) = scale(of);
    ((at.0 - f64::from(of.1.x)) * sx, (at.1 - f64::from(of.1.y)) * sy)
}

/// The squares in which a part of the desktop lies.
fn squares(part: &Rect, of: ((u32, u32), ScreenGeom), side: usize, grid: (usize, usize)) -> Squares {
    let (from, to) = (to_pixels((part.x, part.y), of), to_pixels((part.x + part.w, part.y + part.h), of));
    let side = side as f64;
    let first = |at: f64, most: usize| ((at / side).floor().max(0.0) as usize).min(most);
    let last = |at: f64, most: usize| ((at / side).ceil().max(0.0) as usize).min(most);
    let from = (first(from.0, grid.0), first(from.1, grid.1));
    (from, (last(to.0, grid.0).max(from.0), last(to.1, grid.1).max(from.1)))
}

/// The squares around this one, so many in each direction, and itself.
fn around(i: usize, reach: usize, (cols, rows): (usize, usize)) -> impl Iterator<Item = usize> {
    let (col, row) = (i % cols, i / cols);
    let along = move |at: usize, most: usize| at.saturating_sub(reach)..(at + reach + 1).min(most);
    along(row, rows).flat_map(move |row| along(col, cols).map(move |col| row * cols + col))
}

/// This square and all marked ones that hang together with it. They are no longer marked then.
fn connected(marked: &mut [bool], first: usize, grid: (usize, usize)) -> Vec<usize> {
    let (mut piece, mut next) = (Vec::new(), 0);
    if std::mem::take(&mut marked[first]) {
        piece.push(first);
    }
    while next < piece.len() {
        piece.extend(around(piece[next], 1, grid).filter(|&near| std::mem::take(&mut marked[near])));
        next += 1;
    }
    piece
}

fn boxed(piece: &[usize], cols: usize) -> Squares {
    let at = |i: &usize| (i % cols, i / cols);
    let first = piece.iter().map(at).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1))).unwrap_or_default();
    let last = piece.iter().map(at).reduce(|a, b| (a.0.max(b.0), a.1.max(b.1))).unwrap_or_default();
    (first, (last.0 + 1, last.1 + 1))
}

/// Says that a square has turned from this colour into that one, and when.
trait Tell: FnMut(Color, Color, Ms) {}
impl<T: FnMut(Color, Color, Ms)> Tell for T {}

impl Cell {
    /// How it is taken for when nothing is known of what it did before.
    fn new(is: Color, moved: Ms) -> Cell {
        Cell { is_known: true, still: is, last: is, moved, ..Cell::default() }
    }

    /// One more look at it. Says whether it has moved.
    #[inline]
    fn see(&mut self, is: Color, now: Ms, tell: &mut impl Tell) -> bool {
        let was_covered = std::mem::take(&mut self.is_covered);
        if !self.is_known || was_covered && far(is, self.last) > SEEN {
            // Whatever went on below the pointer, nobody can say when. But it can also have changed just now.
            *self = Cell::new(if was_covered { self.under } else { is }, self.moved);
        }
        if is == self.last && self.left == 0 && !self.ebbs && !self.is_film {
            return false;
        }
        let was = std::mem::replace(&mut self.last, is);
        let (rested, has_moved) = (now - self.moved, far(is, was) > NOISE);
        if self.is_film {
            if has_moved {
                self.moved = now;
            } else if rested >= RESTS {
                *self = Cell::new(is, self.moved);
            }
            return has_moved;
        }
        if has_moved {
            if rested >= HOLDS {
                self.leaves(was, now, tell);
            }
            if rested > RESTS {
                (self.since, self.steps) = (now, 0);
            }
            (self.moved, self.steps) = (now, self.steps.saturating_add(1));
            if now - self.since > FILM && u32::from(self.steps) * 125 > now - self.since {
                if self.again < 2 {
                    (self.is_film, self.left, self.turned, self.ebbs) = (true, 0, 0, false);
                    return true;
                }
                (self.since, self.steps) = (now, 0);
            }
        }
        let away = far(is, self.still);
        if self.ebbs {
            if away > SEEN && away <= far(was, self.still) + NOISE {
                return has_moved;
            }
            self.is_back(self.still, tell);
        }
        if self.left == 0 {
            if away > SEEN {
                (self.left, self.peak) = (now, is);
            } else if rested >= RESTS {
                // It fades so slowly that nobody would call it a change.
                self.still = is;
            }
            return has_moved;
        }
        // Halfway back is back, because the next flash may begin before it is there.
        let is_near = |to: Color, from: Color| far(is, to) <= SEEN.max(far(from, to) / 2);
        if self.turned == 0 {
            if away > far(self.peak, self.still) {
                self.peak = is;
            } else if is_near(self.still, self.peak) {
                tell(self.still, self.peak, self.left);
                self.goes_back(self.peak, now, tell);
            }
        } else if is_near(self.still, self.held) {
            tell(self.still, self.held, self.left);
            self.goes_back(self.held, self.turned, tell);
        } else if far(is, self.held) > far(self.peak, self.held) {
            self.peak = is;
        } else if far(self.peak, self.held) > 2 * SEEN && is_near(self.held, self.peak) {
            // A flash of what it had turned into.
            tell(self.still, self.held, self.left);
            tell(self.held, self.peak, self.turned);
            self.still = self.held;
            self.goes_back(self.peak, now, tell);
        }
        has_moved
    }

    /// From this colour it goes back to how it looks at rest, since then, or so it seems.
    fn goes_back(&mut self, from: Color, since: Ms, tell: &mut impl Tell) {
        self.again = if far(from, self.flash) <= SEEN { self.again.saturating_add(1) } else { 0 };
        self.flash = from;
        (self.left, self.held, self.turned, self.ebbs) = (0, from, since, true);
        if far(self.last, self.still) <= SEEN {
            self.is_back(self.still, tell);
        }
    }

    /// It has come to rest, in this colour.
    fn is_back(&mut self, rest: Color, tell: &mut impl Tell) {
        tell(self.held, rest, self.turned);
        (self.still, self.turned, self.ebbs) = (rest, 0, false);
    }

    /// It moves again after it had come to rest in this colour.
    fn leaves(&mut self, rest: Color, now: Ms, tell: &mut impl Tell) {
        if self.ebbs {
            return self.is_back(rest, tell);
        }
        if self.left == 0 {
            return;
        }
        if self.turned != 0 {
            tell(self.still, self.held, self.left);
            (self.still, self.left) = (self.held, self.turned);
            if far(rest, self.still) <= SEEN {
                (self.left, self.turned) = (0, 0);
                return;
            }
        }
        (self.held, self.turned, self.peak) = (rest, now, rest);
    }

    /// What is known of it and was not told yet, because it may still go back.
    fn open(&self, now: Ms, mut tell: impl Tell) {
        if self.is_film {
            return;
        }
        if self.ebbs {
            tell(self.held, if now.saturating_sub(self.moved) >= HOLDS { self.last } else { self.still }, self.turned);
        }
        if self.left == 0 {
            return;
        }
        if self.turned == 0 {
            tell(self.still, self.last, self.left);
        } else {
            tell(self.still, self.held, self.left);
            tell(self.held, self.last, self.turned);
        }
    }
}
