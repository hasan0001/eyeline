//! How a window looks, in a few thousand small numbers: for each square of a fine grid how much stands out there from what
//! is around it, such as letters and lines, and how much of it is red. Surfaces do not count. A cell that is chosen, a row
//! that is marked or a button under the pointer therefore looks the same as before, and another text does not. The colour of
//! the surfaces is kept beside that, for what has lain over the window and left.

use crate::hub::Frame;
use crate::quiet::{Point, Rect};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// How wide a square is, in points of the desktop.
const SQUARE: f64 = 8.0;
/// So many squares each way are compared as one block, about as large as a word.
const BLOCK: i32 = 5;
/// What is thicker than this many points is a surface.
const THIN: f64 = 7.0;
/// What stands out without a gap for longer than this many points is the line of a table or a frame, and no letter.
const LONG: f64 = 48.0;
/// Less contrast than this is a shade, and nothing that stands out.
const FAINT: u8 = 20;
/// Red that is less tall than this many points is the wavy line under a misspelt word.
const TALL: f64 = 6.0;
/// The ink of a square of which nobody knows what is there now. More than any square can have.
const UNKNOWN: u8 = u8::MAX;
/// Below this many pixels for a point nobody can read a picture, nor can anything be compared with it.
const READABLE: f64 = 0.2;

/// The ink that a block needs to count, and a place: about that of a small digit, or where the line of a text field may
/// blink, more than that line has.
const SOME: f64 = 100.0;
const DIGIT: f64 = 30.0;
const BLINKS: f64 = 130.0;
/// A cell that is red as a whole has at least so many squares.
const FILLED: usize = 8;
/// Red letters have at least this much, in square points.
const RED: i32 = 8;
/// A red surface is this many points thick once the letters on it, which are thinner than the second, are filled up.
const SURFACE: f64 = 12.0;
const STROKE: f64 = 4.0;
/// How tall the bar of a browser is, in blocks.
const BAR: i32 = 3;
/// How far away red may move and still be the same, in squares.
const NEAR: i32 = 2;
/// Letters stand no further apart than this, across and down, and this many squares next to each other are a word or a line.
const APART: (i32, i32) = (3, 1);
const WORD: i32 = 5;
/// From here on two surfaces have different colours, in the one of red, green and blue that differs most. Closer than the
/// second they are one surface.
const OTHER: u8 = 40;
const ALIKE: u8 = 24;
/// What lay over a window and left was at least so large, in squares: as wide as a few words and as tall as a line.
const BOX: (i32, i32) = (12, 3);
/// So far around it nothing else has changed, in squares. Closer than that its shadow lies, and so far inside it its edge ends.
const RING: i32 = 2;
/// A page behind a message is darker by this much.
const DARKER: u8 = 12;
/// The corner of a window in which macOS colours the button that closes it as soon as it comes forward, in squares.
const BUTTONS: (i32, i32) = (11, 5);
/// So far around a cell the lines of its table can be seen, also if those between two cells are pale, and so far to the sides
/// and so close above and below its middle the lines of a field run, in squares.
const CELLS: (i32, i32) = (12, 8);
const FIELD: (i32, i32) = (3, 3);

/// Which share of the ink has to be another one. A picture of the whole screen is made in another way than that of one
/// window, so the same letters differ a little. Within one act a page may still move what it shows.
#[derive(Clone, Copy)]
pub enum Strict {
    /// Two pictures of the same window, with time between them.
    Same,
    /// Two of them right after each other.
    Moving,
    Screen,
}

impl Strict {
    fn share(self) -> f64 {
        match self {
            Strict::Same => 0.2,
            Strict::Moving => 0.4,
            Strict::Screen => 0.4,
        }
    }
}

/// A block of squares, counted from the corner of the picture.
pub type Block = (i32, i32);
/// Some columns and rows of squares.
pub type Area = (Range<i32>, Range<i32>);

/// The blocks that look different, and whether something else stands there now. Else its letters may only have moved a
/// little, as the digits of a row do that swell for a moment once it is complete.
pub type Others = BTreeMap<Block, bool>;
const ELSE: f64 = 0.5;

/// The squares in which there is more red than before, and how much, in square points.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Red(BTreeMap<(i32, i32), i32>);

impl Red {
    /// What of it was there in the other look too.
    pub fn both(&self, other: &Red) -> Red {
        Red(self.0.iter().filter_map(|(at, one)| Some((*at, *one.min(other.0.get(at)?)))).collect())
    }

    /// Both of them together.
    pub fn and(mut self, other: Red) -> Red {
        for (at, one) in other.0 {
            let here = self.0.entry(at).or_default();
            *here = one.max(*here);
        }
        self
    }

    /// Whether enough of it for a letter or a mark is in this part.
    pub fn is_in(&self, (cols, rows): &Area) -> bool {
        let inside = self.0.iter().filter(|((col, row), _)| cols.contains(col) && rows.contains(row));
        inside.map(|(_, one)| one).sum::<i32>() >= RED
    }

    /// Whether some of it is a word, a text or a frame: wide, not tall if it is small, and without large gaps. A face, a flying
    /// scrap of paper or the number of new messages is not.
    pub fn has_words(&self) -> bool {
        let (mut left, mut sides): (BTreeSet<_>, Vec<Area>) = (self.0.keys().copied().collect(), Vec::new());
        while let Some(first) = left.pop_first() {
            let piece = connected(first, &mut left, APART);
            let (cols, rows) = around(&piece);
            // Of the frame around a field only the two sides count, because a line that lies may be the wave under a word.
            let is_side = cols.len() <= 2 && rows.len() >= 3;
            if is_side && sides.iter().any(|(col, row)| *row == rows && cols.start - col.start >= WORD) {
                return true;
            }
            sides.extend(is_side.then(|| (cols.clone(), rows.clone())));
            let (wide, tall) = (cols.len() as i32, rows.len() as i32);
            let filled = piece.iter().map(|(col, _)| col).collect::<BTreeSet<_>>().len() as i32;
            // A message in several lines may be as tall as it is wide.
            if wide >= WORD && (wide >= tall * 2 || wide >= WORD * 2) && filled * 5 >= wide * 3 {
                return true;
            }
        }
        false
    }
}

#[derive(Clone)]
pub struct Scene {
    /// Where on the desktop the squares are counted from.
    pub corner: Point,
    /// Pixels for each point, across and down.
    pub scale: (f64, f64),
    /// The squares that lie in the picture as a whole.
    cols: Range<i32>,
    rows: Range<i32>,
    ink: Vec<u8>,
    /// The same without lines, which vanish when a row is marked.
    letters: Vec<u8>,
    /// Red letters and lines, and red surfaces, in square points.
    red: Vec<u8>,
    surface: Vec<u8>,
    /// The colour of what does not stand out, and whether the line of a table or a frame runs through a square. Both stay as they
    /// were in the picture, whatever is learned later.
    ground: Vec<[u8; 3]>,
    lines: Vec<bool>,
}

impl Scene {
    /// Nothing for a picture that is too small to read.
    pub fn of(frame: &Frame, corner: Point) -> Option<Scene> {
        let (w, h) = (frame.width as usize, frame.height as usize);
        let place = frame.screen;
        let scale = (w as f64 / f64::from(place.width.max(1)), h as f64 / f64::from(place.height.max(1)));
        if scale.0.min(scale.1) < READABLE || w * h == 0 || frame.rgba.len() < w * h * 4 {
            return None;
        }
        let pixels = &frame.rgba.as_chunks::<4>().0[..w * h];
        let ink = standing_out(pixels, w, ((THIN * scale.0).round() as usize).max(4));
        let letters = without_lines(&ink, w, ((LONG * scale.0) as usize, (LONG * scale.1) as usize));
        let red = red_letters(pixels, w, scale.1);
        let (left, top) = (f64::from(place.x) - corner.0, f64::from(place.y) - corner.1);
        let whole =
            |from: f64, size: u32| (from / SQUARE).ceil() as i32..((from + f64::from(size)) / SQUARE).floor() as i32;
        let (cols, rows) = (whole(left, place.width), whole(top, place.height));
        // The first pixel of a square, by its middle.
        let first = |square: i32, from: f64, scale: f64, end: usize| {
            (((f64::from(square) * SQUARE - from) * scale - 0.5).ceil().max(0.0) as usize).min(end)
        };
        let across: Vec<usize> = (cols.start..=cols.end).map(|col| first(col, left, scale.0, w)).collect();
        let size = cols.len() * rows.len();
        let [mut inks, mut written, mut reds, mut surfaces] = [(); 4].map(|()| Vec::with_capacity(size));
        let mut ground = Vec::with_capacity(size);
        for row in rows.clone() {
            let lines = first(row, top, scale.1, h)..first(row + 1, top, scale.1, h);
            let sums = |plane: &[u8]| {
                let mut sums = vec![0u32; w];
                for line in plane[lines.start * w..lines.end * w].chunks_exact(w) {
                    sums.iter_mut().zip(line).for_each(|(sum, one)| *sum += u32::from(*one));
                }
                sums
            };
            let squares = |plane: &[u8], worth: u32, to: &mut Vec<u8>| {
                let sums = sums(plane);
                to.extend(across.windows(2).map(|x| {
                    let pixels = ((x[1] - x[0]) * lines.len()).max(1) as u32;
                    (sums[x[0]..x[1]].iter().sum::<u32>() * worth / pixels) as u8
                }));
            };
            squares(&ink, 1, &mut inks);
            squares(&letters, 1, &mut written);
            ground.extend(across.windows(2).map(|x| {
                let of = |is_it: fn(u8) -> bool| {
                    let mut sums = [0u32; 4];
                    // Every second pixel each way is enough for a colour.
                    let all = lines.clone().step_by(2).flat_map(|y| (y * w + x[0]..y * w + x[1]).step_by(2));
                    for i in all.filter(|i| is_it(ink[*i])) {
                        (0..3).for_each(|one| sums[one] += u32::from(pixels[i][one]));
                        sums[3] += 1;
                    }
                    sums
                };
                let plain = of(|ink| ink == 0);
                let [r, g, b, all] = if plain[3] > 0 { plain } else { of(|_| true) };
                [r, g, b].map(|sum| (sum / all.max(1)) as u8)
            }));
            match &red {
                Some((letters, large)) => {
                    squares(letters, (SQUARE * SQUARE) as u32, &mut reds);
                    squares(large, (SQUARE * SQUARE) as u32, &mut surfaces);
                }
                None => [&mut reds, &mut surfaces].into_iter().for_each(|all| all.resize(all.len() + cols.len(), 0)),
            }
        }
        let lines = inks.iter().zip(&written).map(|(ink, letters)| ink > letters).collect();
        Some(Scene {
            corner,
            scale,
            cols,
            rows,
            ink: inks,
            letters: written,
            red: reds,
            surface: surfaces,
            ground,
            lines,
        })
    }

    fn index(&self, col: i32, row: i32) -> Option<usize> {
        let inside = self.cols.contains(&col) && self.rows.contains(&row);
        inside.then(|| (row - self.rows.start) as usize * self.cols.len() + (col - self.cols.start) as usize)
    }

    fn square(&self, (x, y): Point) -> (i32, i32) {
        let of = |at: f64, corner: f64| ((at - corner) / SQUARE).floor() as i32;
        (of(x, self.corner.0), of(y, self.corner.1))
    }

    fn red_at(&self, col: i32, row: i32) -> i32 {
        self.index(col, row).map_or(0, |i| self.red[i].into())
    }

    fn has_surface(&self, col: i32, row: i32) -> bool {
        self.index(col, row).is_some_and(|i| self.surface[i] > 0)
    }

    /// The squares that a part of the desktop touches.
    pub fn squares(&self, part: &Rect) -> Area {
        let of = |from: f64, size: f64, corner: f64, all: &Range<i32>| {
            let first = ((from - corner) / SQUARE).floor() as i32;
            let end = ((from + size - corner) / SQUARE).ceil() as i32;
            first.max(all.start)..end.min(all.end)
        };
        (of(part.x, part.w, self.corner.0, &self.cols), of(part.y, part.h, self.corner.1, &self.rows))
    }

    /// The same squares, wherever the window lies by now, once in each of the two.
    fn pairs<'a>(
        &'a self,
        now: &'a Scene,
        cols: Range<i32>,
        rows: Range<i32>,
    ) -> impl Iterator<Item = (usize, usize)> + 'a {
        rows.flat_map(move |row| cols.clone().filter_map(move |col| self.index(col, row).zip(now.index(col, row))))
    }

    /// How much of the ink in these squares is another one: as a share of all of it, and in all. The contrast is evened
    /// out first, because the letters of a marked row are as black as before on another ground.
    fn unlike(&self, now: &Scene, cols: Range<i32>, rows: Range<i32>) -> (f64, f64) {
        self.unlike_in(now, |scene| &scene.ink, cols, rows)
    }

    fn unlike_in(&self, now: &Scene, plane: fn(&Scene) -> &[u8], cols: Range<i32>, rows: Range<i32>) -> (f64, f64) {
        let (was, is) = (plane(self), plane(now));
        let known = |(a, b): (usize, usize)| {
            let (a, b) = (was[a], is[b]);
            (a != UNKNOWN && b != UNKNOWN).then(|| (f64::from(a), f64::from(b)))
        };
        let inks = || self.pairs(now, cols.clone(), rows.clone()).filter_map(known);
        let (was, is) = inks().fold((0.0, 0.0), |(was, is), (a, b)| (was + a, is + b));
        if was == 0.0 && is == 0.0 {
            return (0.0, 0.0);
        }
        let even = if was > 0.0 { (is / was).clamp(0.5, 2.0) } else { 1.0 };
        let other: f64 = inks().map(|(a, b)| (a * even - b).abs()).sum();
        (other / is.max(was * even), other)
    }

    /// Whether this place of the desktop looks different now. `may_blink` is asked only if it matters: whether the line that
    /// blinks in a text field may be there.
    pub fn has_other(&self, now: &Scene, at: Point, strict: Strict, may_blink: impl Fn() -> bool) -> bool {
        let (col, row) = now.square(at);
        let (share, ink) = self.unlike(now, col - 2..col + 3, row - 1..row + 2);
        share >= strict.share() && ink >= DIGIT && !self.is_framed(now, (col, row)) && (ink >= BLINKS || !may_blink())
    }

    /// Whether something else stands in this part now, or nothing any more. The line that blinks in a field is less.
    pub fn is_exchanged(&self, now: &Scene, part: &Rect) -> bool {
        let (cols, rows) = now.squares(part);
        let (share, ink) = self.unlike_in(now, |scene| &scene.letters, cols, rows);
        share >= Strict::Moving.share() && ink >= BLINKS
    }

    /// The same of a line in which more may stand than what has gone from it.
    pub fn is_exchanged_somewhere(&self, now: &Scene, part: &Rect) -> bool {
        let (cols, rows) = now.squares(part);
        let is_one = |col: i32| {
            let (share, ink) = self.unlike_in(now, |scene| &scene.letters, col..col + BLOCK, rows.clone());
            share >= ELSE && ink >= BLINKS
        };
        self.is_exchanged(now, part) || cols.step_by(BLOCK as usize).any(is_one)
    }

    /// Whether only straight lines came or went here, such as the frame that lights up around the next field.
    fn is_framed(&self, now: &Scene, (col, row): (i32, i32)) -> bool {
        let more = |(across, down): (i32, i32)| {
            let at = (col + across, row + down);
            let known = |ink: &[u8], at: Option<usize>| at.map(|i| ink[i]).filter(|ink| *ink != UNKNOWN);
            let was = known(&self.ink, self.index(at.0, at.1));
            was.zip(known(&now.ink, now.index(at.0, at.1))).map_or(0, |(was, is)| i32::from(is) - i32::from(was))
        };
        let is_line = |squares: &mut dyn Iterator<Item = (i32, i32)>| {
            let (least, most) = squares.map(more).fold((i32::MAX, i32::MIN), |(a, b), one| (a.min(one), b.max(one)));
            (most - least) * 6 <= most.max(-least)
        };
        let down: Vec<i32> = (-1..=1).filter(|down| !is_line(&mut (-2..=2).map(|across| (across, *down)))).collect();
        let across = (-2..=2).filter(|across| !is_line(&mut (-1..=1).map(|down| (*across, down))));
        let rest: i32 =
            across.flat_map(|across| down.iter().map(move |down| (across, *down))).map(|at| more(at).abs()).sum();
        f64::from(rest) < DIGIT / 2.0
    }

    /// The blocks in which other letters stand now, or none, or some for the first time. Lines do not count: those of a table
    /// can no longer be seen where a row is marked.
    pub fn others(&self, now: &Scene, strict: Strict) -> Others {
        let blocks = |all: &Range<i32>| all.start.div_euclid(BLOCK)..(all.end - 1).div_euclid(BLOCK) + 1;
        let all = blocks(&now.rows).flat_map(|row| blocks(&now.cols).map(move |col| (col, row)));
        let of = |start: i32| start * BLOCK..(start + 1) * BLOCK;
        let others = all.filter_map(|(col, row)| {
            let (share, ink) = self.unlike_in(now, |scene| &scene.letters, of(col), of(row));
            (share >= strict.share() && ink >= SOME).then_some(((col, row), share >= ELSE))
        });
        others.collect()
    }

    /// Whether this place of the desktop lies in the picture.
    pub fn has(&self, at: Point) -> bool {
        let (col, row) = self.square(at);
        self.index(col, row).is_some()
    }

    /// The blocks that a part of the desktop touches.
    pub fn blocks(&self, part: &Rect) -> Area {
        blocks_of(&self.squares(part))
    }

    /// Whether this place of the desktop lies in this part.
    pub fn is_in(&self, at: Point, (cols, rows): &Area) -> bool {
        let (col, row) = self.square(at);
        cols.contains(&col) && rows.contains(&row)
    }

    /// Whether no letter stands at this place of the desktop, up to so many squares to its sides.
    pub fn is_blank(&self, at: Point, aside: i32) -> bool {
        let near = self.near(at, (aside, 1));
        near.filter_map(|(col, row)| self.index(col, row)).map(|i| f64::from(self.letters[i])).sum::<f64>() < DIGIT
    }

    fn near(&self, at: Point, (across, down): (i32, i32)) -> impl Iterator<Item = (i32, i32)> + use<> {
        let (col, row) = self.square(at);
        (row - down..=row + down).flat_map(move |row| (col - across..=col + across).map(move |col| (col, row)))
    }

    fn has_line(&self, (col, row): (i32, i32)) -> bool {
        self.index(col, row).is_some_and(|i| self.lines[i])
    }

    /// Whether there are cells or fields around this place of the desktop.
    pub fn has_cells(&self, at: Point) -> bool {
        self.near(at, CELLS).any(|at| self.has_line(at))
    }

    /// Whether a field was at this place that has gone, as one in a message that has closed: a line ran above it and one below.
    /// Words that run into each other in a small picture look like one line at most. In `part`, where something has left, the
    /// field may have had a colour of its own instead.
    pub fn had_field(&self, now: &Scene, at: Point, part: Option<&Area>) -> bool {
        let (col, row) = now.square(at);
        let is_line = |scene: &Scene, row| (col - FIELD.0..=col + FIELD.0).all(|col| scene.has_line((col, row)));
        // Between the edge of what has left and a line of the page a strip lies that looks like a line.
        let is_inside = |row: i32| part.is_none_or(|(_, rows)| (rows.start + RING..rows.end - RING).contains(&row));
        let has_gone = |row: i32| part.is_some() || !is_line(now, row);
        let was_line = |down: i32| is_line(self, row + down) && is_inside(row + down) && has_gone(row + down);
        let is_framed = (1..=FIELD.1).any(|down| was_line(-down)) && (1..=FIELD.1).any(was_line);
        let has_own_color = |(cols, rows): &Area| {
            let all = rows.clone().flat_map(|row| cols.clone().filter_map(move |col| self.index(col, row)));
            let main = self.main_color(all.collect());
            // Not only in a square or two, which small letters may fill, and not at the edge.
            let is_other = |(col, row): (i32, i32)| {
                let at = self.index(col, row).filter(|_| cols.contains(&col) && rows.contains(&row));
                at.zip(main).is_some_and(|(at, main)| unlike(self.ground[at], main) >= ALIKE)
            };
            now.near(at, (FIELD.0, 1)).all(is_other)
        };
        is_framed || part.is_some_and(has_own_color)
    }

    /// The colour that most of these squares have.
    fn main_color(&self, mut squares: Vec<usize>) -> Option<[u8; 3]> {
        let middle = squares.len() / 2;
        (!squares.is_empty()).then(|| {
            [0, 1, 2]
                .map(|one| self.ground[*squares.select_nth_unstable_by_key(middle, |i| self.ground[*i][one]).1][one])
        })
    }

    /// Whether much of these blocks is red or pink now and was not, as the ground of an error is.
    pub fn reddens(&self, now: &Scene, blocks: &Others) -> bool {
        let of = |start: i32| start * BLOCK..(start + 1) * BLOCK;
        let pairs = blocks.keys().flat_map(|(col, row)| self.pairs(now, of(*col), of(*row)));
        let (new, all) = pairs.fold((0, 0), |(new, all), (was, is)| {
            (new + usize::from(is_reddish(now.ground[is]) && !is_reddish(self.ground[was])), all + 1)
        });
        new * 4 >= all
    }

    fn differs(&self, now: &Scene, at: (i32, i32)) -> Option<u8> {
        let (was, is) = self.index(at.0, at.1).zip(now.index(at.0, at.1))?;
        Some(unlike(self.ground[was], now.ground[is]))
    }

    /// Where something lay over the window that has left since, such as a banner or a hint: a box in one colour, in whose place
    /// the surfaces around it go on now, while around it nothing has changed. What lies there nobody could see before.
    /// Something that has come is no such thing, and neither is another page.
    pub fn uncovered(&self, now: &Scene) -> Vec<Area> {
        let all = self.rows.clone().flat_map(|row| self.cols.clone().map(move |col| (col, row)));
        let mut left: BTreeSet<_> = all.filter(|at| self.differs(now, *at).is_some_and(|by| by >= OTHER)).collect();
        let mut boxes = Vec::new();
        while let Some(first) = left.pop_first() {
            let piece = connected(first, &mut left, (1, 1));
            let (cols, rows) = around(&piece);
            let is_box = cols.len() as i32 >= BOX.0 && rows.len() as i32 >= BOX.1;
            if is_box && piece.len() * 4 >= cols.len() * rows.len() * 3 && self.has_lain(now, &piece, (&cols, &rows)) {
                boxes.push((cols, rows));
            }
        }
        boxes
    }

    fn has_lain(&self, now: &Scene, piece: &[(i32, i32)], (cols, rows): (&Range<i32>, &Range<i32>)) -> bool {
        let ground = |scene: &Scene, (col, row): (i32, i32)| scene.index(col, row).map(|at| scene.ground[at]);
        let is_most = |so: usize, all: usize| so * 5 >= all * 4;
        // At its edge a square is half of it and half of what lies around.
        let is_inside = |(col, row): &&(i32, i32)| {
            (cols.start + 1..cols.end - 1).contains(col) && (rows.start + 1..rows.end - 1).contains(row)
        };
        let inside: Vec<_> = piece.iter().filter(is_inside).filter_map(|(col, row)| self.index(*col, *row)).collect();
        let Some(color) = self.main_color(inside.clone()) else { return false };
        let same = inside.iter().filter(|i| unlike(self.ground[**i], color) < OTHER).count();
        // The words on it have gone too. Where a row was only marked, the same ones stand as before.
        let (share, ink) = self.unlike_in(now, |scene| &scene.letters, cols.clone(), rows.clone());
        let (left, right, above, below) =
            (cols.start - RING, cols.end - 1 + RING, rows.start - RING, rows.end - 1 + RING);
        let ring = cols.clone().flat_map(|col| [(col, above), (col, below)]);
        let ring: Vec<_> = ring.chain(rows.clone().flat_map(|row| [(left, row), (right, row)])).collect();
        let seen: Vec<_> = ring.iter().filter_map(|at| self.differs(now, *at)).collect();
        let calm = seen.iter().filter(|by| **by < OTHER).count();
        let goes_on = piece.iter().filter(|(col, row)| {
            let beside = [(left, *row), (right, *row), (*col, above), (*col, below)];
            let here = ground(now, (*col, *row));
            beside.iter().any(|at| ground(now, *at).zip(here).is_some_and(|(a, b)| unlike(a, b) < ALIKE))
        });
        share >= ELSE
            && ink >= SOME
            && is_most(same, inside.len())
            && seen.len() * 2 >= ring.len()
            && is_most(calm, seen.len())
            && is_most(goes_on.count(), piece.len())
    }

    /// Whether the page has gone dark, as it does behind a message that wants an answer first.
    pub fn goes_dark(&self, now: &Scene) -> bool {
        let both = self.pairs(now, now.cols.clone(), now.rows.clone()).map(|(a, b)| (self.ground[a], now.ground[b]));
        let (dark, all) = both.fold((0, 0), |(dark, all), (was, is)| {
            (dark + usize::from((0..3).all(|one| was[one].saturating_sub(is[one]) >= DARKER)), all + 1)
        });
        dark * 2 >= all
    }

    /// The blocks that are another one, if they are so many that something opened, loaded or moved: near `area`, where the
    /// steps go, or all over the window. What a film or an advertisement does elsewhere is no reason. In a picture of the
    /// whole screen other windows may have covered this one, so there only what is near tells. `known` changes by itself.
    pub fn has_moved(&self, now: &Scene, area: &Rect, strict: Strict, known: &Others) -> Option<Others> {
        let mut others = self.others(now, strict);
        leave_out(&mut others, known);
        let (cols, rows) = now.blocks(area);
        let is_near = |(col, row): &Block| cols.contains(col) && rows.contains(row);
        let near: Others = pieces(&others).into_iter().filter(|piece| piece.keys().any(is_near)).flatten().collect();
        let is_page = !matches!(strict, Strict::Screen) && others.len() * 4 >= now.filled().len();
        if is_page && is_much(&others) {
            return Some(others);
        }
        // The next record or the next question looks much like the one before, with other words in the same places.
        let words =
            near.iter().filter(|(block, _)| is_near(block) && self.has_words(**block) && now.has_words(**block));
        let (all, _, rows) = extent(&words.map(|(block, is_else)| (*block, *is_else)).collect());
        let is_next = matches!(strict, Strict::Same) && (all >= 5 || (all >= 3 && rows >= 2));
        (is_next || is_much(&near)).then_some(near)
    }

    /// Whether hardly any of these blocks looks different from how the AI knows it. One may: a digit of a sum, say.
    pub fn is_as_in(&self, seen: &Scene, blocks: &Others) -> bool {
        let others = seen.others(self, Strict::Same);
        blocks.keys().filter(|block| others.contains_key(block)).count() <= (blocks.len() / 5).max(1)
    }

    /// Whether these blocks have changed because something came or went over them, such as a hint, and not because something
    /// else stands there now. `seen` is how the AI knows them: they looked so before it came, or do so again.
    pub fn is_covering(&self, seen: &Scene, now: &Scene, blocks: &Others) -> bool {
        let exchanged = |block: &&Block| self.has_words(**block) && now.has_words(**block);
        now.is_as_in(seen, blocks)
            || (self.is_as_in(seen, blocks) && blocks.keys().filter(exchanged).count() * 2 < blocks.len())
    }

    /// In how many of these blocks words stood that have gone, and in how many some stand for the first time.
    pub fn words_that_went_and_came(&self, now: &Scene, blocks: &Others) -> (usize, usize) {
        // The lines of a table stay when what stood in it has gone.
        let has = |scene: &Scene, (col, row): Block| {
            let of = |start: i32| start * BLOCK..(start + 1) * BLOCK;
            let all = of(row).flat_map(|row| of(col).filter_map(move |col| scene.index(col, row)));
            all.map(|i| scene.letters[i]).filter(|ink| *ink != UNKNOWN).map(f64::from).sum::<f64>() >= SOME / 2.0
        };
        let all: Vec<_> = blocks.keys().map(|block| (has(self, *block), has(now, *block))).collect();
        let count = |is: (bool, bool)| all.iter().filter(|both| **both == is).count();
        (count((true, false)), count((false, true)))
    }

    /// Whether at least a word or a digit stands in this block.
    fn has_words(&self, (col, row): Block) -> bool {
        let of = |start: i32| start * BLOCK..(start + 1) * BLOCK;
        let inks = of(row).flat_map(|row| of(col).filter_map(move |col| self.index(col, row)));
        inks.map(|i| self.ink[i]).filter(|ink| *ink != UNKNOWN).map(f64::from).sum::<f64>() >= SOME / 2.0
    }

    /// The blocks that have something in them.
    pub fn filled(&self) -> Others {
        let nothing = vec![0; self.ink.len()];
        let blank = Scene { ink: nothing.clone(), letters: nothing, ..self.clone() };
        blank.others(self, Strict::Same)
    }

    /// The first row of blocks below the bar of a browser.
    pub fn page_top(&self) -> i32 {
        self.rows.start.div_euclid(BLOCK) + BAR
    }

    /// How many blocks there are.
    pub fn size(&self) -> usize {
        self.cols.len() * self.rows.len() / (BLOCK * BLOCK) as usize
    }

    /// The blocks in which anything at all has moved.
    pub fn moved(&self, now: &Scene) -> BTreeSet<Block> {
        let all = now.rows.clone().flat_map(|row| now.cols.clone().map(move |col| (col, row)));
        let moved = all.filter(|(col, row)| {
            let both = self.index(*col, *row).zip(now.index(*col, *row));
            both.is_none_or(|both| !self.is_same(now, both))
        });
        moved.map(|(col, row)| (col.div_euclid(BLOCK), row.div_euclid(BLOCK))).collect()
    }

    /// Whether something came to stand in this part, or what stood there went away.
    pub fn shows_more(&self, now: &Scene, part: &Rect) -> bool {
        // The lines of a table only fade a little under the colour of a chosen cell.
        self.changes(now, part, |was, is| (is - was >= 5 && is >= was * 2) || (was - is >= 12 && was >= is * 3))
    }

    /// Whether letters came to stand in this part, and not only lines.
    pub fn shows_letters(&self, now: &Scene, part: &Rect) -> bool {
        self.changes(now, part, |was, is| is - was >= 12 && is >= was * 2)
    }

    fn changes(&self, now: &Scene, part: &Rect, is_one: impl Fn(i32, i32) -> bool) -> bool {
        let (cols, rows) = now.squares(part);
        self.pairs(now, cols, rows).any(|(a, b)| is_one(self.ink[a].into(), now.ink[b].into()))
    }

    /// Whether nothing at all has moved in this part.
    pub fn rests(&self, now: &Scene, part: &Rect) -> bool {
        let (cols, rows) = now.squares(part);
        self.pairs(now, cols, rows).all(|both| self.is_same(now, both))
    }

    fn is_same(&self, now: &Scene, (a, b): (usize, usize)) -> bool {
        self.ink[a].abs_diff(now.ink[b]) <= 2 && self.red[a].abs_diff(now.red[b]) <= 2
    }

    /// The red letters and lines in this part of which there is more than in this one, but not those in the others.
    pub fn red_beyond(&self, part: &Rect, was: &Red, others: &[Area]) -> Red {
        let (cols, rows) = self.squares(part);
        let is_other =
            |(col, row): &(i32, i32)| others.iter().any(|(cols, rows)| cols.contains(col) && rows.contains(row));
        let all = rows.flat_map(|row| cols.clone().map(move |col| (col, row))).filter(|at| !is_other(at));
        let more = |at: (i32, i32)| self.red_at(at.0, at.1) - was.0.get(&at).copied().unwrap_or(0);
        Red(all.map(|at| (at, more(at))).filter(|(_, more)| *more > 0).collect())
    }

    /// Whether red letters or lines are in this part now that were nowhere near before, neither here nor in `usual`.
    /// `typed` is where a text has just gone: there every bit more of red counts. A red mark that only went from one place
    /// to another is no new one, and neither are the letters that a red surface turned into, as today in a calendar does
    /// when another day is chosen.
    pub fn turns_red(&self, now: &Scene, usual: &Scene, part: &Rect, typed: Option<&Rect>) -> Option<Red> {
        let (cols, rows) = now.squares(part);
        let here = typed.map(|part| now.squares(part));
        let is_here = |col, row| here.as_ref().is_some_and(|(cols, rows)| cols.contains(&col) && rows.contains(&row));
        let around = |col: i32, row: i32, is_it: &dyn Fn(i32, i32) -> bool| {
            (row - NEAR..=row + NEAR).any(|row| (col - NEAR..=col + NEAR).any(|col| is_it(col, row)))
        };
        let near = |scene: &Scene, col, row| around(col, row, &|col, row| scene.red_at(col, row) > 0);
        let near_surface = |scene: &Scene, col, row| around(col, row, &|col, row| scene.has_surface(col, row));
        // Beside one that is still there, letters are news.
        let was_surface =
            |col, row| (near_surface(self, col, row) || near_surface(usual, col, row)) && !near_surface(now, col, row);
        let is_button = |col, row| col < now.cols.start + BUTTONS.0 && row < now.rows.start + BUTTONS.1;
        let (mut red, mut gone, mut new) = (Red::default(), 0, BTreeMap::<i32, Vec<(i32, i32)>>::new());
        // The cell of a wrong entry may turn red instead, also in a pale one, and what stands in it does not.
        let is_reddish = |scene: &Scene, col, row| scene.index(col, row).is_some_and(|i| is_reddish(scene.ground[i]));
        let (mut cell, mut left_cell) = (Vec::new(), 0);
        for row in rows.clone() {
            for col in cols.clone().filter(|col| is_here(*col, row) || !is_button(*col, row)) {
                let (was, is) = (self.red_at(col, row), now.red_at(col, row));
                match (typed.is_some(), is_reddish(self, col, row), is_reddish(now, col, row)) {
                    (true, false, true) if is_here(col, row) => cell.push((col, row)),
                    (true, true, false) => left_cell += 1,
                    _ => {}
                }
                if is > was && is_here(col, row) {
                    red.0.insert((col, row), is - was);
                } else if is > 0 && !near(self, col, row) && !near(usual, col, row) && !was_surface(col, row) {
                    new.entry(row).or_default().push((col, is));
                } else if was > 0 && !is_here(col, row) && !near(now, col, row) {
                    gone += was;
                }
            }
        }
        // A surface that went away in the same row has moved, if what came is no wider than it was.
        let left = |row: i32| {
            let is_gone =
                |col: &i32| self.has_surface(*col, row) && !near_surface(now, *col, row) && !near(now, *col, row);
            cols.clone().filter(is_gone).count()
        };
        for (row, new) in new.into_iter().filter(|(row, new)| left(*row) < new.len()) {
            red.0.extend(new.into_iter().map(|(col, is)| ((col, row), is)));
        }
        // Where a chosen cell is red, that only goes on with the choice.
        let is_cell = cell.len() >= FILLED && left_cell * 10 < cell.len() * 7;
        if is_cell {
            cell.into_iter().for_each(|at| *red.0.entry(at).or_default() += RED);
        }
        // What was red below something that has left is no news either.
        if !red.0.is_empty() {
            let left = self.uncovered(now);
            let was_there = |(col, row): (i32, i32)| {
                left.iter().any(|(cols, rows)| cols.contains(&col) && rows.contains(&row)) && !is_here(col, row)
            };
            red.0.retain(|at, _| !was_there(*at));
        }
        let more: i32 = red.0.values().sum();
        (more >= RED && (is_cell || gone * 10 < more * 7)).then_some(red)
    }

    /// From now on this part is known to look as it does now.
    pub fn learn(&mut self, now: &Scene, part: &Rect) {
        let (cols, rows) = now.squares(part);
        for (col, row) in rows.flat_map(|row| cols.clone().map(move |col| (col, row))) {
            if let (Some(a), Some(b)) = (self.index(col, row), now.index(col, row)) {
                (self.ink[a], self.letters[a]) = (now.ink[b], now.letters[b]);
            }
        }
        self.learn_red(now);
    }

    /// Red that has been there once is no sign of a mistake.
    pub fn learn_red(&mut self, now: &Scene) {
        for (col, row) in now.rows.clone().flat_map(|row| now.cols.clone().map(move |col| (col, row))) {
            if let Some(at) = self.index(col, row) {
                self.red[at] = self.red[at].max(now.red_at(col, row) as u8);
                self.surface[at] = self.surface[at].max(u8::from(now.has_surface(col, row)));
            }
        }
    }

    /// Something was done in this part, and nobody has seen what came of it.
    pub fn forget(&mut self, part: &Rect) {
        let (cols, rows) = self.squares(part);
        for (col, row) in rows.flat_map(|row| cols.clone().map(move |col| (col, row))) {
            if let Some(at) = self.index(col, row) {
                (self.ink[at], self.letters[at]) = (UNKNOWN, UNKNOWN);
            }
        }
    }
}

/// Whether so much has changed that something opened, loaded or moved: one piece as large as a small message, or lines all
/// over the window. A clock, a sum, a short note at the edge, a scroll bar or two rows of a table are less.
pub fn is_much(others: &Others) -> bool {
    let (all, cols, rows) = extent(others);
    (all >= 10 && cols >= 3 && rows >= 6) || has_piece(others, (11, 3, 3))
}

/// Whether one piece is taller than two lines of fields with all that lights up around them.
pub fn is_tall(others: &Others) -> bool {
    has_piece(others, (14, 3, 6))
}

/// Whether something else stands in one piece of so many blocks, columns and rows.
fn has_piece(others: &Others, least: (usize, usize, usize)) -> bool {
    let new = others.iter().filter(|(_, is_else)| **is_else).map(|(block, _)| (*block, true)).collect();
    pieces(&new).iter().map(extent).any(|(all, cols, rows)| all >= least.0 && cols >= least.1 && rows >= least.2)
}

/// Whether this is as small as a badge, a hint or a short note, and no message.
pub fn is_small(others: &Others) -> bool {
    let (all, cols, rows) = extent(others);
    all <= 24 && cols <= 8 && rows <= 4
}

/// The blocks that these squares touch.
fn blocks_of((cols, rows): &Area) -> Area {
    let of = |squares: &Range<i32>| squares.start.div_euclid(BLOCK)..(squares.end - 1).div_euclid(BLOCK) + 1;
    (of(cols), of(rows))
}

/// All blocks of these parts, to be left out.
pub fn all_blocks(parts: &[Area]) -> Others {
    let of = |(cols, rows): Area| rows.flat_map(move |row| cols.clone().map(move |col| ((col, row), true)));
    parts.iter().map(blocks_of).flat_map(of).collect()
}

/// How far apart two colours are.
fn unlike(a: [u8; 3], b: [u8; 3]) -> u8 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0)
}

/// From a full red to the pale pink behind a wrong entry.
fn is_reddish([r, g, b]: [u8; 3]) -> bool {
    r >= 150 && r.saturating_sub(g.max(b)) >= ALIKE && has_hue([r, g, b])
}

/// The columns and rows of these squares.
fn around(squares: &[(i32, i32)]) -> Area {
    let of = |one: fn(&(i32, i32)) -> i32| {
        let (low, high) = squares.iter().map(one).fold((i32::MAX, i32::MIN), |(a, b), at| (a.min(at), b.max(at)));
        low..high + 1
    };
    (of(|at| at.0), of(|at| at.1))
}

/// How many blocks these are, and over how many columns and rows.
fn extent(others: &Others) -> (usize, usize, usize) {
    let (cols, rows): (BTreeSet<_>, BTreeSet<_>) = others.keys().copied().unzip();
    (others.len(), cols.len(), rows.len())
}

/// Leave out what is known to change by itself, and what lies right beside it.
pub fn leave_out(others: &mut Others, known: &Others) {
    if !known.is_empty() {
        let around = |(col, row): &Block| {
            let (cols, rows) = (col - 1..=col + 1, row - 1..=row + 1);
            cols.flat_map(|col| rows.clone().map(move |row| (col, row))).any(|block| known.contains_key(&block))
        };
        others.retain(|block, _| !around(block));
    }
}

/// What lies together, with at most one block between two of it.
pub fn pieces(others: &Others) -> Vec<Others> {
    let (mut left, mut pieces) = (others.clone(), Vec::new());
    while let Some((first, is_else)) = left.pop_first() {
        let (mut piece, mut open) = (Others::from([(first, is_else)]), vec![first]);
        while let Some((col, row)) = open.pop() {
            for next in (-2..=2).flat_map(|down| (-2..=2).map(move |across| (col + across, row + down))) {
                if let Some(is_else) = left.remove(&next) {
                    piece.insert(next, is_else);
                    open.push(next);
                }
            }
        }
        pieces.push(piece);
    }
    pieces
}

/// `first` and all of what is left that hangs together with it, if so far apart still does.
fn connected(first: (i32, i32), left: &mut BTreeSet<(i32, i32)>, (across, down): (i32, i32)) -> Vec<(i32, i32)> {
    let (mut piece, mut next) = (vec![first], 0);
    while let Some((col, row)) = piece.get(next).copied() {
        next += 1;
        let near = (-down..=down).flat_map(|down| (-across..=across).map(move |across| (col + across, row + down)));
        piece.extend(near.filter(|at| left.remove(at)));
    }
    piece
}

/// How much each pixel stands out from what is around it: the difference to the same picture without whatever is thinner
/// than `thin` pixels.
fn standing_out(pixels: &[[u8; 4]], w: usize, thin: usize) -> Vec<u8> {
    let light = |[r, g, b, _]: &[u8; 4]| ((77 * u32::from(*r) + 150 * u32::from(*g) + 29 * u32::from(*b)) >> 8) as u8;
    let light: Vec<u8> = pixels.iter().map(light).collect();
    let size = (thin, thin);
    let no_dark = widen(&widen(&light, w, size, true, u8::max), w, size, false, u8::min);
    let no_light = widen(&widen(&light, w, size, true, u8::min), w, size, false, u8::max);
    let around = no_dark.iter().zip(&no_light);
    let ink = light
        .iter()
        .zip(around)
        .map(|(at, (high, low))| high.saturating_sub(*at).max(at.saturating_sub(*low)).saturating_sub(FAINT));
    ink.collect()
}

/// The same without all that goes on for longer than so many pixels, across or down, and is about as strong all the way. In
/// a small picture the letters of a word run into each other, but they are weaker in between.
fn without_lines(ink: &[u8], w: usize, (across, down): (usize, usize)) -> Vec<u8> {
    let mut letters = ink.to_vec();
    // Where the line in hand begins, and how strong it is in all. True if it has ended before `i`, and was a long one.
    let ends = |i: usize, one: u32, (start, sum): &mut (usize, u32), longest: usize| {
        let has_ended = one == 0 || one * 2 * ((i - *start) as u32) < *sum;
        let line = (has_ended && i - *start > longest).then_some(*start..i);
        if has_ended {
            (*start, *sum) = (i + usize::from(one == 0), 0);
        }
        *sum += one;
        line
    };
    for (y, row) in ink.chunks_exact(w).enumerate() {
        let mut at = (0, 0);
        for (x, one) in row.iter().chain(&[0]).enumerate() {
            if let Some(line) = ends(x, (*one).into(), &mut at, across) {
                letters[y * w..][line].fill(0);
            }
        }
    }
    // Row by row here too, which is several times as fast as down each column.
    let (mut all, none) = (vec![(0, 0); w], vec![0; w]);
    for (y, row) in ink.chunks_exact(w).chain([&none[..]]).enumerate() {
        for (x, (one, at)) in row.iter().zip(&mut all).enumerate() {
            if let Some(line) = ends(y, (*one).into(), at, down) {
                line.for_each(|y| letters[y * w + x] = 0);
            }
        }
    }
    letters
}

/// From red to pink. Orange is a colour that buttons have.
fn has_hue(color: [u8; 3]) -> bool {
    let [r, g, b] = color.map(u16::from);
    let more = r.saturating_sub(g.min(b));
    g.saturating_sub(b) * 100 <= more * 17 && b.saturating_sub(g) * 100 <= more * 45
}

/// One for each red pixel that is part of a letter or a line, and one for each that is part of a surface. Nothing if no
/// pixel is red.
fn red_letters(pixels: &[[u8; 4]], w: usize, scale: f64) -> Option<(Vec<u8>, Vec<u8>)> {
    let is_red = |&[r, g, b, _]: &[u8; 4]| {
        // The pink behind a wrong entry is too pale.
        u8::from(r >= 110) & u8::from(r.saturating_sub(g.max(b)) >= 60) & u8::from(has_hue([r, g, b]))
    };
    let red: Vec<u8> = pixels.iter().map(is_red).collect();
    if !red.contains(&1) {
        return None;
    }
    let pixels = |points: f64, least: usize| ((points * scale).round() as usize).max(least);
    let (tall, stroke, surface) = (pixels(TALL, 3), pixels(STROKE, 2), pixels(SURFACE, 6));
    // The wave under a misspelt word is not tall. A slanted line goes down in short steps to the side, so what is up to two
    // pixels aside belongs to it.
    let near = widen(&widen(&red, w, (3, 1), true, u8::max), w, (3, 1), false, u8::max);
    let near = widen(&widen(&near, w, (1, tall), true, u8::min), w, (1, tall), false, u8::max);
    // A button or a banner is a surface, also with white letters on it, and so is what is left of it at its round corners.
    let (letters, wide) = ((stroke, stroke), (surface, surface));
    let full = widen(&widen(&red, w, letters, true, u8::max), w, letters, false, u8::min);
    let large = widen(&widen(&full, w, wide, true, u8::min), w, wide, false, u8::max);
    let large = widen(&widen(&large, w, wide, true, u8::max), w, wide, false, u8::max);
    let letters = red.iter().zip(near.iter().zip(&large)).map(|(red, (near, large))| red & near & (1 - large));
    Some((letters.collect(), red.iter().zip(&large).map(|(red, large)| red & large).collect()))
}

/// For every pixel what `pick` takes of it and its neighbours, so many `across` and `down`, itself included: those ahead of
/// it or those behind it.
fn widen(plane: &[u8], w: usize, (across, down): (usize, usize), ahead: bool, pick: impl Fn(u8, u8) -> u8) -> Vec<u8> {
    let rows: Vec<&[u8]> = plane.chunks_exact(w).collect();
    let (mut line, mut old, mut out) = (vec![0; w], vec![0; w], Vec::with_capacity(plane.len()));
    for y in 0..rows.len() {
        let near = if ahead { y..(y + down).min(rows.len()) } else { (y + 1).saturating_sub(down)..y + 1 };
        line.copy_from_slice(rows[near.start]);
        for row in &rows[near.start + 1..near.end] {
            line.iter_mut().zip(*row).for_each(|(a, b)| *a = pick(*a, *b));
        }
        // Doubled each time, so that few rounds reach far.
        let mut reach = 1;
        while reach < across {
            let step = reach.min(across - reach).min(w);
            old.copy_from_slice(&line);
            if ahead {
                line.iter_mut().zip(&old[step..]).for_each(|(a, b)| *a = pick(*a, *b));
            } else {
                line[step..].iter_mut().zip(&old).for_each(|(a, b)| *a = pick(*a, *b));
            }
            reach += step;
        }
        out.extend_from_slice(&line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::ScreenGeom;
    use std::sync::Arc;

    const WHITE: [u8; 3] = [255; 3];
    const BLACK: [u8; 3] = [30; 3];
    const PLACE: ScreenGeom = ScreenGeom { x: 40, y: 80, width: 640, height: 480 };

    /// A window on which a test draws.
    #[derive(Clone)]
    struct Page(Vec<u8>);

    impl Page {
        fn new(ground: [u8; 3]) -> Page {
            let mut page = Page(vec![255; (PLACE.width * PLACE.height * 4) as usize]);
            page.fill((0, 0, 640, 480), ground);
            page
        }

        fn fill(&mut self, (x, y, w, h): (usize, usize, usize, usize), color: [u8; 3]) -> &mut Page {
            for at in (y..y + h).flat_map(|y| (x..x + w).map(move |x| (y * 640 + x) * 4)) {
                self.0[at..at + 3].copy_from_slice(&color);
            }
            self
        }

        /// Something like words: letters of strokes that depend on `seed`, so many points tall.
        fn words(
            &mut self,
            (x, y): (usize, usize),
            letters: usize,
            tall: usize,
            seed: usize,
            color: [u8; 3],
        ) -> &mut Page {
            for i in 0..letters {
                let (at, kind) = (x + i * tall * 3 / 4, (seed * 31 + i * 17 + (seed + i) * (seed + 3 * i)) % 7);
                let thin = (tall / 7).max(1);
                self.fill((at, y, thin, tall), color);
                if kind % 2 == 0 {
                    self.fill((at, y, tall / 2, thin), color);
                }
                if kind % 3 == 0 {
                    self.fill((at, y + tall / 2, tall / 2, thin), color);
                }
                if kind > 3 {
                    self.fill((at + tall / 2, y + tall / 3, thin, tall * 2 / 3), color);
                }
            }
            self
        }

        fn look(&self) -> Scene {
            self.sized(1.0)
        }

        fn sized(&self, scale: f64) -> Scene {
            let (w, h) = ((640.0 * scale) as u32, (480.0 * scale) as u32);
            let mut rgba = Vec::new();
            let mut resizer = fast_image_resize::Resizer::new();
            crate::encode::resize_rgba(&mut resizer, (640, 480, &self.0), (w, h), &mut rgba).unwrap();
            let frame = Frame { seq: 0, width: w, height: h, rgba, tiles: Arc::from([]), screen: PLACE };
            Scene::of(&frame, (0.0, 0.0)).unwrap()
        }
    }

    /// Fifteen lines, each with other words.
    fn list(first: usize) -> Page {
        let mut page = Page::new(WHITE);
        (0..15).for_each(|i| {
            page.words((40, 20 + i * 30), 30, 14, first + i, BLACK);
        });
        page
    }

    const ALL: Rect = Rect { x: 0.0, y: 0.0, w: 1e4, h: 1e4 };
    const LINE_5: Point = (40.0 + 120.0, 80.0 + 177.0);

    fn differs(was: &Page, now: &Page, at: Point) -> bool {
        was.look().has_other(&now.look(), at, Strict::Same, || true)
    }

    fn moved(was: &Page, now: &Page) -> bool {
        let area = Rect { x: 40.0, y: 80.0, w: 600.0, h: 400.0 };
        was.look().has_moved(&now.look(), &area, Strict::Same, &Others::new()).is_some()
    }

    /// Fifteen rows with a word in most cells, and thick lines around every third row and between the columns. These rows are
    /// marked, and `first` tells which words stand in them.
    fn table(marked: Range<usize>, first: usize) -> Page {
        let mut page = Page::new(WHITE);
        (0..6).for_each(|i| _ = page.fill((20, 8 + i * 90, 600, 2), BLACK).fill((20 + i * 120, 8, 2, 452), BLACK));
        page.fill((20, 8 + marked.start * 30, 602, marked.len() * 30), [10, 96, 255]);
        for (row, col) in
            (0..15).flat_map(|row| (0..5).map(move |col| (row, col))).filter(|(row, col)| (row + col) % 4 > 0)
        {
            let (seed, color) = if marked.contains(&row) { (first, WHITE) } else { (0, BLACK) };
            page.words((32 + col * 120, 16 + row * 30), 8, 14, seed + row * 5 + col, color);
        }
        page
    }

    #[test]
    fn the_lines_of_a_table_vanish_where_a_row_is_marked_and_that_is_nothing_new() {
        let plain = table(0..0, 0).look();
        // A few blocks do look different: at the edge of what is marked, and where a line runs close to the letters.
        for rows in [4..5, 3..9, 0..15] {
            let now = table(rows.clone(), 0).look();
            for others in [plain.others(&now, Strict::Moving), now.others(&plain, Strict::Moving)] {
                assert!(!is_much(&others), "{rows:?}: {others:?}");
            }
        }
        assert!(is_much(&plain.others(&table(3..9, 40).look(), Strict::Moving)), "other words");
        let mut empty = table(3..9, 0);
        empty.fill((22, 100, 598, 176), WHITE);
        assert!(is_much(&plain.others(&empty.look(), Strict::Moving)), "no words");
    }

    #[test]
    fn a_marked_row_is_the_same_as_before_and_another_text_is_not() {
        let (plain, mut marked) = (list(0), list(0));
        // A row in the colour of the system, with its letters in white, and a soft tint across a column.
        marked.fill((0, 162, 640, 30), [10, 96, 255]).words((40, 170), 30, 14, 5, WHITE);
        assert!(!differs(&plain, &marked, LINE_5) && !moved(&plain, &marked));
        assert!(plain.look().others(&marked.look(), Strict::Same).is_empty());
        let other = list(1);
        assert!(differs(&plain, &other, LINE_5) && moved(&plain, &other), "one line further");
        assert!(
            plain.look().others(&plain.sized(0.7), Strict::Screen).is_empty(),
            "the same page in a smaller picture"
        );
        assert!(
            plain
                .sized(0.7)
                .has_moved(
                    &other.look(),
                    &Rect { x: 40.0, y: 80.0, w: 600.0, h: 400.0 },
                    Strict::Screen,
                    &Others::new()
                )
                .is_some()
        );
    }

    #[test]
    fn a_line_that_blinks_and_a_frame_that_lights_up_are_no_other_look_and_a_small_digit_is_one() {
        let empty = Page::new(WHITE);
        let at = (40.0 + 200.0, 80.0 + 200.0);
        let (mut blinks, mut framed, mut digit) = (empty.clone(), empty.clone(), empty.clone());
        blinks.fill((200, 191, 1, 18), BLACK);
        let blue = [26, 115, 232];
        for side in [(100, 186, 200, 2), (100, 212, 200, 2), (100, 186, 2, 28), (298, 186, 2, 28)] {
            framed.fill(side, blue);
        }
        digit.words((196, 194), 1, 12, 4, BLACK);
        assert!(!differs(&empty, &blinks, at) && !differs(&empty, &framed, at));
        let shows = |page: &Page| empty.look().has_other(&page.look(), at, Strict::Same, || false);
        assert!(shows(&digit) && shows(&blinks) && !shows(&framed));
    }

    #[test]
    fn a_clock_a_sum_and_a_note_at_the_edge_are_little_and_a_message_is_much() {
        let page = list(0);
        let change = |f: &dyn Fn(&mut Page)| {
            let mut page = page.clone();
            f(&mut page);
            page
        };
        let clock = change(&|page| {
            page.fill((560, 0, 80, 18), WHITE).words((560, 2), 6, 14, 9, BLACK);
        });
        let sum = change(&|page| {
            page.words((500, 440), 8, 20, 3, BLACK);
        });
        let note = change(&|page| {
            page.fill((420, 430, 220, 50), [50; 3]).words((440, 448), 18, 14, 8, WHITE);
        });
        let bar = change(&|page| {
            page.fill((630, 10, 6, 440), [120; 3]);
        });
        for little in [clock, sum, note, bar] {
            assert!(!moved(&page, &little));
        }
        let message = change(&|page| {
            page.fill((180, 120, 300, 240), WHITE).words((230, 150), 12, 20, 7, BLACK);
            page.words((200, 200), 24, 14, 8, BLACK).words((200, 225), 20, 14, 9, BLACK);
            page.fill((200, 270, 260, 44), blue()).words((280, 285), 10, 14, 6, WHITE);
        });
        assert!(moved(&page, &message));
        assert!(is_much(&page.look().others(&message.look(), Strict::Moving)));
    }

    fn blue() -> [u8; 3] {
        [90, 123, 192]
    }

    #[test]
    fn red_letters_and_frames_count_and_waves_pink_orange_and_what_was_red_before_do_not() {
        let page = list(0);
        let red = [217, 48, 37];
        let with = |f: &dyn Fn(&mut Page)| {
            let mut page = page.clone();
            f(&mut page);
            page.look()
        };
        let was = page.look();
        let turns = |now: &Scene| was.turns_red(now, &was, &ALL, None).is_some();
        let error = with(&|page| {
            page.words((400, 300), 12, 12, 5, red);
        });
        assert!(turns(&error));
        assert!(
            error.turns_red(&error, &error, &ALL, None).or(was.turns_red(&error, &error, &ALL, None)).is_none(),
            "it was there before"
        );
        let framed = with(&|page| {
            for side in [(380, 290, 200, 2), (380, 328, 200, 2), (380, 290, 2, 40), (578, 290, 2, 40)] {
                page.fill(side, red);
            }
        });
        assert!(turns(&framed));
        // The wave under a misspelt word, four points high.
        let wave = with(&|page| {
            (0..40).for_each(|i| {
                page.fill((400 + i * 3, 316 + i % 3, 3, 2), [255, 0, 0]);
            })
        });
        let pink = with(&|page| {
            page.fill((400, 280, 55, 55), [247, 207, 214]);
        });
        let orange = with(&|page| {
            page.words((400, 300), 12, 12, 5, [245, 158, 11]);
        });
        let closes = with(&|page| {
            page.fill((10, 10, 12, 12), [255, 95, 87]);
        });
        assert!(!turns(&wave) && !turns(&pink) && !turns(&orange) && !turns(&closes));
        // A red frame that goes on with the chosen cell only moves.
        let further = with(&|page| {
            for side in [(80, 390, 200, 2), (80, 428, 200, 2), (80, 390, 2, 40), (278, 390, 2, 40)] {
                page.fill(side, red);
            }
        });
        assert!(framed.turns_red(&further, &framed, &ALL, None).is_none());
        assert!(was.turns_red(&further, &framed, &ALL, None).is_some());
        // Where a text has just gone in, every bit more counts, although something red is beside it.
        let part = Rect { x: 440.0, y: 370.0, w: 100.0, h: 40.0 };
        let digit = with(&|page| {
            page.words((400, 300), 12, 12, 5, red).words((470, 314), 2, 10, 2, red);
        });
        assert!(error.turns_red(&digit, &error, &ALL, None).is_none());
        assert!(error.turns_red(&digit, &error, &ALL, Some(&part)).is_some());
    }

    #[test]
    fn today_in_a_calendar_is_no_news_when_its_red_circle_turns_into_red_letters_and_back() {
        let red = [255, 59, 48];
        let days = || {
            let mut page = Page::new(WHITE);
            (0..35).filter(|day| *day != 17).for_each(|day| {
                page.words((60 + day % 7 * 80, 60 + day / 7 * 70), 2, 13, day, BLACK);
            });
            page
        };
        let circle = |page: &mut Page, (x, y): (i32, i32)| {
            for (across, down) in (-13..=13).flat_map(|x| (-13..=13).map(move |y| (x, y))) {
                if across * across + down * down <= 169 {
                    page.fill(((x + across) as usize, (y + down) as usize, 1, 1), red);
                }
            }
        };
        let (mut chosen, mut plain, mut moved, mut error, mut beside) = (days(), days(), days(), days(), days());
        circle(&mut chosen, (309, 206));
        chosen.words((300, 200), 2, 13, 17, WHITE);
        plain.words((300, 200), 2, 13, 17, red);
        moved.words((460, 200), 2, 13, 17, red);
        error.words((400, 200), 14, 13, 5, red);
        circle(&mut beside, (309, 206));
        beside.words((330, 200), 4, 13, 5, red);
        let turns = |was: &Page, now: &Page| was.look().turns_red(&now.look(), &was.look(), &ALL, None).is_some();
        assert!(!turns(&chosen, &plain), "another day is chosen");
        assert!(!turns(&plain, &chosen), "today is chosen again");
        assert!(!turns(&chosen, &moved), "today went on in its row");
        assert!(turns(&chosen, &error), "a message in the same row is longer than today was");
        assert!(turns(&chosen, &beside), "something red beside a surface that stays");
        assert!(turns(&days(), &plain));
    }

    #[test]
    fn letters_from_red_to_pink_count_and_buttons_that_light_up_do_not() {
        let page = list(0);
        let was = page.look();
        let turns = |f: &dyn Fn(&mut Page)| {
            let mut page = page.clone();
            f(&mut page);
            was.turns_red(&page.look(), &was, &ALL, None).is_some()
        };
        let letters = |color| {
            turns(&|page| {
                page.words((400, 300), 12, 12, 5, color);
            })
        };
        for color in [[216, 27, 96], [194, 24, 91], [225, 29, 72], [139, 0, 0], [220, 38, 38], [242, 139, 130]] {
            assert!(letters(color), "{color:?}");
        }
        for color in [[180, 83, 9], [234, 88, 12], [245, 158, 11]] {
            assert!(!letters(color), "{color:?}");
        }
        for color in [[234, 88, 12], [255, 87, 34], [255, 0, 0], [230, 0, 35], [217, 119, 87], [220, 38, 38]] {
            let button = turns(&|page| {
                page.fill((480, 430, 110, 34), color).words((495, 440), 8, 12, 3, WHITE);
            });
            assert!(!button, "{color:?}");
        }
    }

    /// A form with a value in each line and an empty field below them.
    fn form(values: [usize; 5], letters: usize) -> Scene {
        let mut page = Page::new(WHITE);
        for (i, value) in values.into_iter().enumerate() {
            page.words((60, 40 + i * 50), 8, 14, i, BLACK).words((220, 40 + i * 50), letters, 14, value + 20, BLACK);
        }
        page.words((60, 320), 8, 14, 9, BLACK);
        for side in [(215, 310, 300, 1), (215, 340, 300, 1), (215, 310, 1, 30), (515, 310, 1, 30)] {
            page.fill(side, [150; 3]);
        }
        page.look()
    }

    #[test]
    fn the_next_record_and_the_next_row_are_other_ones_although_they_look_alike() {
        let at = (40.0 + 250.0, 80.0 + 325.0);
        let area = Rect { x: at.0 - 300.0, y: at.1 - 200.0, w: 600.0, h: 400.0 };
        let is_other = |was: &Scene, now: &Scene| was.has_moved(now, &area, Strict::Same, &Others::new()).is_some();
        for letters in [5, 8, 12, 16, 24] {
            let was = form([1, 2, 3, 4, 5], letters);
            assert!(is_other(&was, &form([6, 7, 8, 9, 10], letters)), "{letters} letters");
            assert!(!is_other(&was, &form([1, 2, 3, 4, 5], letters)));
        }
        let table = |first: usize, letters: usize| {
            let mut page = Page::new(WHITE);
            for i in 0..15 {
                page.fill((0, 10 + i * 30, 640, 1), [200; 3]).words((20, 18 + i * 30), letters, 14, first + i, BLACK);
            }
            page.look()
        };
        for letters in [2, 4, 6, 8, 12] {
            assert!(is_other(&table(0, letters), &table(1, letters)), "{letters} letters");
        }
    }

    #[test]
    fn a_typed_letter_shows_and_the_colour_of_a_chosen_cell_does_not() {
        let mut grid = Page::new(WHITE);
        (0..16).for_each(|i| {
            grid.fill((i * 40, 0, 1, 480), [191, 198, 212]);
        });
        (0..12).for_each(|i| {
            grid.fill((0, i * 40, 640, 1), [191, 198, 212]);
        });
        let mut chosen = grid.clone();
        for (x, y) in (201..240).flat_map(|x| (201..240).map(move |y| (x, y))) {
            chosen.fill((x, y, 1, 1), [187, 222, 251]);
        }
        let mut typed = chosen.clone();
        typed.words((216, 213), 1, 12, 1, BLACK);
        let cell = Rect { x: 40.0 + 180.0, y: 80.0 + 200.0, w: 80.0, h: 40.0 };
        let (was, chosen, typed) = (grid.look(), chosen.look(), typed.look());
        assert!(!was.shows_more(&chosen, &cell) && was.shows_more(&typed, &cell));
        assert!(chosen.rests(&chosen, &cell) && !chosen.rests(&typed, &cell));
    }

    #[test]
    fn what_was_learned_and_what_nobody_has_seen_is_no_other_look() {
        let (was, now) = (list(0).look(), list(1).look());
        let line = Rect { x: 40.0, y: 240.0, w: 640.0, h: 40.0 };
        let differs = |scene: &Scene| scene.has_other(&now, LINE_5, Strict::Same, || true);
        let (mut learned, mut forgotten) = (was.clone(), was.clone());
        learned.learn(&now, &line);
        forgotten.forget(&line);
        assert!(differs(&was) && !differs(&learned) && !differs(&forgotten));
        assert!(
            learned.has_moved(&now, &line, Strict::Same, &Others::new()).is_some(),
            "the other lines are not known"
        );
    }

    #[test]
    fn a_box_that_has_left_is_known_by_what_goes_on_in_its_place() {
        let page = list(0);
        let with = |f: &dyn Fn(&mut Page)| {
            let mut page = page.clone();
            f(&mut page);
            page.look()
        };
        let plain = page.look();
        let banner = with(&|page| {
            page.fill((100, 200, 400, 44), blue()).words((150, 214), 24, 14, 3, WHITE);
        });
        let [(cols, rows)] = &banner.uncovered(&plain)[..] else { panic!("{:?}", banner.uncovered(&plain)) };
        // Counted from the corner of the desktop, on which the window lies at 40, 80.
        assert!((cols.start - 17).abs() <= 1 && (cols.end - 68).abs() <= 1, "{cols:?}");
        assert!((rows.start - 35).abs() <= 1 && (rows.end - 41).abs() <= 1, "{rows:?}");
        let under = (40.0 + 300.0, 80.0 + 222.0);
        assert!(plain.is_in(under, &(cols.clone(), rows.clone())));
        // It has come, it is another one, a small one was no box, and another page has none.
        assert!(plain.uncovered(&banner).is_empty());
        let another = with(&|page| {
            page.fill((100, 200, 400, 44), [30, 120, 60]).words((150, 214), 24, 14, 5, WHITE);
        });
        assert!(banner.uncovered(&another).is_empty());
        let button = with(&|page| {
            page.fill((100, 200, 60, 30), blue());
        });
        assert!(button.uncovered(&plain).is_empty());
        let mut dark = Page::new([40; 3]);
        dark.words((40, 200), 30, 14, 3, WHITE);
        assert!(banner.uncovered(&dark.look()).is_empty() && plain.uncovered(&dark.look()).is_empty());
        assert!(plain.goes_dark(&dark.look()));
        assert!(!plain.goes_dark(&banner));
        assert!(!dark.look().goes_dark(&plain));
    }

    #[test]
    fn a_row_that_was_marked_has_covered_nothing_and_a_banner_has_no_field_also_in_a_small_picture() {
        let with = |f: &dyn Fn(&mut Page)| {
            let mut page = list(0);
            (0..12).for_each(|line| _ = page.fill((20, 160 + line * 20, 600, 1), [170, 180, 200]));
            f(&mut page);
            page
        };
        let plain = with(&|_| {});
        let at = (40.0 + 300.0, 80.0 + 222.0);
        for scale in [0.55, 0.66, 0.8, 1.0] {
            let left = |was: &Page| was.sized(scale).uncovered(&plain.sized(scale));
            let had_field = |was: &Page| {
                let parts = left(was);
                let [part] = &parts[..] else { panic!("{scale}: {parts:?}") };
                was.sized(scale).had_field(&plain.sized(scale), at, Some(part))
            };
            // Its words are small and bold, so in a small picture they run into each other.
            assert!(!had_field(&with(&|page| {
                page.fill((100, 200, 400, 44), blue()).words((140, 217), 45, 9, 3, WHITE).words(
                    (141, 217),
                    45,
                    9,
                    3,
                    WHITE,
                );
            })));
            let message =
                |page: &mut Page| _ = page.fill((100, 140, 400, 160), blue()).words((120, 160), 24, 14, 3, WHITE);
            assert!(had_field(&with(&|page| {
                message(page);
                page.fill((130, 204, 340, 36), WHITE).fill((131, 205, 338, 34), blue());
            })));
            assert!(had_field(&with(&|page| {
                message(page);
                page.fill((130, 204, 340, 36), [100, 140, 220]);
            })));
        }
        // The same words, white on blue, and then as on the rest of the page.
        let mut marked = Page::new(WHITE);
        let mut left = marked.clone();
        marked.fill((40, 200, 500, 32), blue()).words((60, 209), 30, 14, 3, WHITE);
        left.words((60, 209), 30, 14, 3, BLACK);
        assert!(marked.look().uncovered(&left.look()).is_empty());
    }

    #[test]
    fn words_are_wide_and_a_face_a_badge_and_scraps_of_paper_are_not() {
        let page = Page::new(WHITE);
        let red = [217, 48, 37];
        let has_words = |f: &dyn Fn(&mut Page)| {
            let mut now = page.clone();
            f(&mut now);
            let (was, now) = (page.look(), now.look());
            was.turns_red(&now, &was, &ALL, None).expect("it is red").has_words()
        };
        for (letters, tall) in [(6, 12), (12, 14), (30, 14), (6, 30)] {
            assert!(
                has_words(&|page| {
                    page.words((60, 300), letters, tall, 5, red);
                }),
                "{letters} letters, {tall} points tall"
            );
        }
        assert!(has_words(&|page| {
            for side in [(80, 390, 200, 2), (80, 428, 200, 2), (80, 390, 2, 40), (278, 390, 2, 40)] {
                page.fill(side, red);
            }
        }));
        // A message in four lines, in a frame that is nearly as tall as it is wide.
        assert!(has_words(&|page| {
            for side in [(80, 200, 130, 2), (80, 308, 130, 2), (80, 200, 2, 110), (208, 200, 2, 110)] {
                page.fill(side, red);
            }
            (0..4).for_each(|line| _ = page.words((90, 212 + line * 24), 10, 12, 5 + line, red));
        }));
        assert!(!has_words(&|page| {
            page.words((300, 300), 1, 24, 5, red);
        }));
        assert!(!has_words(&|page| {
            page.fill((300, 300, 18, 8), red);
        }));
        assert!(!has_words(&|page| {
            (0..40).for_each(|i| _ = page.fill((60 + i * 197 % 500, 40 + i * 131 % 380, 7, 7), red));
        }));
    }

    #[test]
    fn a_picture_that_nobody_can_read_shows_nothing() {
        let frame = |width, height, pixels| {
            let rgba = vec![255; pixels];
            Scene::of(&Frame { seq: 0, width, height, rgba, tiles: Arc::from([]), screen: PLACE }, (0.0, 0.0))
        };
        assert!(frame(64, 48, 64 * 48 * 4).is_none() && frame(640, 480, 0).is_none() && frame(0, 0, 0).is_none());
        assert!(frame(640, 480, 640 * 480 * 4).is_some());
    }

    /// Run: cargo test --release how_long_a_look -- --ignored --nocapture
    #[test]
    #[ignore = "measures"]
    fn how_long_a_look_takes() {
        let (w, h) = (1280u32, 800u32);
        let rgba: Vec<u8> = (0..w * h).flat_map(|i| [(i * 7 % 251) as u8, (i / w * 5) as u8, 90, 255]).collect();
        let screen = ScreenGeom { x: 0, y: 0, width: 1920, height: 1200 };
        let frame = Frame { seq: 0, width: w, height: h, rgba, tiles: Arc::from([]), screen };
        let began = std::time::Instant::now();
        let scenes: Vec<_> = (0..50).filter_map(|_| Scene::of(&frame, (0.0, 0.0))).collect();
        let took = began.elapsed() / 50;
        let began = std::time::Instant::now();
        let others: usize = scenes.windows(2).map(|two| two[0].others(&two[1], Strict::Moving).len()).sum();
        let compared = began.elapsed() / 49;
        let began = std::time::Instant::now();
        let left: usize = scenes.windows(2).map(|two| two[0].uncovered(&two[1]).len()).sum();
        println!("what has left {:?} ({left})", began.elapsed() / 49);
        let bytes = scenes[0].ink.len() + scenes[0].red.len();
        println!("a look {took:?}, comparing two {compared:?} ({others}), {} KB", bytes / 1024);
    }
}
