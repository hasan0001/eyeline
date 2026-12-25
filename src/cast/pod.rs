//! What is said to PipeWire about pictures, and what it answers, in the form that it has for that: every value with its
//! length and its kind in front, and room after it up to a multiple of eight bytes.

/// The numbers that PipeWire has for kinds of values and for what a picture is like.
mod is {
    pub const ID: u32 = 3;
    pub const RECTANGLE: u32 = 10;
    pub const FRACTION: u32 = 11;
    pub const OBJECT: u32 = 15;
    pub const CHOICE: u32 = 19;

    pub const FORMAT: u32 = 0x40003;
    pub const OFFER: u32 = 3;

    pub const MEDIA: u32 = 1;
    pub const SORT: u32 = 2;
    pub const PIXELS: u32 = 0x20001;
    pub const SIZE: u32 = 0x20003;
    pub const RATE: u32 = 0x20004;
    pub const MOST: u32 = 0x20005;

    pub const VIDEO: u32 = 2;
    pub const RAW: u32 = 1;

    pub const RANGE: u32 = 1;
    pub const ONE_OF: u32 = 3;
}

/// In which order the colours of a pixel lie, by PipeWire's numbers. Each pixel has four bytes.
pub const BGRX: u32 = 8;
pub const BGRA: u32 = 12;
pub const RGBX: u32 = 7;
pub const RGBA: u32 = 11;

/// What the pictures are like that come.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Format {
    pub pixels: u32,
    pub size: (u32, u32),
}

impl Format {
    /// Whether blue comes first.
    pub fn is_blue_first(self) -> Option<bool> {
        match self.pixels {
            BGRX | BGRA => Some(true),
            RGBX | RGBA => Some(false),
            _ => None,
        }
    }
}

struct Writer(Vec<u8>);

impl Writer {
    fn numbers(&mut self, numbers: &[u32]) {
        numbers.iter().for_each(|n| self.0.extend(n.to_ne_bytes()));
    }

    /// One thing that is said, with its value.
    fn say(&mut self, what: u32, kind: u32, value: &[u32]) {
        self.numbers(&[what, 0, value.len() as u32 * 4, kind]);
        self.numbers(value);
        self.0.resize(self.0.len().next_multiple_of(8), 0);
    }

    /// The same with more than one value that is good. The first of them is the one that is liked best.
    fn offer(&mut self, what: u32, how: u32, kind: u32, each: usize, values: &[u32]) {
        let mut all = vec![how, 0, each as u32 * 4, kind];
        all.extend(values);
        self.say(what, is::CHOICE, &all);
    }
}

/// What this program can take: pictures of any size, as often as they change but not more often than this.
pub fn offer(fps: u32) -> Vec<u8> {
    let mut said = Writer(Vec::new());
    said.numbers(&[is::FORMAT, is::OFFER]);
    said.say(is::MEDIA, is::ID, &[is::VIDEO]);
    said.say(is::SORT, is::ID, &[is::RAW]);
    said.offer(is::PIXELS, is::ONE_OF, is::ID, 1, &[BGRX, BGRX, BGRA, RGBX, RGBA]);
    said.offer(is::SIZE, is::RANGE, is::RECTANGLE, 2, &[1920, 1080, 1, 1, 16384, 16384]);
    // Zero stands for a picture whenever something changes.
    said.offer(is::RATE, is::RANGE, is::FRACTION, 2, &[fps, 1, 0, 1, 1000, 1]);
    said.offer(is::MOST, is::RANGE, is::FRACTION, 2, &[fps, 1, 1, 1, fps, 1]);
    let mut whole = Writer(Vec::new());
    whole.numbers(&[said.0.len() as u32, is::OBJECT]);
    whole.0.extend(said.0);
    whole.0
}

fn number(from: &[u8], at: usize) -> Option<u32> {
    from.get(at..at + 4)?.first_chunk::<4>().map(|bytes| u32::from_ne_bytes(*bytes))
}

/// What was agreed on, from the answer.
pub fn read(answer: &[u8]) -> Option<Format> {
    let length = number(answer, 0)? as usize;
    if number(answer, 4)? != is::OBJECT || number(answer, 8)? != is::FORMAT {
        return None;
    }
    let all = answer.get(16..8 + length)?;
    let (mut at, mut found) = (0, Format::default());
    while at + 16 <= all.len() {
        let (what, length, mut kind) = (number(all, at)?, number(all, at + 8)? as usize, number(all, at + 12)?);
        let mut value = at + 16;
        if kind == is::CHOICE {
            // Only one is left of what was offered, or the first of them counts.
            kind = number(all, value + 12)?;
            value += 16;
        }
        match (what, kind) {
            (is::PIXELS, is::ID) => found.pixels = number(all, value)?,
            (is::SIZE, is::RECTANGLE) => found.size = (number(all, value)?, number(all, value + 4)?),
            _ => {}
        }
        at = (at + 16).checked_add(length)?.next_multiple_of(8);
    }
    (found.size.0 > 0 && found.size.1 > 0).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_offered_can_be_read_by_the_rules_of_the_form() {
        let said = offer(30);
        assert_eq!((said.len() % 8, number(&said, 0).unwrap() as usize), (0, said.len() - 8));
        // The first of each is the one that is liked best.
        assert_eq!(read(&said), Some(Format { pixels: BGRX, size: (1920, 1080) }));
    }

    #[test]
    fn an_answer_with_single_values_is_read_and_a_cut_off_one_is_not() {
        let mut said = Writer(Vec::new());
        said.numbers(&[is::FORMAT, 4]);
        said.say(is::MEDIA, is::ID, &[is::VIDEO]);
        said.say(is::PIXELS, is::ID, &[RGBA]);
        said.say(is::SIZE, is::RECTANGLE, &[1280, 800]);
        said.say(is::RATE, is::FRACTION, &[0, 1]);
        let mut whole = Writer(Vec::new());
        whole.numbers(&[said.0.len() as u32, is::OBJECT]);
        whole.0.extend(said.0);
        let format = read(&whole.0).unwrap();
        assert_eq!((format.pixels, format.size, format.is_blue_first()), (RGBA, (1280, 800), Some(false)));
        for length in 0..whole.0.len() {
            assert_eq!(read(&whole.0[..length]), None, "{length}");
        }
        assert_eq!(Format { pixels: 2, size: (1, 1) }.is_blue_first(), None, "another kind of picture");
    }
}
