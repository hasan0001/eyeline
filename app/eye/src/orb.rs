//! The orb with Eyeline's eye in it, and how it moves.
//!
//! It is on the screen all day. So nothing is drawn while nothing changes, what goes on for long moves in steps, at most ten
//! a second, and what glides is over in a moment.

use crate::canvas::{Canvas, circle, path, round};
use crate::look::{ORB, ORB_MARGIN, fade, hex};
use crate::place::Rect;
use crate::state::{Face, Orb};
use crate::text::{Font, lay};
use std::time::{Duration, Instant};
use tiny_skia::{Color, GradientStop, Path, Point, RadialGradient, Shader, SpreadMode, Transform};

/// The side of its window.
pub const SIDE: f64 = ORB + 2.0 * ORB_MARGIN;
const MIDDLE: f64 = SIDE / 2.0;

/// The white of the eye, and how large the pupil is when somebody speaks loudly.
const EYE: (f64, f64) = (32.0, 19.0);
const PUPIL: f64 = 13.0;
/// Where the pupil goes while it works. The first is where it stays without motion.
const ASIDE: [(f64, f64); 3] = [(7.0, -1.5), (-7.0, -1.5), (2.0, 1.0)];
/// The eye as a voice: bars that together have its outline.
const BARS: [(f64, f64); 5] = [(-12.0, 6.0), (-6.0, 12.0), (0.0, 17.0), (6.0, 12.0), (12.0, 6.0)];

const VOICES: [[f64; 12]; 5] = [
    [0.8, 1.3, 0.7, 1.0, 1.4, 0.8, 1.1, 0.6, 1.2, 0.9, 1.4, 0.7],
    [1.0, 0.7, 1.2, 0.8, 1.1, 0.6, 1.0, 1.25, 0.7, 1.1, 0.8, 0.6],
    [0.9, 1.1, 0.8, 1.15, 0.7, 1.05, 0.65, 1.0, 1.15, 0.75, 1.0, 0.8],
    [0.7, 1.0, 1.2, 0.65, 0.9, 1.2, 0.75, 1.1, 0.8, 1.2, 0.7, 1.0],
    [1.2, 0.8, 1.0, 1.4, 0.7, 1.1, 0.9, 0.7, 1.3, 0.8, 1.2, 1.0],
];

const BLINK: Duration = Duration::from_millis(180);
const JUMP: Duration = Duration::from_millis(100);
/// When the eye jumps to its next place, counted from the first one, and when it is at the first one again.
const LOOKS: [u64; 3] = [700, 1400, 2500];
/// The bars jump all at the same time, as the lights of a level meter do.
const BEAT: u64 = 125;
/// The pupil follows a voice no quicker than this.
const FOLLOW: Duration = Duration::from_millis(120);

/// How the orb looks at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub orb: Orb,
    /// How far the lids are open.
    open: f64,
    pupil: (f64, f64),
    loudness: f32,
    /// Which step of the voice, or none without motion.
    beat: Option<usize>,
}

impl Sight {
    /// Without any motion.
    pub fn still(orb: Orb, loudness: f32) -> Sight {
        let pupil = if orb.face == Face::Works { ASIDE[0] } else { (0.0, 0.0) };
        let loudness = if orb.face == Face::Open { loudness } else { 0.0 };
        Sight { orb, open: 1.0, pupil, loudness, beat: None }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Motion {
    orb: Orb,
    /// When its face has changed.
    since: Instant,
    loudness: f32,
    /// How loud it is by now. It is shown a moment later.
    heard: f32,
    followed: Instant,
    pub calm: bool,
}

impl Motion {
    pub fn new(orb: Orb, now: Instant) -> Motion {
        Motion { orb, since: now, loudness: 0.0, heard: 0.0, followed: now, calm: false }
    }

    pub fn show(&mut self, orb: Orb, loudness: f32, now: Instant) {
        if orb.face != self.orb.face {
            self.since = now;
        }
        (self.orb, self.heard) = (orb, loudness);
        self.follow(now);
    }

    /// The pupil goes after the voice.
    pub fn follow(&mut self, now: Instant) {
        if self.heard != self.loudness && now >= self.followed + FOLLOW {
            (self.loudness, self.followed) = (self.heard, now);
        }
    }

    pub fn sight(&mut self, now: Instant) -> Sight {
        self.follow(now);
        let mut sight = Sight::still(self.orb, self.loudness);
        if self.calm {
            return sight;
        }
        let gone = now.saturating_duration_since(self.since);
        if gone < BLINK {
            // The new look is there at once, and the lids open on it.
            let left = 1.0 - gone.as_secs_f64() / BLINK.as_secs_f64();
            sight.open = 1.0 - 0.88 * left * left;
        }
        match self.orb.face {
            Face::Works => sight.pupil = looks_at(gone),
            Face::Speaks => sight.beat = Some(gone.as_millis() as usize / BEAT as usize % VOICES[0].len()),
            _ => {}
        }
        sight
    }

    /// When it looks different again, if nothing else happens.
    pub fn next(&self, now: Instant) -> Option<Instant> {
        let follows = (self.heard != self.loudness && self.orb.face == Face::Open).then(|| self.followed + FOLLOW);
        if self.calm {
            return follows;
        }
        let gone = now.saturating_duration_since(self.since);
        let blinks = (gone < BLINK).then(|| now + Duration::from_millis(16));
        let moves = match self.orb.face {
            Face::Works => Some(next_look(gone)),
            Face::Speaks => Some((gone.as_millis() as u64 / BEAT + 1) * BEAT),
            _ => None,
        };
        let moves = moves.map(|time| self.since + Duration::from_millis(time));
        [follows, blinks, moves].into_iter().flatten().min()
    }
}

/// The eye jumps from place to place, as eyes do. Between two jumps nothing is drawn.
fn looks_at(gone: Duration) -> (f64, f64) {
    let gone = gone.as_millis() as u64;
    let (turn, time) = (gone / LOOKS[2], gone % LOOKS[2]);
    let (from, to, since) = match time {
        time if time >= LOOKS[1] => (ASIDE[1], ASIDE[2], time - LOOKS[1]),
        time if time >= LOOKS[0] => (ASIDE[0], ASIDE[1], time - LOOKS[0]),
        time if turn > 0 => (ASIDE[2], ASIDE[0], time),
        _ => return ASIDE[0],
    };
    let step = (since / STEP * STEP + STEP).min(JUMP.as_millis() as u64);
    let part = step as f64 / JUMP.as_millis() as f64;
    (from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part)
}

/// Three pictures for a jump, which is about how fast an eye is.
const STEP: u64 = 34;

fn next_look(gone: Duration) -> u64 {
    let gone = gone.as_millis() as u64;
    let (turn, time) = (gone / LOOKS[2] * LOOKS[2], gone % LOOKS[2]);
    let last = LOOKS.iter().rev().find(|&&look| look <= time).copied().unwrap_or(0);
    let is_first = turn == 0 && last == 0;
    let step = last + (time - last) / STEP * STEP + STEP;
    if !is_first && step < last + JUMP.as_millis() as u64 {
        return turn + step;
    }
    turn + LOOKS.iter().find(|&&look| look > time).copied().unwrap_or(LOOKS[2])
}

pub fn draw(sight: &Sight, dots: f64) -> Canvas {
    let mut canvas = ground(sight.orb, dots);
    let mut eye = Canvas::new((SIDE, SIDE), dots);
    draw_eye(sight, &mut eye);
    canvas.put_squeezed(&eye, sight.open);
    canvas
}

fn ground(orb: Orb, dots: f64) -> Canvas {
    let mut canvas = Canvas::new((SIDE, SIDE), dots);
    let disc = circle((MIDDLE, MIDDLE), ORB / 2.0);
    canvas.shadow(&disc, 3.0, 1.5, 0.35);
    let colours = if orb.is_lit { [0x2A9FA9, 0x0B6B74, 0x07525A] } else { [0x4C6068, 0x2B3D45, 0x1C2A30] };
    canvas.fill_with(&disc, light(colours));
    // A thin light edge, so that it can be told from a dark screen.
    canvas.line(&circle((MIDDLE, MIDDLE), ORB / 2.0 - 0.5), 1.0, fade(Color::WHITE, 0.28));
    if orb.is_alone {
        let ring = circle((MIDDLE, MIDDLE), ORB / 2.0 + 4.0);
        canvas.line(&ring, 3.5, fade(hex(0x06363C), 0.55));
        canvas.line(&ring, 2.0, hex(0x5FD3DB));
    }
    canvas
}

/// Light that falls onto it from the top left.
fn light(colours: [u32; 3]) -> Shader<'static> {
    let stops = [0.0, 0.6, 1.0].into_iter().zip(colours);
    let stops = stops.map(|(at, colour)| GradientStop::new(at, hex(colour))).collect();
    let (start, end) =
        (Point::from_xy(MIDDLE as f32 - 6.0, ORB_MARGIN as f32 + 8.0), Point::from_xy(MIDDLE as f32, MIDDLE as f32));
    let reach = ORB as f32 * 0.62;
    RadialGradient::new(start, 0.0, end, reach, stops, SpreadMode::Pad, Transform::identity())
        .unwrap_or(Shader::SolidColor(hex(colours[1])))
}

fn iris() -> Color {
    hex(0x063F46)
}

fn draw_eye(sight: &Sight, canvas: &mut Canvas) {
    let half = EYE.1 / 2.0;
    match sight.orb.face {
        Face::Open | Face::Works => {
            canvas.fill(&outline(1.0), Color::WHITE);
            let size = PUPIL * (0.62 + 0.38 * f64::from(sight.loudness));
            let (x, y) = (MIDDLE + sight.pupil.0, MIDDLE + sight.pupil.1);
            canvas.circle((x, y), size / 2.0, iris());
            canvas.circle((x + size * 0.18, y - size * 0.18), size * 0.12, Color::WHITE);
        }
        Face::Drowsy => {
            let lids = outline(0.42);
            canvas.fill(&lids, Color::WHITE);
            canvas.fill_within(&circle((MIDDLE, MIDDLE + 2.0), 4.0), iris(), &lids);
        }
        Face::Closed => {
            let left = MIDDLE - EYE.0 / 2.0;
            let lid = path(|path| {
                path.move_to(left as f32, MIDDLE as f32);
                path.quad_to(MIDDLE as f32, (MIDDLE + 2.0 * half) as f32, (left + EYE.0) as f32, MIDDLE as f32);
                for (part, lean) in [(0.2, -2.6), (0.5, 0.0), (0.8, 2.6)] {
                    let (x, y) = (left + EYE.0 * part, MIDDLE + EYE.1 * 2.0 * part * (1.0 - part));
                    path.move_to(x as f32, y as f32);
                    path.line_to((x + lean) as f32, (y + 4.4) as f32);
                }
            });
            canvas.line(&lid, 2.6, Color::WHITE);
        }
        Face::Speaks => {
            for (bar, (x, height)) in BARS.into_iter().enumerate() {
                let height = height * sight.beat.map_or(1.0, |beat| VOICES[bar][beat]);
                let rect = Rect::new(MIDDLE + x - 1.5, MIDDLE - height / 2.0, 3.0, height);
                canvas.fill(&round(rect, 1.5), Color::WHITE);
            }
        }
        Face::Asks => sign("?", canvas),
        Face::Troubled => sign("!", canvas),
    }
}

/// The outline of an eye. The upper lid closes down onto the lower one.
fn outline(open: f64) -> Path {
    let (left, right) = ((MIDDLE - EYE.0 / 2.0) as f32, (MIDDLE + EYE.0 / 2.0) as f32);
    let (middle, height) = (MIDDLE as f32, EYE.1 as f32);
    path(|path| {
        path.move_to(left, middle);
        path.quad_to(middle, middle + height, right, middle);
        path.quad_to(middle, middle - height * (2.0 * open as f32 - 1.0), left, middle);
        path.close();
    })
}

fn sign(text: &str, canvas: &mut Canvas) {
    let words = lay(text, Font::bold(27.0), None);
    let mut plain = Canvas::new((SIDE, SIDE), canvas.dots());
    let start = ((SIDE - words.width) / 2.0, (SIDE - words.height) / 2.0);
    plain.words(&words, start, Color::WHITE);
    // In the middle by what one sees of it, whatever the font.
    let Some(ink) = plain.ink() else { return };
    canvas.put(&plain, (MIDDLE - ink.middle().0, MIDDLE - ink.middle().1));
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACES: [Face; 7] =
        [Face::Drowsy, Face::Closed, Face::Open, Face::Works, Face::Speaks, Face::Asks, Face::Troubled];

    fn lit(face: Face) -> Orb {
        Orb { face, is_lit: true, is_alone: false }
    }

    /// How many pictures it needs in the ten seconds after its first half second.
    fn pictures(orb: Orb) -> usize {
        let start = Instant::now();
        let mut motion = Motion::new(orb, start);
        let mut now = start + Duration::from_millis(500);
        let (end, mut last, mut count) = (now + Duration::from_secs(10), motion.sight(now), 0);
        while let Some(next) = motion.next(now).filter(|&next| next < end) {
            assert!(next > now, "it must not stand still");
            now = next;
            let sight = motion.sight(now);
            count += usize::from(sight != last);
            last = sight;
        }
        count
    }

    #[test]
    fn nothing_is_drawn_while_nothing_happens() {
        for face in [Face::Drowsy, Face::Closed, Face::Open, Face::Asks, Face::Troubled] {
            assert_eq!(pictures(lit(face)), 0, "{face:?}");
        }
    }

    #[test]
    fn what_goes_on_for_long_needs_only_a_few_pictures() {
        let voice = pictures(lit(Face::Speaks));
        assert!((40..=100).contains(&voice), "{voice} in ten seconds");
        let work = pictures(lit(Face::Works));
        assert!((20..=50).contains(&work), "{work} in ten seconds");
    }

    #[test]
    fn without_motion_nothing_moves() {
        let now = Instant::now();
        for face in FACES {
            let mut motion = Motion { calm: true, ..Motion::new(lit(face), now) };
            assert_eq!(motion.sight(now), Sight::still(lit(face), 0.0));
            assert_eq!(motion.next(now), None);
        }
    }

    #[test]
    fn a_blink_is_seen_and_then_over() {
        let start = Instant::now();
        let mut motion = Motion::new(lit(Face::Open), start);
        motion.show(lit(Face::Asks), 0.0, start + Duration::from_secs(1));
        let (mut now, mut count) = (start + Duration::from_secs(1), 0);
        while let Some(next) = motion.next(now) {
            (now, count) = (next, count + 1);
        }
        assert!((5..=15).contains(&count), "{count}");
        assert!(now < start + Duration::from_millis(1200));
        assert_eq!(motion.sight(now), Sight::still(lit(Face::Asks), 0.0));
    }

    #[test]
    fn the_pupil_follows_a_voice_and_is_small_again_after_it() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut motion = Motion::new(lit(Face::Open), start);
        motion.show(lit(Face::Open), 1.0, at(1000));
        assert_eq!(motion.sight(at(1000)).loudness, 1.0);
        // The voice is gone at once, and the pupil a moment later.
        motion.show(lit(Face::Open), 0.0, at(1010));
        assert_eq!(motion.sight(at(1010)).loudness, 1.0);
        let next = motion.next(at(1010)).expect("one more picture");
        assert_eq!((next, motion.sight(next).loudness), (at(1120), 0.0));
        assert_eq!(motion.next(next), None);
    }

    fn grey(orb: Orb) -> Vec<i32> {
        let canvas = draw(&Sight::still(orb, 0.0), 2.0);
        let grey = |pixel: &tiny_skia::PremultipliedColorU8| {
            // On white, as it is on a bright screen.
            let rest = 255 - i32::from(pixel.alpha());
            (i32::from(pixel.red()) * 30 + i32::from(pixel.green()) * 59 + i32::from(pixel.blue()) * 11) / 100 + rest
        };
        canvas.picture.pixels().iter().map(grey).collect()
    }

    fn differ(a: &[i32], b: &[i32]) -> usize {
        a.iter().zip(b).filter(|(a, b)| (*a - *b).abs() > 60).count()
    }

    #[test]
    fn the_faces_look_different_without_colour_and_motion() {
        let pictures = FACES.map(|face| grey(lit(face)));
        for (i, a) in pictures.iter().enumerate() {
            for (j, b) in pictures.iter().enumerate().skip(i + 1) {
                assert!(differ(a, b) > 200, "{:?} and {:?} differ in {}", FACES[i], FACES[j], differ(a, b));
            }
        }
        let alone = grey(Orb { is_alone: true, ..lit(Face::Open) });
        assert!(differ(&alone, &grey(lit(Face::Open))) > 300);
    }
}
