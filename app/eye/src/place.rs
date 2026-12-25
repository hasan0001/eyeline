//! Where the eye is and what hangs from it. In points, from the top left, y downwards.

/// Below the edge of the screen or its bar.
const BELOW_EDGE: f64 = 8.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect { x, y, width, height }
    }

    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    pub fn middle(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn grown(&self, by: f64) -> Rect {
        Rect::new(self.x - by, self.y - by, self.width + 2.0 * by, self.height + 2.0 * by)
    }

    pub fn moved(&self, x: f64, y: f64) -> Rect {
        Rect { x: self.x + x, y: self.y + y, ..*self }
    }

    pub fn holds(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// How much of the other one lies in this one.
    pub fn shares(&self, other: &Rect) -> f64 {
        let width = self.right().min(other.right()) - self.x.max(other.x);
        let height = self.bottom().min(other.bottom()) - self.y.max(other.y);
        width.max(0.0) * height.max(0.0)
    }
}

/// A screen. The desktop is counted as its system counts it: in pixels on Windows and Linux, in points on a Mac.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    /// All of it, in the desktop.
    pub whole: Rect,
    /// Without the taskbar, in the desktop.
    pub area: Rect,
    /// How much of the desktop a point takes here.
    pub unit: f64,
    /// How many pixels a point takes here.
    pub dots: f64,
}

impl Screen {
    /// The part without the taskbar, in points from the top left of this screen.
    pub fn room(&self) -> Rect {
        let (x, y) = self.near((self.area.x, self.area.y));
        Rect::new(x, y, self.area.width / self.unit, self.area.height / self.unit)
    }

    /// A place of the desktop in points from the top left of this screen.
    pub fn near(&self, (x, y): (f64, f64)) -> (f64, f64) {
        ((x - self.whole.x) / self.unit, (y - self.whole.y) / self.unit)
    }

    /// And the other way round.
    pub fn far(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (self.whole.x + x * self.unit, self.whole.y + y * self.unit)
    }

    fn far_rect(&self, rect: Rect) -> Rect {
        let (x, y) = self.far((rect.x, rect.y));
        Rect::new(x, y, rect.width * self.unit, rect.height * self.unit)
    }
}

/// The eye on one of the screens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub screen: Screen,
    /// In points from the top left of that screen.
    pub orb: Rect,
}

impl Seat {
    /// The top centre.
    pub fn home(size: f64, screen: Screen) -> Seat {
        let room = screen.room();
        let orb = Rect::new(room.middle().0 - size / 2.0, room.y + BELOW_EDGE, size, size);
        Seat { screen, orb: keep(orb, room) }
    }

    /// Where the person left it on this screen.
    pub fn left(size: f64, (x, y): (f64, f64), screen: Screen) -> Seat {
        Seat { screen, orb: keep(Rect::new(x, y, size, size), screen.room()) }
    }

    /// The same place after screens have come, gone or changed: on the screen that holds most of it, or at the top centre
    /// of the first one when it cannot be seen any more.
    pub fn again(&self, screens: &[Screen]) -> Option<Seat> {
        let there = self.screen.far_rect(self.orb);
        let best = screens.iter().max_by(|a, b| a.area.shares(&there).total_cmp(&b.area.shares(&there)))?;
        if best.area.shares(&there) <= 0.0 {
            return Some(Seat::home(self.orb.width, screens[0]));
        }
        Some(Seat::left(self.orb.width, best.near((there.x, there.y)), *best))
    }

    /// Follows the pointer, which holds the orb at `hold`. Between two screens it stays where it is.
    pub fn follow(&self, pointer: (f64, f64), hold: (f64, f64), screens: &[Screen]) -> Seat {
        let Some(screen) = screens.iter().find(|screen| screen.whole.holds(pointer)) else { return *self };
        let (x, y) = screen.near(pointer);
        Seat::left(self.orb.width, (x - hold.0, y - hold.1), *screen)
    }
}

pub fn keep(rect: Rect, inside: Rect) -> Rect {
    Rect {
        x: rect.x.min(inside.right() - rect.width).max(inside.x).round(),
        y: rect.y.min(inside.bottom() - rect.height).max(inside.y).round(),
        ..rect
    }
}

/// Things hang below the orb, except where there is no room for them and more above.
pub fn hangs_down(orb: Rect, most: f64, room: Rect) -> bool {
    let (below, above) = (room.bottom() - orb.bottom(), orb.y - room.y);
    below >= most || below >= above
}

/// The next thing after `last`, away from the orb: centred on the orb, but never beyond the edge of the screen.
pub fn hang((width, height): (f64, f64), orb: Rect, last: Rect, gap: f64, down: bool, room: Rect) -> Rect {
    let y = if down { last.bottom() + gap } else { last.y - gap - height };
    keep(Rect::new(orb.middle().0 - width / 2.0, y, width, height), room)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look;

    const SIZE: f64 = 44.0;

    fn screen(whole: Rect, area: Rect, unit: f64) -> Screen {
        Screen { whole, area, unit, dots: unit }
    }

    /// A laptop with a bar of 38 points above and one of 70 below.
    fn laptop() -> Screen {
        screen(Rect::new(0.0, 0.0, 1512.0, 982.0), Rect::new(0.0, 38.0, 1512.0, 874.0), 1.0)
    }

    /// A larger screen to the right of it, which shows everything at twice the size.
    fn large() -> Screen {
        let whole = Rect::new(1512.0, -200.0, 5120.0, 2880.0);
        screen(whole, Rect { height: 2800.0, ..whole }, 2.0)
    }

    #[test]
    fn opens_at_the_top_centre() {
        assert_eq!(Seat::home(SIZE, laptop()).orb, Rect::new(734.0, 46.0, SIZE, SIZE));
        assert_eq!(Seat::home(SIZE, large()).orb, Rect::new(1258.0, 8.0, SIZE, SIZE));
    }

    #[test]
    fn opens_where_it_was_left() {
        assert_eq!(Seat::left(SIZE, (300.0, 400.0), laptop()).orb, Rect::new(300.0, 400.0, SIZE, SIZE));
    }

    #[test]
    fn comes_back_when_its_screen_is_gone() {
        let seat = Seat::left(SIZE, (1000.0, 600.0), large());
        assert_eq!(seat.again(&[laptop()]), Some(Seat::home(SIZE, laptop())));
        assert_eq!(seat.again(&[laptop(), large()]), Some(seat));
        assert_eq!(seat.again(&[]), None);
    }

    #[test]
    fn comes_back_when_only_a_part_can_be_seen() {
        let seat = Seat { screen: laptop(), orb: Rect::new(1490.0, 890.0, SIZE, SIZE) };
        assert_eq!(seat.again(&[laptop()]).map(|seat| (seat.orb.x, seat.orb.y)), Some((1468.0, 868.0)));
    }

    #[test]
    fn stays_inside_the_screen() {
        let room = laptop().room();
        for (x, y) in [(-500.0, 5000.0), (9000.0, -9000.0), (700.0, 300.0)] {
            let kept = keep(Rect::new(x, y, SIZE, SIZE), room);
            assert_eq!(room.shares(&kept), SIZE * SIZE);
        }
    }

    #[test]
    fn goes_with_the_pointer_from_screen_to_screen() {
        let screens = [laptop(), large()];
        let seat = Seat::home(SIZE, laptop()).follow((800.0, 500.0), (20.0, 20.0), &screens);
        assert_eq!((seat.orb.x, seat.orb.y), (780.0, 480.0));
        // On the other screen a point is two pixels, and the pointer still holds it at the same spot.
        let seat = seat.follow((2512.0, 800.0), (20.0, 20.0), &screens);
        assert_eq!((seat.screen, seat.orb.x, seat.orb.y), (large(), 480.0, 480.0));
        assert_eq!(seat.follow((-50.0, 50.0), (20.0, 20.0), &screens), seat, "there is no screen");
    }

    #[test]
    fn what_hangs_from_it_is_seen_whole() {
        let room = laptop().room();
        for (x, y, down) in [
            (734.0, 46.0, true),
            (0.0, 38.0, true),
            (1468.0, 46.0, true),
            (734.0, 868.0, false),
            (0.0, 868.0, false),
            (1468.0, 848.0, false),
        ] {
            let orb = Rect::new(x, y, SIZE, SIZE);
            assert_eq!(hangs_down(orb, look::MOST_HANGING, room), down);
            let pill = hang((90.0, 26.0), orb, orb, 0.0, down, room);
            let caption = hang((432.0, 54.0), orb, pill, 8.0, down, room);
            for thing in [pill, caption] {
                assert_eq!(room.shares(&thing), thing.width * thing.height);
                assert_eq!(thing.shares(&orb), 0.0);
            }
            assert_eq!(pill.shares(&caption), 0.0);
            assert!(if down { caption.y > pill.bottom() } else { caption.bottom() < pill.y });
        }
    }
}
