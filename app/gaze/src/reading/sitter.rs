//! Somebody in front of a webcam, as far as the eyes show where they look. No real person: how strongly each fault shows is
//! assumed, and the noise of a picture is as in the first lesson that a real one took, on 25 December 2026.

use super::{Eye, Reading};
use crate::Place;
use crate::lesson::{Lesson, Page};

/// Always the same dice, so that a test does not fail by chance.
pub(crate) struct Dice(pub u64);

impl Dice {
    /// From 0 to 1.
    pub fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.roll()
    }
    /// Around zero, most within `wide`.
    pub fn noise(&mut self, wide: f64) -> f64 {
        let (a, b) = (self.roll().max(1e-12), self.roll());
        wide * (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()
    }
}

const PICTURE: f64 = 1.0 / 30.0;

/// Lengths are in centimetres. Across is to the right in the picture, which is to their left, and down is down.
pub(crate) struct Sitter {
    pub dice: Dice,
    pub time: f64,
    pub aspect: f64,
    /// How much of the way to a place the head does. The eyes do the rest.
    pub turns: f64,
    /// The same after they have closed their eyes in the lesson.
    pub turns_later: f64,
    /// How often one iris is found in the wrong place, for each picture.
    pub wrong: f64,
    /// How often they blink, for each second.
    pub blinks: f64,
    /// How far they look beside the place, in heights of the screen: they do not take it seriously, or the camera is poor.
    pub careless: f64,
    /// 1: as in the real lesson.
    pub noise: f64,
    /// They hear the sound that lets them open their eyes, 0 to 1.
    pub hears: f64,
    pub closes: bool,
    high: f64,
    camera: f64,
    lens: f64,
    eyes: [f64; 3],
    lean: [f64; 2],
    /// How far each iris goes with the eye, and where it is when the eye looks straight ahead: left and right.
    gain: [[f64; 2]; 2],
    rest: [[f64; 2]; 2],
    /// How much of a turn of the head shows in the irises.
    front: [f64; 2],
    side: f64,
    /// What the face finder makes of the turn of the head.
    says: [f64; 2],
    off: [f64; 2],
    bend: f64,
    open: f64,
    lids: f64,
    weak: usize,
    // From here on: what they do at the moment.
    target: Place,
    looks: Place,
    gaze: Place,
    since: f64,
    sway: [f64; 2],
    head: [f64; 2],
    slow: [f64; 7],
    blink: Option<(f64, f64)>,
    lost: Option<(usize, f64, f64)>,
    shut: f64,
}

impl Sitter {
    /// Somebody else for each number.
    pub fn new(seed: u64) -> Sitter {
        let mut dice = Dice(seed.wrapping_mul(7919) + 1);
        let d = &mut dice;
        let high = d.between(19.0, 34.0);
        let eyes = [d.noise(3.0), high * 0.3 + 2.0 + d.noise(2.5), (high * d.between(1.6, 2.6)).clamp(42.0, 75.0)];
        let (both, up) = (d.noise(0.08), d.noise(0.12));
        let mut sitter = Sitter {
            time: 0.0,
            aspect: [1.6, 16.0 / 9.0, 1.5][(d.roll() * 3.0) as usize],
            turns: 0.0,
            turns_later: 0.0,
            wrong: [0.0, 0.02, 0.08, 0.2][(d.roll() * 4.0) as usize],
            blinks: d.between(0.15, 0.35),
            careless: 0.0,
            noise: 1.0,
            hears: 1.0,
            closes: true,
            high,
            camera: d.between(0.5, 4.0),
            lens: d.between(0.65, 0.95),
            eyes,
            lean: [0.0; 2],
            gain: [0, 1].map(|_| [1.0 + both + d.noise(0.12), 1.0 + up + d.noise(0.08)]),
            rest: [0, 1].map(|_| [d.noise(0.02), d.noise(0.025) - 0.03]),
            front: [d.between(0.0, 0.2), d.between(0.0, 0.2)],
            side: d.noise(0.08),
            says: [1.0 + d.noise(0.12), (0.85 + d.noise(0.2)).clamp(0.4, 1.3)],
            off: [d.noise(0.05), 0.1 + d.noise(0.08)],
            bend: d.noise(0.25),
            open: d.between(0.13, 0.33),
            lids: d.between(0.7, 1.4),
            weak: usize::from(d.roll() < 0.5),
            target: [0.5; 2],
            looks: [0.5; 2],
            gaze: [0.5; 2],
            since: 0.0,
            sway: [0.0; 2],
            head: [0.0; 2],
            slow: [0.0; 7],
            blink: None,
            lost: None,
            shut: 0.0,
            dice,
        };
        sitter.head = sitter.way([0.5, 0.45], eyes);
        sitter
    }

    /// Without any fault, and with the head straight.
    pub fn perfect() -> Sitter {
        let new = Sitter::new(1);
        Sitter {
            wrong: 0.0,
            blinks: 0.0,
            noise: 0.0,
            eyes: [0.0, 8.0, 57.0],
            high: 30.0,
            camera: 1.0,
            aspect: 16.0 / 9.0,
            gain: [[1.0; 2]; 2],
            rest: [[-0.02, -0.03], [0.02, -0.03]],
            front: [0.1; 2],
            says: [1.0; 2],
            off: [0.0, 0.1],
            open: 0.3,
            lids: 0.8,
            ..new
        }
    }

    /// They lean back, or sit down again. 1 is a common change.
    pub fn sits_differently(&mut self, much: f64) {
        for (way, wide) in [1.5, 0.9, 2.0].into_iter().enumerate() {
            self.eyes[way] += self.dice.noise(much * wide);
        }
        self.lean = [0, 1].map(|way| self.lean[way] + self.dice.noise(0.05 * much));
    }

    /// The direction from the eyes to a place on the screen.
    fn way(&self, place: Place, eyes: [f64; 3]) -> [f64; 2] {
        let (across, down) =
            ((0.5 - place[0]) * self.aspect * self.high - eyes[0], self.camera + place[1] * self.high - eyes[1]);
        [across.atan2(eyes[2]), down.atan2(across.hypot(eyes[2]))]
    }

    /// The next picture, while they look at a place. `shut`: 1 when they keep their eyes closed.
    pub fn looks_at(&mut self, place: Place, shut: f64) -> Reading {
        self.time += PICTURE;
        if place != self.target {
            (self.target, self.since) = (place, self.time);
            self.sway = [0, 1].map(|way| 0.8 * self.sway[way] + self.dice.noise(0.012 * self.noise.min(1.0)));
            self.looks = [0, 1].map(|way| place[way] + self.dice.noise(0.008 * self.noise + self.careless));
        }
        // It takes them a quarter of a second to jump there, and they do not see it with closed eyes.
        if self.time - self.since >= 0.25 && self.shut < 0.7 {
            self.gaze = self.looks;
        }
        let straight = self.way([0.5, 0.45], self.eyes);
        let there = self.way(self.gaze, self.eyes);
        for way in 0..2 {
            let goal = straight[way] + self.lean[way] + self.turns * (there[way] - straight[way]) + self.sway[way];
            self.head[way] += 0.25 * (goal - self.head[way]);
        }
        let turned = [self.head[0] - straight[0], self.head[1] - straight[1]];
        let eyes = [self.eyes[0] + 10.0 * turned[0].sin(), self.eyes[1] + 6.0 * turned[1].sin(), self.eyes[2]];
        let (there, camera) = (self.way(self.gaze, eyes), [(-eyes[0]).atan2(eyes[2]), (-eyes[1]).atan2(eyes[2])]);
        let seen = [self.head[0] - camera[0], self.head[1] - camera[1]];
        let eye = [there[0] - self.head[0], there[1] - self.head[1]];

        let shut = self.lids(shut);
        let mut noise = |wide: f64| self.dice.noise(wide * self.noise);
        for (slow, wide) in self.slow.iter_mut().zip([0.004, 0.004, 0.004, 0.004, 0.03, 0.005, 0.008]) {
            *slow = 0.946 * *slow + noise(wide * 0.32);
        }
        let mut one = |side: usize| {
            let apart = if side == 0 { self.side } else { -self.side };
            let flat = seen[0].cos();
            let across =
                (self.gain[side][0] * 12.0 / 29.0 * eye[0].sin() + (self.front[0] + apart) * seen[0].tan()) / flat;
            let down = (self.gain[side][1] * 12.0 / 29.0 * eye[1].sin() + self.front[1] * seen[1].tan()) / flat;
            let hidden = if shut > 0.3 { 0.03 } else { 0.0 };
            Eye {
                iris: [
                    across + self.rest[side][0] + self.slow[2 * side] + noise(0.011 + hidden),
                    down + self.rest[side][1] + self.slow[2 * side + 1] + noise(0.009 + hidden) + 0.1 * shut,
                ],
                open: self.open
                    * (1.0 - self.lids * (eye[1] + 0.5 * turned[1])).clamp(0.45, 1.5)
                    * (1.0 + self.slow[4] + noise(0.04))
                    * (1.0 - 0.62 * shut),
            }
        };
        let (mut left, mut right) = (one(0), one(1));
        let yaw = self.says[0] * seen[0] + self.off[0] + self.slow[5] + noise(0.01);
        let pitch = self.says[1] * seen[1] + self.off[1] + self.bend * seen[0].powi(2) + self.slow[6] + noise(0.015);
        let span = self.lens * 6.3 / eyes[2] * seen[0].cos() * (1.0 + noise(0.008));
        if let Some((side, beside, until)) = self.lost_iris() {
            let eye = if side == 0 { &mut left } else { &mut right };
            eye.iris[0] += beside;
            self.lost = (self.time < until).then_some((side, beside, until));
        }
        let [x, y] = [eyes[0] / eyes[2], eyes[1] / eyes[2]].map(|way| self.lens * way);
        let place = [0.5 + x, 0.5 + y * 16.0 / 9.0 * 0.6];
        Reading { time: self.time, left, right, yaw, pitch, roll: self.dice.noise(0.01), place, span }
    }

    /// How far their eyes are shut now: a blink of 0.1 to 0.3 s, or for as long as they want. They do not open at once.
    fn lids(&mut self, wanted: f64) -> f64 {
        if self.blink.is_none() && self.dice.roll() < self.blinks * PICTURE {
            self.blink = Some((self.time, self.dice.between(0.12, 0.28)));
        }
        self.shut += (wanted - self.shut).clamp(-0.08, 0.25);
        let Some((since, long)) = self.blink else { return self.shut };
        if self.time - since > long + 0.1 {
            self.blink = None;
        }
        let gone = (self.time - since - long / 2.0) / (long / 2.0);
        self.shut.max((1.3 * (-gone.powi(4)).exp()).min(1.0))
    }

    /// The wrong place lies beside the eye, and is taken for the iris for a picture or for some.
    fn lost_iris(&mut self) -> Option<(usize, f64, f64)> {
        if self.lost.is_none() && self.dice.roll() < self.wrong {
            let side = if self.dice.roll() < 0.8 { self.weak } else { 1 - self.weak };
            let beside = self.dice.between(0.1, 0.16) * if self.dice.roll() < 0.5 { 1.0 } else { -1.0 };
            self.lost = Some((side, beside, self.time + self.dice.between(0.0, 0.2)));
        }
        self.lost
    }

    /// They do what a lesson asks for, and say how long it took. They close their eyes when they are told to, and open them when
    /// they have heard the sound. `away`: when they are not in the picture.
    pub fn take(&mut self, lesson: &mut Lesson, away: std::ops::Range<f64>) -> f64 {
        let (began, mut opens, mut target) = (self.time, None, [0.5; 2]);
        let mut asked = None;
        while !lesson.is_over() && self.time - began < 300.0 {
            let shut = match lesson.page() {
                Page::Dot { place, .. } => {
                    target = place;
                    false
                }
                _ => {
                    let asked = *asked.get_or_insert(self.time);
                    self.closes && self.time - asked > 0.4 && opens.is_none_or(|then| self.time < then)
                }
            };
            let reading = self.looks_at(target, f64::from(u8::from(shut)));
            let reading = (!away.contains(&(self.time - began))).then_some(reading);
            lesson.see(reading.as_ref(), self.time);
            if lesson.wants_open_eyes(self.time) && opens.is_none() && self.dice.roll() < self.hears {
                opens = Some(self.time + self.dice.between(0.3, 0.7));
                self.turns = self.turns_later;
            }
        }
        self.time - began
    }
}
