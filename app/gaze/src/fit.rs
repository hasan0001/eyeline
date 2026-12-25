//! What Eyeline has learnt about one person's eyes: from a reading of their face to a place on the screen.
//!
//! It does not begin with nothing. Where somebody looks is how the head is turned plus how the eyes are turned in it, and how far
//! an eye is turned can be told from its iris. So there are two sums, across and down, and the lesson has to find little more than
//! how many heights of the screen one of them is. Who learns with a still head can move it later, and the other way round.

use crate::Place;
use crate::reading::Reading;
use serde::{Deserialize, Serialize};

/// They looked at a dot. `dot` is its place.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub dot: Place,
    pub reading: Reading,
}

/// A few dozen numbers. No picture can be made from them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fit {
    /// How far their eyes are open when they look at the screen, and when they are closed.
    pub open: f64,
    pub closed: Option<f64>,
    /// How far beside the place they look at it usually is, in heights of the screen.
    pub error: f64,
    /// How many heights the screen is wide.
    aspect: f64,
    usual: Usual,
    /// Of the signs, in the lesson.
    middle: [f64; 4],
    /// Heights to the right of the middle of the screen: a fixed part, and for each of the sum across, the sum down and yaw.
    across: [f64; 4],
    /// Heights below it: a fixed part, and for each of the sum down, the sum across and pitch.
    down: [f64; 4],
    /// Added at the end. It follows the person when they sit a little differently than when it was learnt.
    shift: Place,
}

/// How they sat in the lesson, and what their irises did.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Usual {
    left: [f64; 2],
    right: [f64; 2],
    /// When the irises moved differently by more than this, one of them was found in the wrong place.
    apart: [f64; 2],
    yaw: f64,
    pitch: f64,
    /// As it would be with the face straight to the camera.
    span: f64,
}

/// The iris goes round the middle of the eyeball at 12 mm, and an eye is 29 mm wide: so many radians for one width of the eye.
const EYE: f64 = 2.4;
/// The iris lies a little in front of the corners of the eye, so turning the head moves it too, and a part of that turn is in it
/// already.
const HEAD: f64 = 0.8;
/// How far the lesson may go away from all that, in heights of the screen for a radian. Each is a usual step and no limit.
const TRUST: [f64; 4] = [3.0, 5.0, 0.3, 0.0];
const YAW: f64 = 0.2;
const PITCH: f64 = 0.4;
/// People differ more from each other than one lesson may go away from it: so many times.
const PEOPLE: f64 = 1.8;

/// Eyes get narrower by themselves when they look down, and that is no blink: how far they are open there, when it is about 1 in
/// the middle of the screen. `down`: 0 to 1.
pub(crate) fn opens(down: f64) -> f64 {
    1.15 - 0.35 * down
}

/// Are their eyes open, and not just closing or opening? `usually`: how far they are open in the middle of the screen.
pub(crate) fn is_open(open: f64, usually: f64, down: f64) -> bool {
    open >= 0.7 * usually * opens(down)
}

pub(crate) fn middle(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut values: Vec<f64> = values.into_iter().collect();
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

/// What is known of one dot: its place in heights from the middle of the screen, and the middle of its signs.
struct Dot {
    at: [f64; 2],
    signs: [f64; 4],
    is_check: bool,
}

/// One direction: what each sign counts, and how unsure that is.
struct Line {
    counts: [f64; 4],
    doubt: [[f64; 4]; 4],
}

impl Fit {
    /// `aspect`: how many heights the screen is wide.
    pub fn learn(samples: &[Sample], aspect: f64) -> Option<Fit> {
        Self::learn_and_check(samples, &[], aspect)
    }

    /// Everything teaches, also what was only for checking. How good it is is told by guessing each dot from the others, and it is
    /// no better than at the dots for checking.
    pub(crate) fn learn_and_check(learnt: &[Sample], checked: &[Sample], aspect: f64) -> Option<Fit> {
        let open = middle(learnt.iter().chain(checked).map(|sample| sample.reading.open()));
        let mut dots: Vec<(Place, bool, Vec<&Reading>)> = Vec::new();
        for (samples, is_check) in [(learnt, false), (checked, true)] {
            for Sample { dot, reading } in samples {
                if !is_open(reading.open(), open, dot[1]) {
                    continue;
                }
                match dots.iter_mut().find(|known| known.0 == *dot) {
                    Some(known) => known.2.push(reading),
                    None => dots.push((*dot, is_check, vec![reading])),
                }
            }
        }
        dots.retain(|dot| dot.2.len() >= 5);
        if dots.len() < 6 {
            return None;
        }
        let usual = Usual::of(&dots.iter().flat_map(|dot| dot.2.iter().copied()).collect::<Vec<_>>());
        let dots: Vec<Dot> = dots
            .iter()
            .map(|(dot, is_check, readings)| {
                let signs: Vec<[f64; 4]> = readings.iter().map(|reading| usual.signs(reading)).collect();
                // The middle one, so that a glance elsewhere and a wrong find count nothing.
                let signs = std::array::from_fn(|sign| middle(signs.iter().map(|all| all[sign])));
                Dot { at: [(dot[0] - 0.5) * aspect, dot[1] - 0.5], signs, is_check: *is_check }
            })
            .collect();
        Some(Self::solve(&dots, usual, aspect, open))
    }

    fn solve(dots: &[Dot], usual: Usual, aspect: f64, open: f64) -> Fit {
        let count = dots.len() as f64;
        let mean = std::array::from_fn(|sign| dots.iter().map(|dot| dot.signs[sign]).sum::<f64>() / count);
        let rows: Vec<[[f64; 4]; 2]> = dots.iter().map(|dot| rows(&dot.signs, &mean)).collect();
        // One dot at which they looked elsewhere counts less, and how much each may be beside is not known before.
        let (mut weights, mut noise) = (vec![1.0; dots.len()], 0.05);
        let mut found = None;
        for _ in 0..5 {
            let (across, x) = Line::through(&rows, dots, &weights, noise, 0);
            let (down, y) = Line::through(&rows, dots, &weights, noise, 1);
            let misses: Vec<f64> = x.iter().zip(&y).map(|(x, y)| x.hypot(*y)).collect();
            let usually = middle(misses.iter().copied()).max(0.03);
            noise = (usually / 1.18).clamp(0.03, 0.12);
            weights = misses.iter().map(|miss| (2.0 * usually / miss.max(1e-9)).min(1.0).powi(2)).collect();
            found = Some((across, down, misses));
        }
        let (across, down, misses) = found.expect("five rounds");
        let average = misses.iter().sum::<f64>() / count;
        let checks: Vec<f64> = misses.iter().zip(dots).filter(|(_, dot)| dot.is_check).map(|(miss, _)| *miss).collect();
        let unsure = Self::unsure(&across, &down, &rows, aspect);
        let error = average.max(middle(checks)).hypot(PEOPLE * unsure);
        let (across, down) = (across.counts, down.counts);
        Fit { open, closed: None, error, aspect, usual, middle: mean, across, down, shift: [0.0; 2] }
    }

    /// How much more it may be beside when they move the head otherwise than in the lesson. Who turned the head to every dot has
    /// not shown what the eyes do, and must not be told that all is well.
    fn unsure(across: &Line, down: &Line, rows: &[[[f64; 4]; 2]], aspect: f64) -> f64 {
        let doubt = |rows: &[[[f64; 4]; 2]]| {
            rows.iter().map(|[x, y]| across.doubt(x) + down.doubt(y)).sum::<f64>() / rows.len() as f64
        };
        let ([_, a, b, _], [_, d, c, _]) = (across.counts, down.counts);
        let whole = a * d - b * c;
        if whole.abs() < 1e-3 {
            return 1.0;
        }
        let there = |head: f64| {
            let mut all = Vec::new();
            for (x, y) in (0..25).map(|spot| (0.1 + 0.2 * f64::from(spot % 5), 0.1 + 0.2 * f64::from(spot / 5))) {
                let (x, y) = ((x - 0.5) * aspect - across.counts[0], y - 0.5 - down.counts[0]);
                let (u, v) = ((d * x - b * y) / whole, (a * y - c * x) / whole);
                all.push([[1.0, u, v, head * u], [1.0, v, u, head * v]]);
            }
            doubt(&all)
        };
        (there(0.0).max(there(0.4)) - doubt(rows)).max(0.0).sqrt()
    }

    /// Where they look. It can lie beyond the edge.
    pub fn place(&self, reading: &Reading) -> Place {
        let [x, y] = rows(&self.usual.signs(reading), &self.middle);
        [0.5 + dot(&x, &self.across) / self.aspect + self.shift[0], 0.5 + dot(&y, &self.down) + self.shift[1]]
    }

    /// They have looked at `real` when it took them to look at `guess`. `trust`: 0 to 1, how sure that is.
    pub fn correct(&mut self, guess: Place, real: Place, trust: f64) {
        for side in 0..2 {
            self.shift[side] = (self.shift[side] + trust * (real[side] - guess[side])).clamp(-0.25, 0.25);
        }
    }
}

impl Usual {
    fn of(readings: &[&Reading]) -> Usual {
        let of = |sign: &dyn Fn(&Reading) -> f64| middle(readings.iter().map(|reading| sign(reading)));
        let (left, right) = ([0, 1].map(|way| of(&|r| r.left.iris[way])), [0, 1].map(|way| of(&|r| r.right.iris[way])));
        let apart = [0, 1].map(|way| {
            let usually = of(&|r| ((r.left.iris[way] - left[way]) - (r.right.iris[way] - right[way])).abs());
            (3.7 * usually).clamp(0.03, 0.06)
        });
        let yaw = of(&|r| r.yaw);
        Usual { left, right, apart, yaw, pitch: of(&|r| r.pitch), span: of(&|r| r.span / (r.yaw - yaw).cos()) }
    }

    /// The sums across and down, and how the head is turned.
    fn signs(&self, reading: &Reading) -> [f64; 4] {
        let [x, y] = self.iris(reading);
        let (yaw, pitch) = (reading.yaw - self.yaw, reading.pitch - self.pitch);
        // Who has moved away from the screen turns less for the same way on it.
        let far = (self.span * yaw.cos() / reading.span.max(1e-6)).clamp(0.5, 2.0);
        [(HEAD * yaw + EYE * x) * far, (HEAD * pitch + EYE * y) * far, yaw, pitch]
    }

    /// How far both irises have moved. Eyes move together: when one of them is far from the other one, it is an edge of glasses or
    /// a shadow, and the one that is nearer to where it usually is counts alone.
    fn iris(&self, reading: &Reading) -> [f64; 2] {
        let left = [0, 1].map(|way| reading.left.iris[way] - self.left[way]);
        let right = [0, 1].map(|way| reading.right.iris[way] - self.right[way]);
        let [x, y] = [0, 1].map(|way| (left[way] - right[way]) / self.apart[way]);
        let both = (3.0 - 2.0 * x.hypot(y)).clamp(0.0, 1.0);
        let far = |iris: [f64; 2]| iris[0].hypot(iris[1]);
        let nearer = if far(left) <= far(right) { left } else { right };
        [0, 1].map(|way| nearer[way] + both * ((left[way] + right[way]) / 2.0 - nearer[way]))
    }
}

/// What counts across and what counts down.
fn rows(signs: &[f64; 4], middle: &[f64; 4]) -> [[f64; 4]; 2] {
    let [u, v, yaw, pitch] = std::array::from_fn(|sign| signs[sign] - middle[sign]);
    [[1.0, u, v, yaw], [1.0, v, u, pitch]]
}

fn dot(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

impl Line {
    /// Least squares, held back by `TRUST`. Also how far beside each dot it would be if that dot had not been learnt.
    fn through(rows: &[[[f64; 4]; 2]], dots: &[Dot], weights: &[f64], noise: f64, way: usize) -> (Line, Vec<f64>) {
        let trust = [TRUST[0], TRUST[1], TRUST[2], [YAW, PITCH][way]];
        let mut table = [[0.0; 4]; 4];
        let mut goal = [0.0; 4];
        for ((row, dot), weight) in rows.iter().zip(dots).zip(weights) {
            let (row, share) = (&row[way], weight / (noise * noise));
            for a in 0..4 {
                goal[a] += row[a] * dot.at[way] * share;
                for b in 0..4 {
                    table[a][b] += row[a] * row[b] * share;
                }
            }
        }
        for sign in 0..4 {
            table[sign][sign] += trust[sign].powi(-2);
        }
        let doubt = inverse(table);
        let line = Line { counts: std::array::from_fn(|sign| dot(&doubt[sign], &goal)), doubt };
        let misses = rows.iter().zip(dots).zip(weights).map(|((row, at), weight)| {
            let own = weight * line.doubt(&row[way]) / (noise * noise);
            (at.at[way] - dot(&row[way], &line.counts)) / (1.0 - own).max(0.05)
        });
        let misses = misses.collect();
        (line, misses)
    }

    fn doubt(&self, row: &[f64; 4]) -> f64 {
        (0..4).map(|a| row[a] * dot(&self.doubt[a], row)).sum()
    }
}

/// `TRUST` makes sure that there is one.
fn inverse(mut table: [[f64; 4]; 4]) -> [[f64; 4]; 4] {
    let mut out: [[f64; 4]; 4] = std::array::from_fn(|a| std::array::from_fn(|b| f64::from(u8::from(a == b))));
    for step in 0..4 {
        let by = 1.0 / table[step][step];
        for column in 0..4 {
            table[step][column] *= by;
            out[step][column] *= by;
        }
        for row in (0..4).filter(|row| *row != step) {
            let times = table[row][step];
            for column in 0..4 {
                table[row][column] -= times * table[step][column];
                out[row][column] -= times * out[step][column];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
