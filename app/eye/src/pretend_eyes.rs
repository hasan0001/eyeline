//! Eyes for `--try`, without a camera and without anybody in front of it. They hear and tell the same as `eye_gaze::service`: the
//! camera starts, the lesson goes on by itself, and then they look from one thing to the next, with a long blink at each.

use eye_core::{Extent, Thing, Things};
use eye_gaze::camera::Camera;
use eye_gaze::lesson::{Page, Verdict};
use eye_gaze::service::{News, Order, Sight, Status};
use eye_gaze::{Picture, Place};
use parts::Tell;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

/// So often a camera gives a picture.
const EACH: Duration = Duration::from_millis(66);
/// Pictures from the start of the camera to the first eyes, for each dot, and with closed eyes.
const WAKES: u32 = 10;
const DOT: u32 = 11;
const CLOSED: u32 = 30;
/// They rest on each thing for so many pictures, and blink in the last of them.
const RESTS: u32 = 45;
const BLINK: u32 = 8;

const DOTS: [Place; 17] = [
    [0.5, 0.5],
    [0.06, 0.08],
    [0.5, 0.08],
    [0.94, 0.08],
    [0.72, 0.29],
    [0.28, 0.29],
    [0.06, 0.5],
    [0.28, 0.71],
    [0.06, 0.92],
    [0.5, 0.92],
    [0.72, 0.71],
    [0.94, 0.92],
    [0.94, 0.5],
    // Those are only for checking.
    [0.78, 0.18],
    [0.2, 0.4],
    [0.62, 0.6],
    [0.36, 0.84],
];
const LEARNT: usize = 13;

/// What can be clicked in the pretended app: one alone, one that is hard to take back, and three beside each other.
pub fn things() -> Things {
    // The last three are so near to each other that a webcam cannot tell which one they look at.
    let one = |(id, label, x, y): (u64, &str, f64, f64)| Thing {
        id,
        role: "button".into(),
        label: label.into(),
        x,
        y,
        w: 62.0,
        h: 28.0,
        enabled: true,
        ..Thing::default()
    };
    let all = [
        (1, "Archive", 260.0, 250.0),
        (2, "Delete", 1020.0, 250.0),
        (3, "Bold", 594.0, 560.0),
        (4, "Italic", 660.0, 560.0),
        (5, "Underline", 726.0, 560.0),
    ];
    let picture = Some(Extent { w: 1280.0, h: 720.0 });
    Things { app: "A try".into(), elements: all.map(one).into(), picture, ..Things::default() }
}

/// Where they look: at each thing, a little beside it, then at the middle, where a choice would be, and at nothing.
const LOOKS: [Place; 5] = [[0.21, 0.36], [0.5, 0.5], [0.79, 0.33], [0.5, 0.5], [0.52, 0.76]];

pub fn open(tell: Tell<News>) -> Sender<Order> {
    let (send, orders) = channel();
    let _ = std::thread::Builder::new().name("pretended eyes".into()).spawn(move || Eyes::new(tell).live(&orders));
    send
}

struct Eyes {
    tell: Tell<News>,
    status: Status,
    mirrors: bool,
    /// How many pictures the lesson has had.
    lesson: Option<u32>,
    pictures: u32,
}

impl Eyes {
    fn new(tell: Tell<News>) -> Eyes {
        let camera = |id: &str, name: &str, is_virtual| Camera { id: id.into(), name: name.into(), is_virtual };
        let cameras = vec![camera("usb", "USB Camera", false), camera("obs", "OBS Virtual Camera", true)];
        let status = Status { cameras, used: Some("usb".into()), ..Status::default() };
        Eyes { tell, status, mirrors: false, lesson: None, pictures: 0 }
    }

    fn live(mut self, orders: &Receiver<Order>) {
        loop {
            // Nothing happens while the camera is off.
            let next = if self.status.is_on {
                orders.recv_timeout(EACH)
            } else {
                orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match next {
                Ok(order) => self.obey(order),
                Err(RecvTimeoutError::Timeout) => self.see(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn status(&self) {
        (self.tell)(News::Status(self.status.clone()));
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Start if self.status.is_on => {}
            Order::Start => self.start(),
            Order::Stop => (self.status.is_on, self.status.sight, self.lesson) = (false, Sight::Off, None),
            Order::Look => {}
            Order::Choose(id) => {
                self.status.used = Some(id);
                if self.status.is_on {
                    self.start();
                }
            }
            Order::Teach { .. } => self.lesson = Some(0),
            Order::Leave { keep } => {
                (self.lesson, self.pictures) = (None, WAKES);
                if keep {
                    (self.status.knows, self.status.knows_here, self.status.error) = (true, true, 0.07);
                }
            }
            Order::Forget => (self.status.knows, self.status.knows_here) = (false, false),
            Order::Mirror(on) => self.mirrors = on,
            Order::Correct { .. } => return,
        }
        self.status();
    }

    fn start(&mut self) {
        (self.status.is_on, self.status.sight, self.pictures) = (true, Sight::Starting, 0);
        self.status.turn += 1;
        self.lesson = None;
    }

    /// The next picture of the camera.
    fn see(&mut self) {
        self.pictures += 1;
        if self.pictures == WAKES {
            let shows_eyes = self.status.used.as_deref() == Some("usb");
            self.status.sight = if shows_eyes { Sight::Sees } else { Sight::Blind };
            self.status();
        }
        if self.pictures < WAKES || self.status.sight != Sight::Sees {
            return;
        }
        if self.mirrors {
            (self.tell)(News::Mirror(Arc::new(face(self.pictures))));
        }
        match self.lesson {
            Some(picture) => {
                self.lesson = Some(picture + 1);
                self.teach(picture);
            }
            None if self.status.knows_here => self.look_around(self.pictures - WAKES),
            None => {}
        }
    }

    fn teach(&self, picture: u32) {
        let (learnt, all) = (LEARNT as u32 * DOT, DOTS.len() as u32 * DOT);
        let lesson = |page| (self.tell)(News::Lesson { page, hint: None });
        let dot = |picture: u32| {
            let filled = f64::from((picture % DOT).saturating_sub(2)) / f64::from(DOT - 3);
            Page::Dot { place: DOTS[(picture / DOT) as usize], filled }
        };
        match picture {
            _ if picture < learnt => lesson(dot(picture)),
            _ if picture < learnt + CLOSED => {
                lesson(Page::CloseEyes);
                if picture + 1 == learnt + CLOSED {
                    (self.tell)(News::OpenEyes);
                }
            }
            _ if picture < all + CLOSED => lesson(dot(picture - CLOSED)),
            _ if picture == all + CLOSED => lesson(Page::Done { verdict: Verdict::Good, error: 0.07 }),
            _ => {}
        }
    }

    fn look_around(&self, picture: u32) {
        let place = LOOKS[(picture / RESTS) as usize % LOOKS.len()];
        match RESTS - picture % RESTS {
            BLINK => (self.tell)(News::Armed),
            1 => (self.tell)(News::Clicks(place)),
            left if left > BLINK => {
                // Nobody's eyes are still.
                let shake = f64::from(picture % 5) * 0.0008;
                (self.tell)(News::Rests([place[0] + shake, place[1] - shake]));
            }
            _ => {}
        }
    }
}

/// Somebody in front of a wall, who moves a little.
pub fn face(picture: u32) -> Picture {
    let (width, height) = (320usize, 180usize);
    let middle = 160.0 + 6.0 * (f64::from(picture) / 14.0).sin();
    let is_in = |x: f64, y: f64, (a, b): (f64, f64), (wide, high): (f64, f64)| {
        ((x - a) / wide).powi(2) + ((y - b) / high).powi(2) <= 1.0
    };
    let colour = |x: usize, y: usize| -> [u8; 3] {
        let (x, y) = (x as f64, y as f64);
        let eyes = [middle - 17.0, middle + 17.0];
        if eyes.iter().any(|eye| is_in(x, y, (*eye, 78.0), (3.5, 3.5))) {
            [40, 32, 30]
        } else if eyes.iter().any(|eye| is_in(x, y, (*eye, 78.0), (9.0, 5.0))) {
            [244, 242, 240]
        } else if is_in(x, y, (middle, 86.0), (40.0, 52.0)) {
            [201, 160, 138]
        } else if is_in(x, y, (middle, 64.0), (47.0, 50.0)) {
            [62, 48, 44]
        } else if is_in(x, y, (middle, 190.0), (88.0, 62.0)) {
            [52, 92, 104]
        } else {
            [150 + (y / 6.0) as u8, 160 + (y / 6.0) as u8, 166 + (y / 7.0) as u8]
        }
    };
    let rgb = (0..height).flat_map(|y| (0..width).flat_map(move |x| colour(x, y))).collect();
    Picture { width, height, rgb }
}
