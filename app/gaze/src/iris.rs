//! Finds the iris between the pixels, and measures the line around an eye.

/// The brightness of a picture, `row` bytes from one line to the next. It only points into it.
#[derive(Clone, Copy, Debug)]
pub struct Grey<'a> {
    pub bytes: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub row: usize,
}

impl Grey<'_> {
    /// Between the pixels too. Beyond the edge it is as at the edge.
    pub fn at(&self, x: f64, y: f64) -> f64 {
        let (x, y) = (x.max(0.0).min(self.width as f64 - 1.001), y.max(0.0).min(self.height as f64 - 1.001));
        let (left, top) = (x as usize, y as usize);
        let (right, down) = (x - left as f64, y - top as f64);
        let above = top * self.row + left;
        let light = |at: usize| f64::from(self.bytes[at]);
        (light(above) * (1.0 - right) + light(above + 1) * right) * (1.0 - down)
            + (light(above + self.row) * (1.0 - right) + light(above + self.row + 1) * right) * down
    }
}

/// The round edge between the dark iris and the white of the eye.
///
/// A webcam shows an eye 40 to 60 pixels wide, and the whole way from one edge of the screen to the other moves the iris by about
/// 12 of them. So a whole pixel is far too coarse, and the edge is found between the pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Iris {
    pub centre: [f64; 2],
    pub radius: f64,
    /// How clear the edge is, in steps of brightness.
    pub clear: f64,
}

impl Iris {
    /// `near`: about where it is. `eye`: how wide the eye is, in pixels. `radius`: what it was in the pictures before.
    pub fn find(picture: &Grey, near: [f64; 2], eye: f64, radius: Option<f64>) -> Option<Iris> {
        if eye.is_nan() || eye < 16.0 || picture.width < 2 || picture.height < 2 {
            return None;
        }
        // An iris is about 12 mm wide and an eye 30.
        let sizes: Vec<f64> = match radius {
            Some(radius) => vec![radius * 0.95, radius, radius * 1.05],
            None => steps(eye * 0.16, eye * 0.25, (eye * 0.012).max(0.4)),
        };
        let mut best = Iris { centre: near, radius: sizes[0], clear: f64::NEG_INFINITY };
        let edge = |centre: [f64; 2], radius: f64| edge(picture, centre, radius);
        let look = |best: &mut Iris, centre: [f64; 2], radius: f64| {
            let clear = edge(centre, radius);
            if clear > best.clear {
                *best = Iris { centre, radius, clear };
            }
        };
        let (wide, high) = (eye * 0.16, eye * 0.1);
        for y in steps(-high, high, 1.0) {
            for x in steps(-wide, wide, 1.0) {
                for size in &sizes {
                    look(&mut best, [near[0] + x, near[1] + y], *size);
                }
            }
        }
        for step in [0.5, 0.25, 0.125] {
            let Iris { centre: [x, y], radius: size, .. } = best;
            for (across, down) in (0..9).map(|spot| (f64::from(spot % 3 - 1), f64::from(spot / 3 - 1))) {
                look(&mut best, [x + step * across, y + step * down], size);
            }
            if radius.is_none() {
                for other in [-step, step] {
                    let Iris { centre, radius, .. } = best;
                    look(&mut best, centre, radius + other);
                }
            }
        }
        // At the end of the search it is the edge of a lid, of a brow or of glasses.
        let Iris { centre: [x, y], radius: size, clear } = best;
        if clear <= 6.0 || (x - near[0]).abs() >= wide - 0.5 || (y - near[1]).abs() >= high - 0.5 {
            return None;
        }
        // The top of the hill lies between the last steps.
        let top = |before: f64, after: f64| {
            let bend = before - 2.0 * clear + after;
            if bend < -1e-6 { ((before - after) / (2.0 * bend)).clamp(-1.0, 1.0) * 0.25 } else { 0.0 }
        };
        let across = top(edge([x - 0.25, y], size), edge([x + 0.25, y], size));
        let down = top(edge([x, y - 0.25], size), edge([x, y + 0.25], size));
        Some(Iris { centre: [x + across, y + down], ..best })
    }
}

fn steps(from: f64, to: f64, by: f64) -> Vec<f64> {
    (0..).map(|step| from + f64::from(step) * by).take_while(|value| *value <= to).collect()
}

/// Only the sides: the lids cover the top and the bottom. Cosine and sine of -40 to 40 degrees.
const SIDES: [[f64; 2]; 9] = [
    [0.766044443118978, -0.6427876096865393],
    [0.8660254037844387, -0.5],
    [0.9396926207859084, -0.3420201433256687],
    [0.984807753012208, -0.17364817766693033],
    [1.0, 0.0],
    [0.984807753012208, 0.17364817766693033],
    [0.9396926207859084, 0.3420201433256687],
    [0.8660254037844387, 0.5],
    [0.766044443118978, 0.6427876096865393],
];

/// How much brighter it is just outside of the circle than just inside.
fn edge(picture: &Grey, [x, y]: [f64; 2], radius: f64) -> f64 {
    let side = |way: f64| {
        let steps = SIDES.iter().map(|[along, down]| {
            let light = |share: f64| picture.at(x + way * along * radius * share, y + down * radius * share);
            light(1.18) - light(0.82)
        });
        steps.sum::<f64>() / SIDES.len() as f64
    };
    (side(1.0) + side(-1.0)) / 2.0
}

/// The line around an eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    /// Between the corners.
    pub middle: [f64; 2],
    pub width: f64,
    /// What is inside of the line, spread over the width, in widths.
    pub open: f64,
    along: [f64; 2],
}

impl Outline {
    pub fn new(edge: &[[f64; 2]]) -> Option<Outline> {
        let first = edge.iter().min_by(|a, b| a[0].total_cmp(&b[0]))?;
        let last = edge.iter().max_by(|a, b| a[0].total_cmp(&b[0]))?;
        let line = [last[0] - first[0], last[1] - first[1]];
        let width = line[0].hypot(line[1]);
        if edge.len() < 6 || width.is_nan() || width <= 1.0 {
            return None;
        }
        // One point that is wrong counts little.
        let next = edge.iter().cycle().skip(1);
        let area: f64 = edge.iter().zip(next).map(|(one, next)| one[0] * next[1] - next[0] * one[1]).sum();
        Some(Outline {
            middle: [(first[0] + last[0]) / 2.0, (first[1] + last[1]) / 2.0],
            width,
            open: area.abs() / 2.0 / (width * width),
            along: line.map(|way| way / width),
        })
    }

    /// Seen from the middle, in widths of the eye.
    pub fn inside(&self, place: [f64; 2]) -> [f64; 2] {
        let way = [place[0] - self.middle[0], place[1] - self.middle[1]];
        let [x, y] = self.along;
        [(way[0] * x + way[1] * y) / self.width, (way[1] * x - way[0] * y) / self.width]
    }
}

#[cfg(test)]
mod tests;
