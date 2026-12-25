//! The pixels of a screen as Windows hands them out: a turned display comes as if it were not turned, and the pointer
//! comes beside the picture.

/// How a display is turned.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Turn {
    #[default]
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

impl Turn {
    /// The size that a person sees, for a picture of this size, and the other way round.
    pub fn size(self, (w, h): (u32, u32)) -> (u32, u32) {
        if matches!(self, Turn::Quarter | Turn::ThreeQuarters) { (h, w) } else { (w, h) }
    }

    /// Where in a picture of this size the pixel lies that a person sees at `x`, `y`.
    pub fn source(self, (x, y): (u32, u32), (w, h): (u32, u32)) -> (u32, u32) {
        match self {
            Turn::None => (x, y),
            Turn::Quarter => (y, h - 1 - x),
            Turn::Half => (w - 1 - x, h - 1 - y),
            Turn::ThreeQuarters => (w - 1 - y, x),
        }
    }
}

/// The picture as a person sees it, in RGBA. It comes in BGRA, `size` large, with its rows `stride` bytes apart.
pub fn upright(turn: Turn, size: (u32, u32), stride: usize, from: &[u8], raw: &mut Vec<u8>) {
    let seen = turn.size(size);
    let row = seen.0 as usize * 4;
    raw.resize(row * seen.1 as usize, 0);
    for (y, to) in raw.chunks_exact_mut(row.max(1)).enumerate() {
        let to = to.as_chunks_mut::<4>().0;
        if turn == Turn::None {
            let line = from[y * stride..][..row].as_chunks::<4>().0;
            to.iter_mut().zip(line).for_each(|(to, [b, g, r, _])| *to = [*r, *g, *b, 255]);
            continue;
        }
        for (x, to) in to.iter_mut().enumerate() {
            let (sx, sy) = turn.source((x as u32, y as u32), size);
            let at = sy as usize * stride + sx as usize * 4;
            *to = [from[at + 2], from[at + 1], from[at], 255];
        }
    }
}

/// The other way round: what a person sees, in RGBA, as Windows would hand it out.
pub fn as_handed_out(turn: Turn, seen: (u32, u32), from: &[u8]) -> Vec<u8> {
    let size = turn.size(seen);
    let mut out = vec![255u8; size.0 as usize * size.1 as usize * 4];
    for (i, pixel) in from.as_chunks::<4>().0.iter().enumerate() {
        let i = i as u32;
        let (x, y) = turn.source((i % seen.0, i / seen.0), size);
        let at = (y * size.0 + x) as usize * 4;
        out[at..at + 3].copy_from_slice(&[pixel[2], pixel[1], pixel[0]]);
    }
    out
}

/// What the pointer does to one pixel under it. Colours are in the order blue, green, red.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ink {
    Nothing,
    /// Lies over it, as thick as the last number says.
    Over([u8; 4]),
    /// Turns its colour round, so that it can be seen on everything, like the one in a text.
    Flip([u8; 3]),
}

/// How the pointer looks.
pub struct Pointer {
    size: (u32, u32),
    ink: Vec<Ink>,
}

/// A part of a picture: from the left, from the top, its width and its height.
pub type Area = (u32, u32, u32, u32);

impl Pointer {
    /// From the bytes that Windows gives. `kind` is its number for one of the three ways in which they are written.
    pub fn read(kind: i32, (w, h): (u32, u32), pitch: usize, bytes: &[u8]) -> Option<Pointer> {
        const TWO_MASKS: i32 = 1;
        const COLOUR: i32 = 2;
        const COLOUR_AND_MASK: i32 = 4;
        // The two masks lie one above the other.
        let size = if kind == TWO_MASKS { (w, h / 2) } else { (w, h) };
        let mut ink = Vec::with_capacity(size.0 as usize * size.1 as usize);
        for y in 0..size.1 as usize {
            for x in 0..size.0 as usize {
                ink.push(if kind == TWO_MASKS {
                    let bit = |y: usize| Some(bytes.get(y * pitch + x / 8)? >> (7 - x % 8) & 1 == 1);
                    match (bit(y)?, bit(y + size.1 as usize)?) {
                        (false, false) => Ink::Over([0, 0, 0, 255]),
                        (false, true) => Ink::Over([255; 4]),
                        (true, false) => Ink::Nothing,
                        (true, true) => Ink::Flip([255; 3]),
                    }
                } else {
                    let [b, g, r, a] = *bytes.get(y * pitch + x * 4..)?.first_chunk::<4>()?;
                    match (kind, a) {
                        (COLOUR, 0) => Ink::Nothing,
                        (COLOUR, a) => Ink::Over([b, g, r, a]),
                        (COLOUR_AND_MASK, 0) => Ink::Over([b, g, r, 255]),
                        (COLOUR_AND_MASK, _) if [b, g, r] == [0; 3] => Ink::Nothing,
                        (COLOUR_AND_MASK, _) => Ink::Flip([b, g, r]),
                        _ => return None,
                    }
                });
            }
        }
        Some(Pointer { size, ink })
    }

    /// The part of the picture that changes when the pointer lies at `at` of what a person sees.
    pub fn covers(&self, at: (i32, i32), turn: Turn, size: (u32, u32)) -> Option<Area> {
        let (from, to) = self.seen(at, turn.size(size))?;
        let (a, b) = (turn.source(from, size), turn.source((to.0 - 1, to.1 - 1), size));
        let (left, top) = (a.0.min(b.0), a.1.min(b.1));
        Some((left, top, a.0.max(b.0) - left + 1, a.1.max(b.1) - top + 1))
    }

    /// The part of the pointer that is on the screen: its first corner, and the one behind its last.
    fn seen(&self, at: (i32, i32), seen: (u32, u32)) -> Option<((u32, u32), (u32, u32))> {
        let along = |at: i32, length: u32, room: u32| {
            let from = at.max(0) as u32;
            let to = (i64::from(at) + i64::from(length)).clamp(0, i64::from(room)) as u32;
            (from < to).then_some((from, to))
        };
        let ((left, right), (top, bottom)) = (along(at.0, self.size.0, seen.0)?, along(at.1, self.size.1, seen.1)?);
        Some(((left, top), (right, bottom)))
    }

    /// Draw it onto the pixels of `area`, which `covers` gave and which lie close together in BGRA.
    pub fn draw(&self, at: (i32, i32), turn: Turn, size: (u32, u32), area: Area, pixels: &mut [u8]) {
        let Some((from, to)) = self.seen(at, turn.size(size)) else { return };
        for y in from.1..to.1 {
            for x in from.0..to.0 {
                let own = ((y as i32 - at.1) as u32 * self.size.0 + (x as i32 - at.0) as u32) as usize;
                let (px, py) = turn.source((x, y), size);
                let place = ((py - area.1) * area.2 + px - area.0) as usize * 4;
                let Some(under) = pixels.get_mut(place..place + 3) else { continue };
                match self.ink[own] {
                    Ink::Nothing => {}
                    Ink::Over([b, g, r, a]) => {
                        let mix = |new: u8, old: u8| {
                            let a = u32::from(a);
                            ((u32::from(new) * a + u32::from(old) * (255 - a) + 127) / 255) as u8
                        };
                        under.iter_mut().zip([b, g, r]).for_each(|(old, new)| *old = mix(new, *old));
                    }
                    Ink::Flip(with) => under.iter_mut().zip(with).for_each(|(old, with)| *old ^= with),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TURNS: [Turn; 4] = [Turn::None, Turn::Quarter, Turn::Half, Turn::ThreeQuarters];

    /// Six pixels that say their number in blue, two wide and three high.
    fn six() -> Vec<u8> {
        (0..6).flat_map(|n| [n, 0, 0, 255]).collect()
    }

    fn numbers(raw: &[u8]) -> Vec<u8> {
        raw.as_chunks::<4>().0.iter().map(|[r, _, b, _]| r + b).collect()
    }

    #[test]
    fn a_turned_display_is_shown_as_a_person_sees_it() {
        let shown = |turn| {
            let mut raw = Vec::new();
            upright(turn, (2, 3), 8, &six(), &mut raw);
            numbers(&raw)
        };
        assert_eq!(shown(Turn::None), [0, 1, 2, 3, 4, 5]);
        assert_eq!(shown(Turn::Quarter), [4, 2, 0, 5, 3, 1]);
        assert_eq!(shown(Turn::Half), [5, 4, 3, 2, 1, 0]);
        assert_eq!(shown(Turn::ThreeQuarters), [1, 3, 5, 0, 2, 4]);
        assert_eq!((Turn::Quarter.size((2, 3)), Turn::Half.size((2, 3))), ((3, 2), (2, 3)));
    }

    #[test]
    fn a_picture_that_was_taken_another_way_fits_in_among_the_others() {
        for turn in TURNS {
            let mut raw = Vec::new();
            upright(turn, (2, 3), 8, &six(), &mut raw);
            assert_eq!(as_handed_out(turn, turn.size((2, 3)), &raw), six(), "{turn:?}");
        }
    }

    #[test]
    fn rows_with_room_at_their_end_are_read_without_it() {
        let padded: Vec<u8> = six().chunks(8).flat_map(|row| [row, &[9; 4]].concat()).collect();
        let mut raw = Vec::new();
        upright(Turn::None, (2, 3), 12, &padded, &mut raw);
        assert_eq!(numbers(&raw), [0, 1, 2, 3, 4, 5]);
    }

    /// What becomes of a grey picture under a pointer.
    fn drawn(pointer: &Pointer, at: (i32, i32), turn: Turn, size: (u32, u32)) -> Vec<[u8; 3]> {
        let mut screen = vec![100u8; (size.0 * size.1 * 4) as usize];
        if let Some(area) = pointer.covers(at, turn, size) {
            let (x, y, w, h) = area;
            let rows = move || (y..y + h).map(move |y| ((y * size.0 + x) * 4) as usize);
            let mut part: Vec<u8> = rows().flat_map(|row| screen[row..row + w as usize * 4].to_vec()).collect();
            pointer.draw(at, turn, size, area, &mut part);
            for (row, new) in rows().zip(part.chunks((w * 4) as usize)) {
                screen[row..row + new.len()].copy_from_slice(new);
            }
        }
        let mut raw = Vec::new();
        upright(turn, size, size.0 as usize * 4, &screen, &mut raw);
        raw.as_chunks::<4>().0.iter().map(|[r, g, b, _]| [*r, *g, *b]).collect()
    }

    const GREY: [u8; 3] = [100; 3];

    #[test]
    fn the_pointer_is_drawn_in_each_of_the_ways_that_windows_writes_it() {
        // Four pixels side by side: black, white, nothing, and the opposite of what is there.
        let masks = Pointer::read(1, (4, 2), 1, &[0b0011_0000, 0b0101_0000]).unwrap();
        assert_eq!(drawn(&masks, (0, 0), Turn::None, (4, 1)), [[0; 3], [255; 3], GREY, [155; 3]]);
        // Red, half of it, and nothing.
        let colour = Pointer::read(2, (3, 1), 12, &[0, 0, 255, 255, 0, 0, 255, 128, 9, 9, 9, 0]).unwrap();
        assert_eq!(drawn(&colour, (0, 0), Turn::None, (3, 1)), [[255, 0, 0], [178, 50, 50], GREY]);
        let masked = Pointer::read(4, (3, 1), 12, &[0, 0, 255, 0, 255, 255, 255, 255, 0, 0, 0, 255]).unwrap();
        assert_eq!(drawn(&masked, (0, 0), Turn::None, (3, 1)), [[255, 0, 0], [155; 3], GREY]);
        assert!(Pointer::read(2, (3, 1), 12, &[0; 11]).is_none(), "cut off");
        assert!(Pointer::read(3, (1, 1), 4, &[0; 4]).is_none(), "written in a way that nobody knows");
    }

    #[test]
    fn a_pointer_at_the_edge_is_cut_off_there_and_one_outside_is_not_drawn() {
        let white = Pointer::read(2, (2, 2), 8, &[255; 16]).unwrap();
        let on = |at| -> Vec<usize> {
            let screen = drawn(&white, at, Turn::None, (3, 3));
            (0..9).filter(|i| screen[*i] != GREY).collect()
        };
        assert_eq!(on((1, 1)), [4, 5, 7, 8]);
        assert_eq!((on((-1, -1)), on((2, 2))), (vec![0], vec![8]));
        assert_eq!((on((-2, 0)), on((3, 0)), on((0, i32::MAX))), (vec![], vec![], vec![]));
    }

    #[test]
    fn the_pointer_stands_upright_on_a_turned_display() {
        // Red on the left and blue on the right.
        let two = Pointer::read(2, (2, 1), 8, &[0, 0, 255, 255, 255, 0, 0, 255]).unwrap();
        for turn in TURNS {
            let (w, h) = turn.size((4, 3));
            let screen = drawn(&two, (1, 2), turn, (4, 3));
            let at = |x: u32, y: u32| screen[(y * w + x) as usize];
            assert_eq!((at(1, 2), at(2, 2)), ([255, 0, 0], [0, 0, 255]), "{turn:?} of {w}x{h}");
            assert_eq!(screen.iter().filter(|pixel| **pixel != GREY).count(), 2, "{turn:?}");
        }
    }
}
