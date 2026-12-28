//! Made-up pages on a screen of 1920 x 1080 points, on which things light up, turn and move. The clock is one of their own
//! here; `capture::rig` shows the same pages through the real loop.

use super::news::{News, Place};
use super::told::{Picture, Told};
use super::*;
use crate::hub::ScreenGeom;
use std::sync::Arc;

pub const SIZE: (u32, u32) = (1920, 1080);
pub const SCREEN: ScreenGeom = ScreenGeom { x: 0, y: 0, width: SIZE.0, height: SIZE.1 };
/// Half as many pixels are as good, and painted sooner.
pub const HALF: (u32, u32) = (SIZE.0 / 2, SIZE.1 / 2);
const GROUND: Color = [43, 135, 209];
const DARK: Color = [37, 105, 170];
const WHITE: Color = [255; 3];
const RED: Color = [206, 38, 54];
const GREEN: Color = [75, 219, 106];
const YELLOW: Color = [230, 200, 40];

pub type Box4 = (i32, i32, i32, i32);

/// A page of some colour. Places on it are points of the screen, however many pixels it has.
#[derive(Clone)]
pub struct Page {
    pub raw: Vec<u8>,
    size: (u32, u32),
}

impl Page {
    pub fn new(size: (u32, u32), [r, g, b]: Color) -> Page {
        Page { raw: [r, g, b, 255].repeat(size.0 as usize * size.1 as usize), size }
    }

    pub fn plain(color: Color) -> Page {
        Page::new(HALF, color)
    }

    /// With nine squares on it.
    pub fn board(size: (u32, u32)) -> Page {
        (0..9).fold(Page::new(size, GROUND), |page, i| page.with(square(i), DARK))
    }

    pub fn squares() -> Page {
        Page::board(HALF)
    }

    fn row(&mut self, y: i32) -> &mut [[u8; 4]] {
        let wide = self.size.0 as usize * 4;
        self.raw[y as usize * wide..][..wide].as_chunks_mut::<4>().0
    }

    pub fn put(&mut self, (x, y, w, h): Box4, [r, g, b]: Color) {
        let (wide, high) = (self.size.0 as i32, self.size.1 as i32);
        let to = |at: i32, most: i32| (at * wide / SIZE.0 as i32).clamp(0, most);
        for line in to(y, high)..to(y + h, high) {
            self.row(line)[to(x, wide) as usize..to(x + w, wide) as usize].fill([r, g, b, 255]);
        }
    }

    pub fn with(mut self, at: Box4, color: Color) -> Page {
        self.put(at, color);
        self
    }

    /// Another picture of a film with each number.
    pub fn film(&mut self, (x, y, w, h): Box4, number: u32) {
        let mut seed = u64::from(number).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        for (i, row) in (y..y + h).step_by(20).enumerate() {
            for (j, col) in (x..x + w).step_by(20).enumerate() {
                let is_same = !(i + j + number as usize).is_multiple_of(3);
                let light = (next(&mut seed) >> 40) as u8 / if is_same { 2 } else { 1 };
                self.put((col, row, 20.min(x + w - col), 20.min(y + h - row)), [light, light / 2, 255 - light]);
            }
        }
    }

    /// A target of rings, so faint that this much of the ground shows through.
    pub fn target(&mut self, at: Point, radius: f64, there: f64) {
        let points = f64::from(SIZE.0) / f64::from(self.size.0);
        let span = |at: f64| ((at - radius) / points).max(0.0) as i32..((at + radius) / points) as i32 + 1;
        for y in span(at.1) {
            for x in span(at.0) {
                let far = (f64::from(x) * points - at.0).hypot(f64::from(y) * points - at.1);
                if far > radius {
                    continue;
                }
                let ring: Color = if (far * 4.0 / radius) as i32 % 2 == 0 { WHITE } else { [149, 195, 232] };
                let pixel = &mut self.row(y)[x as usize];
                for (old, new) in pixel.iter_mut().zip(ring) {
                    *old = (f64::from(*old) * (1.0 - there) + f64::from(new) * there) as u8;
                }
            }
        }
    }
}

/// Where the nine squares lie, in reading order, and the middle of one.
pub fn square(i: usize) -> Box4 {
    (773 + (i % 3) as i32 * 130, 195 + (i / 3) as i32 * 130, 114, 114)
}

pub fn middle((x, y, w, h): Box4) -> Point {
    (f64::from(x) + f64::from(w) / 2.0, f64::from(y) + f64::from(h) / 2.0)
}

pub fn next(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

pub fn mix(a: Color, b: Color, part: f64) -> Color {
    std::array::from_fn(|i| (f64::from(a[i]) * (1.0 - part) + f64::from(b[i]) * part) as u8)
}

/// The whole screen as the AI gets it.
pub fn small() -> Picture {
    Picture { of: SCREEN, size: (1280, 720) }
}

/// Somebody who watches on a clock of its own.
struct Eye {
    changes: Arc<Changes>,
    began: Instant,
    pointer: Option<Point>,
    /// What the hand of the AI has pressed.
    own: Vec<(Instant, Point)>,
}

impl Eye {
    fn new() -> Eye {
        let changes = Arc::new(Changes::default());
        changes.begin();
        Eye { changes, began: Instant::now(), pointer: None, own: Vec::new() }
    }

    fn at(&self, ms: u32) -> Instant {
        self.began + Duration::from_millis(ms.into())
    }

    fn look(&self, page: &Page, ms: u32) {
        self.changes.look(&page.raw, page.size, SCREEN, self.pointer, self.at(ms));
    }

    fn told(&self, ms: u32) -> Told {
        self.changes.told(self.began, self.at(ms), &small(), &self.own, |_| true)
    }

    fn says(&self, ms: u32) -> String {
        self.told(ms).says
    }
}

/// Thirty looks a second at whatever is painted for each of them, but only when it is another picture than the last.
fn seen(until: u32, paint: impl Fn(u32) -> Page) -> Eye {
    let eye = Eye::new();
    let mut last = Vec::new();
    for ms in (0..until).step_by(33) {
        let page = paint(ms);
        if page.raw != last {
            eye.look(&page, ms);
            last = page.raw;
        }
    }
    eye
}

/// How bright something is that is lit from then on for so long, with 50 ms at each end in which it fades.
pub fn lit(ms: u32, from: u32, long: u32) -> f64 {
    let up = f64::from(ms.saturating_sub(from)) / 50.0;
    let down = f64::from((from + long + 50).saturating_sub(ms)) / 50.0;
    if ms < from { 0.0 } else { up.min(down).clamp(0.0, 1.0) }
}

/// These squares light up one after the other.
fn row(squares: &[usize], from: u32, (on, off): (u32, u32), ms: u32, page: &mut Page) {
    for (i, &which) in squares.iter().enumerate() {
        let bright = lit(ms, from + i as u32 * (on + off), on);
        if bright > 0.0 {
            page.put(square(which), mix(DARK, WHITE, bright));
        }
    }
}

#[test]
fn a_row_of_flashes_is_told_with_places_that_can_be_pressed_times_and_colours() {
    let page = Page::squares();
    let eye = seen(3600, |ms| {
        let mut page = page.clone();
        row(&[1, 5, 1, 6], 1000, (300, 200), ms, &mut page);
        page
    });
    assert_eq!(
        eye.says(3600),
        "Watched for 3.6 s.\n\
         1.0 s: A at 639, 167 turned white for 0.3 s\n\
         1.5 s: B at 726, 254 turned white for 0.3 s\n\
         2.0 s: A turned white for 0.3 s\n\
         2.5 s: C at 553, 341 turned white for 0.3 s"
    );
    let told = eye.told(3600);
    assert_eq!((told.list[1].x, told.list[1].y, told.list[1].lasts), (726, 254, Some(0.3)));
}

#[test]
fn on_a_still_screen_the_time_goes_on_and_nothing_has_changed() {
    let eye = Eye::new();
    eye.look(&Page::squares(), 0);
    assert_eq!(eye.says(3000), "Watched for 3.0 s. Nothing changed.");
    // Lit, and no other picture has come since.
    eye.look(&Page::squares().with(square(4), WHITE), 3200);
    assert!(
        eye.says(3500).ends_with("3.2 s: A at 639, 254 changed from blue to white at the end"),
        "{}",
        eye.says(3500)
    );
    assert!(eye.says(5000).ends_with("changed from blue to white and stays so"), "{}", eye.says(5000));
}

#[test]
fn what_turns_into_something_else_again_and_again_is_told_each_time() {
    let field = (300, 200, 1200, 500);
    let eye = seen(4500, |ms| {
        let color = match ms {
            0..500 => GROUND,
            500..1400 => YELLOW,
            1400..2400 => RED,
            _ => GREEN,
        };
        Page::plain(WHITE).with(field, color)
    });
    let wanted = "Watched for 4.5 s.\n\
                  0.5 s: A at 600, 300 (811x341) changed from blue to yellow\n\
                  1.4 s: A changed from yellow to red\n\
                  2.4 s: A changed from red to green and stays so";
    assert_eq!(eye.says(4500), wanted);
}

#[test]
fn what_fades_slowly_is_one_place_with_its_edges() {
    // Its first and last squares hold only a little of it.
    let eye = seen(2000, |ms| {
        let bright = (f64::from(ms.saturating_sub(500)) / 300.0).clamp(0.0, 1.0);
        Page::plain(GROUND).with((270, 398, 196, 116), mix(GROUND, WHITE, bright))
    });
    assert_eq!(eye.says(2000), "Watched for 2.0 s.\n0.5 s: A at 245, 304 changed from blue to white and stays so");
}

#[test]
fn flashes_in_the_colour_that_the_page_had_before_are_told_like_any_other() {
    let eye = seen(2600, |ms| {
        let mut page = if ms < 700 { Page::plain([240; 3]) } else { Page::squares() };
        row(&[5, 1, 5], 1000, (300, 200), ms, &mut page);
        page
    });
    assert_eq!(
        eye.says(2600),
        "Watched for 2.6 s.\n\
         0.7 s: A at 640, 362 (1280x720) changed from white to blue and stays so\n\
         1.0 s: B at 726, 254 turned white for 0.3 s\n\
         1.5 s: C at 639, 167 turned white for 0.3 s\n\
         2.0 s: B turned white for 0.3 s"
    );
}

#[test]
fn a_flash_of_what_has_only_just_come_is_no_part_of_its_coming() {
    let page = Page::squares();
    let eye = seen(2000, |ms| {
        if ms < 300 {
            return Page::plain(WHITE);
        }
        let mut page = page.clone();
        // Shorter than what counts as rest.
        page.put(square(8), if (800..900).contains(&ms) { WHITE } else { DARK });
        page
    });
    let told = eye.told(2000);
    let flash = told.list.iter().find(|one| one.lasts.is_some_and(|long| long < 0.2));
    assert!(flash.is_some_and(|one| (one.at, one.x, one.to.as_str()) == (0.8, 725, "white")), "{}", told.says);
}

#[test]
fn a_large_place_around_a_small_one_is_another_place() {
    let eye = seen(2400, |ms| {
        let mut page = Page::squares();
        if (400..600).contains(&ms) {
            page.put((740, 160, 440, 440), WHITE);
        }
        row(&[4], 1400, (300, 200), ms, &mut page);
        page
    });
    let says = eye.says(2400);
    assert!(says.contains("0.4 s: A at 640, 253 (299x299) turned white for 0.2 s"), "{says}");
    assert!(says.ends_with("1.4 s: B at 639, 254 turned white for 0.3 s"), "{says}");
}

/// What was told, as the middles of the places in points of the screen.
fn places(told: &Told) -> Vec<Point> {
    told.list.iter().map(|one| (one.x as f64 * 1.5, one.y as f64 * 1.5)).collect()
}

/// Whether each of these is told once, and nothing else.
fn are(found: &[Point], wanted: &[Point], by: f64) -> bool {
    let is_near = |a: &Point, b: &Point| (a.0 - b.0).abs() <= by && (a.1 - b.1).abs() <= by;
    found.len() == wanted.len() && wanted.iter().all(|at| found.iter().filter(|one| is_near(one, at)).count() == 1)
}

#[test]
fn things_side_by_side_that_light_up_together_are_told_one_by_one() {
    for gap in [8, 10, 16, 20, 24, 32] {
        for left in [700, 706, 712] {
            let both = [(left, 300, 114, 114), (left + 114 + gap, 300, 114, 114)];
            let page = |color| both.iter().fold(Page::plain(GROUND), |page, at| page.with(*at, color));
            let eye = seen(1500, |ms| page(mix(DARK, WHITE, lit(ms, 500, 300))));
            let told = eye.told(1500);
            assert!(are(&places(&told), &both.map(middle), 12.0), "{gap} apart, from {left}: {}", told.says);
            assert!(told.list.iter().all(|one| one.lasts == Some(0.3)), "{gap} apart, from {left}: {}", told.says);
        }
    }
    let four = [0, 1, 5, 7].map(square);
    let eye = seen(1500, |ms| {
        let color = mix(DARK, WHITE, lit(ms, 500, 300));
        four.iter().fold(Page::squares(), |page, at| page.with(*at, color))
    });
    assert!(are(&places(&eye.told(1500)), &four.map(middle), 12.0), "{}", eye.says(1500));
}

#[test]
fn the_point_that_is_told_lies_on_what_has_changed_and_its_size_is_told_if_it_has_an_odd_shape() {
    let told = |parts: &[Box4]| {
        let eye = Eye::new();
        eye.look(&Page::plain(GROUND), 0);
        eye.look(&parts.iter().fold(Page::plain(GROUND), |page, at| page.with(*at, WHITE)), 500);
        eye.told(2000)
    };
    // The middle of a corner lies beside it.
    let corner = [(400, 300, 300, 60), (400, 360, 60, 300)];
    let one = told(&corner);
    let [(x, y)] = places(&one)[..] else { panic!("{}", one.says) };
    let is_on = |&(left, top, w, h): &Box4| {
        (f64::from(left)..f64::from(left + w)).contains(&x) && (f64::from(top)..f64::from(top + h)).contains(&y)
    };
    assert!(corner.iter().any(is_on) && one.says.contains(" (203x256) "), "{}", one.says);
    // But a frame around something shows what is in it.
    let (x, y, w, h) = square(4);
    let frame = [(x - 8, y - 8, w + 16, 8), (x - 8, y + h, w + 16, 8), (x - 8, y, 8, h), (x + w, y, 8, h)];
    assert!(are(&places(&told(&frame)), &[middle(square(4))], 12.0), "{}", told(&frame).says);
    // Also when something in the middle of it lights up too: that is one thing.
    let both =
        [(800, 300, 200, 40), (800, 460, 200, 40), (800, 340, 40, 120), (960, 340, 40, 120), (848, 348, 104, 104)];
    assert!(are(&places(&told(&both)), &[(900.0, 400.0)], 12.0), "{}", told(&both).says);
}

#[test]
fn what_changes_beside_it_at_the_same_moment_is_not_its_end() {
    let eye = Eye::new();
    let page = |a, b| Page::plain(GROUND).with((640, 480, 16, 16), a).with((656, 480, 16, 16), b);
    eye.look(&page(DARK, WHITE), 0);
    eye.look(&page(WHITE, DARK), 500);
    let says = eye.says(2000);
    let both = "0.5 s: A at 432, 325 changed from blue to white and stays so\n\
                0.5 s: B at 443, 325 changed from white to blue and stays so";
    assert_eq!(says, format!("Watched for 2.0 s.\n{both}"));
}

#[test]
fn what_flashes_evenly_is_no_clock_and_no_film() {
    for (on, off, times) in
        [(500, 500, 2), (600, 600, 3), (1000, 1000, 4), (250, 250, 3), (250, 250, 9), (200, 300, 14)]
    {
        // It is watched until the last pause is over.
        let until = 500 + times * (on + off);
        let eye = seen(until, |ms| {
            let mut page = Page::squares();
            row(&vec![4; times as usize], 500, (on, off), ms, &mut page);
            page
        });
        let (told, long) = (eye.told(until), f64::from(on) / 1000.0);
        let is_right = |one: &super::told::Change| one.lasts.is_some_and(|lasts| (lasts - long).abs() < 0.11);
        let is_told = told.list.len() == times as usize && told.list.iter().all(is_right);
        assert!(is_told, "{on}/{off} ms, {times} times: {}", told.says);
        // If it goes on for long, that takes one line all the same.
        let lines = if times < 5 { times as usize } else { 1 };
        assert_eq!(told.says.lines().count(), 1 + lines, "{}", told.says);
    }
    let eye = seen(10_000, |ms| Page::squares().with((400, 700, 4, 30), if ms / 500 % 2 == 0 { DARK } else { WHITE }));
    let says = eye.says(10_000);
    assert!(says.contains("\n0.5 s: A at 272, 477 turned lighter for 0.5 s, 9 times, every 1.0 s\n"), "{says}");
}

#[test]
fn what_moves_all_the_time_is_left_out_before_the_list_is_cut() {
    let base = Page::squares();
    let clock = |page: &mut Page, second: u32| {
        // Four digits, of which each has other strokes in every second.
        for i in 0..4 {
            let strokes = (second * 7 + i * 3) % 5;
            page.put((100 + i as i32 * 20, 100, 14, 24), WHITE);
            page.put((102 + i as i32 * 20, 102 + strokes as i32 * 4, 10, 4 + strokes as i32), [20; 3]);
        }
    };
    let wheel = |page: &mut Page, turn: u32| {
        let angle = f64::from(turn) * std::f64::consts::TAU / 12.0;
        let (x, y) = (300.0 + 24.0 * angle.cos(), 800.0 + 24.0 * angle.sin());
        page.put((x as i32 - 8, y as i32 - 8, 16, 16), WHITE);
    };
    for (long, flashes) in [(2300, &[3, 3, 7][..]), (4300, &[3, 0, 3, 4, 7, 7][..])] {
        let eye = seen(long, |ms| {
            let mut page = base.clone();
            // It begins to play a little later than somebody begins to watch.
            if ms > 300 {
                page.film((1300, 600, 500, 330), ms / 40);
            }
            clock(&mut page, 5 + (ms + 300) / 1000);
            wheel(&mut page, ms / 90);
            row(flashes, 700, (300, 200), ms, &mut page);
            page
        });
        let told = eye.told(long);
        let places: Vec<_> = told.list.iter().map(|one| (one.x, one.y)).collect();
        let wanted: Vec<_> = flashes
            .iter()
            .map(|i| {
                let (x, y) = middle(square(*i));
                ((x / 1.5) as i64, (y / 1.5) as i64)
            })
            .collect();
        let is_near = |a: &(i64, i64), b: &(i64, i64)| (a.0 - b.0).abs() <= 8 && (a.1 - b.1).abs() <= 8;
        let is_right = places.len() == wanted.len() && places.iter().zip(&wanted).all(|(a, b)| is_near(a, b));
        // In two seconds nobody can know a clock.
        let is_clock = |at: &(i64, i64)| at.0 < 130 && at.1 < 90;
        let without: Vec<_> = places.iter().filter(|at| !is_clock(at)).copied().collect();
        let but_the_clock = without.len() == wanted.len() && without.iter().zip(&wanted).all(|(a, b)| is_near(a, b));
        assert!(if long > 3000 { is_right } else { but_the_clock }, "{}", told.says);
        assert!(told.says.ends_with("Left out: what moves all the time."), "{}", told.says);
    }
}

#[test]
fn the_largest_thirty_are_told_and_the_rest_is_counted() {
    let eye = seen(2000, |ms| {
        let mut page = Page::plain(GROUND);
        for i in 0..40 {
            let size = if i < 5 { 60 } else { 34 };
            if ms > 300 + i * 40 {
                page.put((20 + (i % 10) as i32 * 180, 50 + (i / 10) as i32 * 200, size, size), WHITE);
            }
        }
        page
    });
    let told = eye.told(2000);
    assert_eq!(told.list.len(), 30);
    assert!(told.says.ends_with("\nLeft out: 10 smaller changes."), "{}", told.says);
    assert_eq!(told.list.iter().filter(|one| one.w >= 40).count(), 5, "the large ones are among them");
}

#[test]
fn the_own_press_is_named_and_the_same_square_later_is_not() {
    let mut eye = seen(2600, |ms| {
        let mut page = Page::squares();
        if (430..560).contains(&ms) {
            page.put(square(2), mix(DARK, WHITE, 0.5));
        }
        row(&[2], 1500, (300, 200), ms, &mut page);
        page
    });
    eye.own.push((eye.at(400), middle(square(2))));
    let says = eye.says(2600);
    let lines: Vec<_> = says.lines().skip(1).collect();
    assert_eq!(lines.len(), 2, "{says}");
    assert!(lines[0] == "0.5 s: A at 726, 167 turned lighter for 0.1 s (your step)", "{says}");
    assert_eq!(lines[1], "1.5 s: A turned white for 0.3 s");
    // From the step on nothing else is told, so whoever asks from there gets it first.
    let told = eye.changes.told(eye.at(1400), eye.at(2600), &small(), &[], |_| true);
    assert_eq!(told.says, "Watched for 1.2 s.\n0.1 s: A at 726, 167 turned white for 0.3 s");
}

#[test]
fn the_pointer_is_no_change_and_hides_none_beside_it() {
    let base = Page::squares();
    let mut eye = Eye::new();
    for ms in (0..3000).step_by(33) {
        let mut page = base.clone();
        row(&[0, 4, 8], 900, (300, 200), ms, &mut page);
        // It goes across all of them and back. The picture is older than what is known of the pointer.
        let way = |ms: u32| 700.0 + f64::from((ms / 2 % 1000).abs_diff(500));
        let (x, y) = (way(ms.saturating_sub(25)), 380.0);
        (0..24).for_each(|i| page.put((x as i32, y as i32 + i, 1 + i / 2, 1), if i % 5 == 0 { WHITE } else { [0; 3] }));
        eye.pointer = Some((way(ms), y));
        eye.look(&page, ms);
    }
    let told = eye.told(3000);
    let places: Vec<_> = told.list.iter().map(|one| (one.x, one.y)).collect();
    assert_eq!(places.len(), 3, "{}", told.says);
    assert!(places[0].0 < 600 && (places[1].0 - 640).abs() < 20 && places[2].0 > 700, "{}", told.says);
}

#[test]
fn what_flashes_under_a_pointer_that_rests_is_told_like_any_other() {
    // It has just come there, or was there all the time.
    for (wide, comes) in [(40, 200), (48, 0), (64, 200), (64, 0), (114, 200)] {
        let at = (900 - wide / 2, 500 - wide / 2, wide, wide);
        let (mut eye, mut last) = (Eye::new(), Vec::new());
        for ms in (0..1500).step_by(33) {
            eye.pointer = Some(if ms < comes { (600.0 + f64::from(ms), 500.0) } else { (900.0, 500.0) });
            let mut page = Page::plain(DARK).with(at, mix(DARK, WHITE, lit(ms, 700, 300)));
            let (x, y) = eye.pointer.unwrap();
            page.put((x as i32, y as i32, 8, 14), [0; 3]);
            if page.raw != last {
                eye.look(&page, ms);
                last = page.raw;
            }
        }
        let told = eye.told(1500);
        assert!(are(&places(&told), &[(900.0, 500.0)], 15.0), "{wide}, {comes}: {}", told.says);
        assert_eq!((told.list[0].to.as_str(), told.list[0].lasts), ("white", Some(0.3)), "{wide}: {}", told.says);
    }
}

#[test]
fn places_are_those_of_the_window_that_the_ai_knows_and_what_lies_beside_it_is_counted() {
    let eye = seen(1500, |ms| {
        let mut page = Page::squares();
        row(&[0, 8], 300, (300, 200), ms, &mut page);
        page
    });
    // The window begins at the first square and ends before the last one.
    let window = Picture { of: ScreenGeom { x: 733, y: 155, width: 400, height: 300 }, size: (200, 150) };
    let told = |is_there: fn(Point) -> bool| eye.changes.told(eye.began, eye.at(1500), &window, &[], is_there).says;
    let first = "Watched for 1.5 s.\n0.3 s: A at 48, 48 turned white for 0.3 s\nLeft out: 1 outside this window.";
    assert_eq!(told(|_| true), first);
    // Something else lies over it.
    assert_eq!(told(|_| false), "Watched for 1.5 s. Nothing else changed.\nLeft out: 2 outside this window.");
}

#[test]
fn all_is_forgotten_with_the_last_who_watches_and_when_the_owner_pauses() {
    let eye = seen(1000, |ms| if ms < 500 { Page::squares() } else { Page::plain(WHITE) });
    eye.changes.begin();
    eye.changes.end();
    assert_eq!(eye.told(1000).list.len(), 1, "somebody still watches");
    eye.changes.forget();
    assert_eq!((eye.told(1000).list.len(), eye.changes.screen()), (0, None));
    eye.look(&Page::squares(), 1100);
    eye.changes.end();
    assert!(!eye.changes.has_looked(Duration::ZERO) && eye.changes.bytes() == 0);
    eye.look(&Page::squares(), 1200);
    assert_eq!(eye.changes.bytes(), 0, "nobody watches");
}

#[test]
fn a_screen_of_any_size_is_read_to_its_edges() {
    for size in [(640, 360), (1366, 768), (2560, 1440), (3840, 2160), (1080, 1920)] {
        let changes = Changes::default();
        changes.begin();
        let began = Instant::now();
        let (w, h) = (size.0 as usize, size.1 as usize);
        let mut raw = vec![90; w * h * 4];
        let screen = ScreenGeom { x: -300, y: 40, width: size.0 / 2, height: size.1 / 2 };
        changes.look(&raw, size, screen, None, began);
        for y in h - 40..h {
            raw[(y * w + w - 40) * 4..(y * w + w) * 4].fill(255);
        }
        changes.look(&raw, size, screen, None, began + Duration::from_millis(500));
        let told = changes.told(began, began + Duration::from_secs(1), &Picture { of: screen, size }, &[], |_| true);
        let [one] = &told.list[..] else { panic!("{size:?}: {}", told.says) };
        let far = (one.x - size.0 as i64 + 20).abs().max((one.y - size.1 as i64 + 20).abs());
        assert!(far <= 16, "{size:?}: {}", told.says);
    }
}

const AREA: Rect = Rect { x: 200.0, y: 150.0, w: 1500.0, h: 800.0 };

/// What is known at once to have appeared, without waiting for another picture.
fn new(news: &mut News) -> Option<Place> {
    news.next(Instant::now(), || Ok::<_, ()>(())).unwrap()
}

/// The same, once it is certain that no other picture shows more of it.
fn soon(news: &mut News) -> Option<Place> {
    news.next(Instant::now() + Duration::from_millis(500), || Ok::<_, ()>(())).unwrap()
}

/// Is this in the middle of that?
fn hits(place: Option<Place>, at: Point, by: f64) -> bool {
    place.is_some_and(|place| (place.x - at.0).hypot(place.y - at.1) <= by)
}

fn targets(all: &[Point], there: f64) -> Page {
    let mut page = Page::plain(GROUND);
    all.iter().for_each(|at| page.target(*at, 40.0, there));
    page
}

#[test]
fn one_picture_is_enough_to_press_what_has_appeared_and_it_is_not_pressed_twice() {
    let (a, b, c) = ((500.0, 400.0), (1200.0, 700.0), (803.0, 311.0));
    let eye = Eye::new();
    eye.look(&targets(&[a], 1.0), 400);
    let mut news = eye.changes.news(AREA);
    assert!(new(&mut news).is_none(), "it stood there before");
    // The hand presses the first one by itself. It goes, and in the same picture the next one is there.
    news.pressed_at(a);
    eye.look(&targets(&[b], 1.0), 450);
    let found = new(&mut news);
    assert!(hits(found, b, 4.0) && (found.unwrap().w - 80.0).abs() <= 24.0, "{found:?}");
    assert!(hits(new(&mut news), b, 4.0), "nobody has pressed it");
    news.pressed(&found.unwrap());
    assert!(new(&mut news).is_none());
    // It shines when it is pressed, and goes slowly while the next one is there.
    eye.look(&targets(&[b], 0.8), 480);
    assert!(new(&mut news).is_none(), "its own doing");
    eye.look(
        &{
            let mut page = targets(&[b], 0.4);
            page.target(c, 40.0, 1.0);
            page
        },
        510,
    );
    let found = new(&mut news);
    assert!(hits(found, c, 4.0), "{found:?}");
    news.pressed(&found.unwrap());
    eye.look(&targets(&[c], 1.0), 540);
    assert!(new(&mut news).is_none());
    // Gone and come back.
    eye.look(&targets(&[], 1.0), 580);
    assert!(new(&mut news).is_none(), "to go is not to come");
    eye.look(&targets(&[c], 1.0), 640);
    assert!(hits(new(&mut news), c, 4.0));
}

#[test]
fn one_that_fades_in_is_told_with_its_next_picture_and_one_that_stays_faint_a_moment_later() {
    let at = (900.0, 500.0);
    for (there, waits) in [(0.7, 0), (0.2, 0), (0.0, 50)] {
        let eye = Eye::new();
        eye.look(&targets(&[], 1.0), 400);
        let mut news = eye.changes.news(AREA);
        eye.look(&targets(&[at], 0.2), 450);
        assert!(new(&mut news).is_none(), "nobody can know yet");
        let (began, changes, when) = (Instant::now(), eye.changes.clone(), eye.at(480));
        // The next picture, if one comes.
        let comes = std::thread::spawn(move || {
            let page = targets(&[at], there);
            if there > 0.0 {
                changes.look(&page.raw, HALF, SCREEN, None, when);
            }
        });
        assert!(hits(soon(&mut news), at, 6.0), "{there}");
        assert!(began.elapsed() >= Duration::from_millis(waits));
        comes.join().unwrap();
    }
}

#[test]
fn what_goes_moves_all_the_time_or_lies_elsewhere_is_nothing_new() {
    let eye = Eye::new();
    let paint = |ms: u32| {
        let mut page = Page::squares().with((300, 700, 200, 60), RED);
        page.film((1300, 500, 300, 300), ms / 33);
        page
    };
    (0..800).step_by(33).for_each(|ms| eye.look(&paint(ms), ms));
    let mut news = eye.changes.news(AREA);
    for ms in (800..1200).step_by(33) {
        // The bar goes by itself, and something comes outside of the area.
        let mut page = paint(ms);
        page.put((300, 700, 200, 60), GROUND);
        page.put((100, 10, 200, 60), WHITE);
        eye.look(&page, ms);
        let found = new(&mut news);
        assert!(found.is_none(), "{found:?} at {ms}");
    }
    let mut page = paint(1200).with((300, 700, 200, 60), GROUND);
    page.put(square(0), WHITE);
    eye.look(&page, 1200);
    assert!(hits(new(&mut news), middle(square(0)), 5.0));
}

#[test]
fn what_lay_behind_something_that_was_pressed_is_not_new() {
    let striped = || (0..40).fold(Page::plain(WHITE), |page, i| page.with((0, i * 28, 1920, 10), [60; 3]));
    let eye = Eye::new();
    eye.look(&striped(), 400);
    let mut news = eye.changes.news(AREA);
    let message = (600, 400, 400, 200);
    eye.look(&striped().with(message, GREEN), 500);
    let found = new(&mut news);
    assert!(hits(found, middle(message), 6.0), "{found:?}");
    news.pressed(&found.unwrap());
    eye.look(&striped(), 600);
    assert!(new(&mut news).is_none());
    eye.look(&striped().with(message, GREEN), 700);
    assert!(hits(new(&mut news), middle(message), 6.0), "it has come back");
}

#[test]
fn a_target_of_rings_is_one_thing_wherever_it_lies() {
    let mut seed = 7;
    for _ in 0..60 {
        let at = ((300 + next(&mut seed) % 1300) as f64, (250 + next(&mut seed) % 600) as f64);
        let eye = Eye::new();
        eye.look(&Page::board(SIZE), 400);
        let mut news = eye.changes.news(AREA);
        let mut page = Page::board(SIZE);
        page.target(at, 50.0, 1.0);
        eye.look(&page, 450);
        let found = new(&mut news);
        assert!(hits(found, at, 25.0), "{at:?}: {found:?}");
        news.pressed(&found.unwrap());
        assert!(new(&mut news).is_none(), "{at:?}");
    }
}

#[test]
fn of_two_that_come_together_each_is_pressed() {
    for gap in [8, 16, 24, 40] {
        for (wide, high) in [(114, 114), (160, 44)] {
            let both = [(700, 400, wide, high), (700 + wide + gap, 400, wide, high)];
            let eye = Eye::new();
            eye.look(&Page::plain(GROUND), 400);
            let mut news = eye.changes.news(AREA);
            eye.look(&both.iter().fold(Page::plain(GROUND), |page, at| page.with(*at, WHITE)), 450);
            let mut found = Vec::new();
            while let Some(place) = new(&mut news) {
                news.pressed(&place);
                found.push((place.x, place.y));
                assert!(found.len() < 5, "{found:?}");
            }
            assert!(are(&found, &both.map(middle), 12.0), "{wide}x{high}, {gap} apart: {found:?}");
        }
    }
}

#[test]
fn what_was_pressed_may_turn_into_another_colour_and_is_not_pressed_again() {
    let field = (600, 400, 200, 80);
    let striped = || (0..40).fold(Page::plain(WHITE), |page, i| page.with((0, i * 28, 1920, 10), [60; 3]));
    for ground in [Page::plain(GROUND), striped()] {
        let eye = Eye::new();
        eye.look(&ground, 400);
        let mut news = eye.changes.news(AREA);
        eye.look(&ground.clone().with(field, RED), 450);
        let found = new(&mut news).unwrap();
        news.pressed(&found);
        eye.look(&ground.clone().with(field, GREEN), 700);
        let again = new(&mut news);
        assert!(again.is_none(), "its own doing: {found:?} and then {again:?}");
        eye.look(&ground.clone().with(field, YELLOW), 1000);
        assert!(new(&mut news).is_none());
        eye.look(&ground, 1400);
        assert!(new(&mut news).is_none());
        eye.look(&ground.with(field, RED), 1900);
        assert!(hits(new(&mut news), middle(field), 6.0), "gone and come back");
    }
}

#[test]
fn what_the_hand_pressed_by_itself_is_told_when_it_has_gone_and_come_back() {
    let field = (600, 400, 200, 80);
    let page = |color| Page::plain(GROUND).with(field, color);
    // It stands there from the beginning, or has only come after this was made.
    for first in [RED, GROUND] {
        let eye = Eye::new();
        eye.look(&page(first), 400);
        let mut news = eye.changes.news(AREA);
        eye.look(&page(RED), 450);
        news.pressed_at(middle(field));
        assert!(new(&mut news).is_none(), "it is pressed");
        eye.look(&page(YELLOW), 480);
        assert!(new(&mut news).is_none(), "it lights up");
        eye.look(&page(GROUND), 700);
        assert!(new(&mut news).is_none(), "it goes");
        eye.look(&page(GREEN), 900);
        assert!(hits(new(&mut news), middle(field), 6.0));
    }
}

#[test]
fn a_pointer_that_turns_into_a_hand_is_nothing_new_but_what_comes_under_it_is() {
    let mut eye = Eye::new();
    eye.pointer = Some((900.0, 500.0));
    let page = Page::plain(GROUND);
    eye.look(&page.clone().with((900, 500, 8, 14), [0; 3]), 400);
    let mut news = eye.changes.news(AREA);
    eye.look(&page.clone().with((896, 502, 16, 18), WHITE), 600);
    assert!(soon(&mut news).is_none());
    let field = (860, 460, 80, 80);
    eye.look(&page.with(field, RED).with((900, 500, 8, 14), [0; 3]), 900);
    let found = new(&mut news);
    assert!(hits(found, middle(field), 15.0), "{found:?}");
}

#[test]
fn right_after_the_beginning_nobody_can_know_what_moves_all_the_time() {
    let eye = Eye::new();
    let paint = |ms: u32| {
        let mut page = Page::plain(GROUND);
        page.film((600, 400, 300, 300), ms / 33);
        page
    };
    eye.look(&paint(0), 0);
    let mut news = eye.changes.news(AREA);
    for ms in (33..1000).step_by(33) {
        eye.look(&paint(ms), ms);
        assert!(new(&mut news).is_none(), "a film at {ms}");
    }
}

#[test]
fn whoever_waits_is_asked_whether_it_still_should() {
    let eye = Eye::new();
    eye.look(&Page::squares(), 400);
    let mut asked = 0;
    let ended = eye.changes.news(AREA).next(Instant::now() + Duration::from_secs(5), || {
        asked += 1;
        if asked < 3 { Ok(()) } else { Err("stop") }
    });
    assert_eq!(ended.err(), Some("stop"));
}
