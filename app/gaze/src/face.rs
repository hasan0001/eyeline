//! Finds the eyes in a picture, with Google's face model on this computer. See `../face-model.py`.

use crate::Picture;
use crate::reading::{Eye, Reading};
use eye_runtime::{Fault, runtime};
use ort::inputs;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::TensorRef;
use std::path::Path;

type Point = [f64; 2];

/// How wide and high the picture is in which a face is looked for, and the one in which it is marked.
const FINDS: usize = 128;
const MARKS: usize = 256;
/// So sure it has to be that there is a face, and then that what it has marked is one. The first is a share, the second a number
/// that is about 17 for a face from the front, 2 from the side, and far below 0 for a hand or a bag.
const FOUND: f32 = 0.5;
const SURE: f32 = 0.0;
/// So many seconds after it was not found, a face is looked for again.
const AGAIN: f64 = 0.12;
/// At first the crop only fits roughly.
const LIKELY: f32 = -5.0;

/// The corners of an eye, and the line around it from one to the other below and back above. "Left" is left in the picture.
const LEFT: [usize; 16] = [33, 7, 163, 144, 145, 153, 154, 155, 133, 173, 157, 158, 159, 160, 161, 246];
const RIGHT: [usize; 16] = [362, 382, 381, 380, 374, 373, 390, 249, 263, 466, 388, 387, 386, 385, 384, 398];
/// The middle of the iris, and four points on its edge.
const LEFT_IRIS: usize = 468;
const RIGHT_IRIS: usize = 473;
/// The sides of the face, the top of the forehead and the chin.
const SIDES: [usize; 2] = [234, 454];
const ENDS: [usize; 2] = [10, 152];
const POINTS: usize = 478;

/// A square of the picture that holds the face, turned as the head is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Crop {
    middle: Point,
    size: f64,
    turn: f64,
}

impl Crop {
    /// From 0 to 1 in the crop to a pixel of the picture.
    fn outside(&self, at: Point) -> Point {
        let (x, y, sin, cos) = ((at[0] - 0.5) * self.size, (at[1] - 0.5) * self.size, self.turn.sin(), self.turn.cos());
        [self.middle[0] + x * cos - y * sin, self.middle[1] + x * sin + y * cos]
    }

    /// Around these points, half as large again. `eyes`: the outer corners, which are level in the crop.
    fn around(points: impl Iterator<Item = Point>, eyes: [Point; 2]) -> Crop {
        let turn = (eyes[1][1] - eyes[0][1]).atan2(eyes[1][0] - eyes[0][0]);
        let (sin, cos) = turn.sin_cos();
        let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
        for [x, y] in points {
            for (side, value) in [x * cos + y * sin, y * cos - x * sin].into_iter().enumerate() {
                (low[side], high[side]) = (low[side].min(value), high[side].max(value));
            }
        }
        let (x, y) = ((low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0);
        let size = 1.5 * (high[0] - low[0]).max(high[1] - low[1]);
        Crop { middle: [x * cos - y * sin, x * sin + y * cos], size, turn }
    }
}

pub struct Finder {
    find: Session,
    marks: Session,
    /// Where the face was in the last picture. It is looked for only when it is lost.
    crop: Option<Crop>,
    /// When it was looked for last without being found, and in which part of the picture.
    looked: Option<(f64, usize)>,
    input: Vec<f32>,
}

impl Finder {
    /// `library` is that of ONNX Runtime. `folder` holds `find.onnx` and `marks.onnx`.
    pub fn open(library: &Path, folder: &Path) -> Result<Finder, Fault> {
        let network = |name: &str| -> Result<Session, Fault> {
            Ok(Session::builder(&runtime(library)?)?
                .with_optimization_level(GraphOptimizationLevel::All)?
                // One is quick enough, and the apps in front need the others.
                .with_intra_threads(1)?
                .with_intra_op_spinning(false)?
                .commit_from_file(folder.join(name))?)
        };
        Ok(Finder {
            find: network("find.onnx")?,
            marks: network("marks.onnx")?,
            crop: None,
            looked: None,
            input: Vec::new(),
        })
    }

    /// None when there is no face. `time`: of the picture, in seconds.
    pub fn read(&mut self, picture: &Picture, time: f64) -> Option<Reading> {
        if picture.width < 32 || picture.height < 32 || picture.rgb.len() < 3 * picture.width * picture.height {
            return None;
        }
        // Where it was, or else where it is now.
        let had_one = self.crop.is_some();
        let kept = self.crop.take().and_then(|crop| self.mark(picture, crop, SURE));
        let is_soon = self.looked.is_some_and(|(last, _)| (0.0..AGAIN).contains(&(time - last)));
        if kept.is_none() && !had_one && is_soon {
            return None;
        }
        let points = kept.or_else(|| {
            let crop = self.look(picture, time)?;
            let roughly = self.mark(picture, crop, LIKELY)?;
            self.mark(picture, around(&roughly), SURE)
        })?;
        self.crop = Some(around(&points));
        reading(&points, picture, time)
    }

    /// Looks for the nearest face: in the whole picture, and in three squares along it, for one that is far away.
    /// It looks at one of these for each picture, so that an empty chair costs next to nothing.
    fn look(&mut self, picture: &Picture, time: f64) -> Option<Crop> {
        let (wide, high) = (picture.width as f64, picture.height as f64);
        let (long, short) = (wide.max(high), wide.min(high));
        let square = |part: f64| {
            let along = short / 2.0 + part * (long - short);
            Crop { middle: if wide > high { [along, high / 2.0] } else { [wide / 2.0, along] }, size: short, turn: 0.0 }
        };
        let whole = Crop { middle: [wide / 2.0, high / 2.0], size: long, turn: 0.0 };
        let parts = [whole, square(0.5), square(0.0), square(1.0)];
        let next = self.looked.map_or(0, |(_, last)| (last + 1) % parts.len());
        let found = self.look_in(picture, parts[next]);
        self.looked = if found.is_some() { None } else { Some((time, next)) };
        found
    }

    fn look_in(&mut self, picture: &Picture, part: Crop) -> Option<Crop> {
        cut(picture, part, FINDS, [-1.0, 1.0], &mut self.input);
        let input = TensorRef::from_array_view(([1usize, 3, FINDS, FINDS], &*self.input)).ok()?;
        let found = self.find.run(inputs![input]).ok()?;
        let numbers = |name: &str| found.get(name)?.try_extract_tensor::<f32>().ok().map(|(_, numbers)| numbers);
        let (places, scores) = (numbers("places")?, numbers("scores")?);
        if places.len() != 896 * 16 || scores.len() != 896 {
            return None;
        }
        let near = |number: usize| {
            let sure = 1.0 / (1.0 + (-scores[number].clamp(-100.0, 100.0)).exp());
            // Who sits at the computer is nearest, so their face is the widest.
            (sure >= FOUND).then(|| sure * places[16 * number + 2])
        };
        let (best, _) =
            (0..896).filter_map(|number| Some((number, near(number)?))).max_by(|a, b| a.1.total_cmp(&b.1))?;
        let (place, start) = (&places[16 * best..16 * best + 16], anchor(best));
        let at =
            |field: usize| part.outside([0, 1].map(|side| f64::from(place[field + side]) / FINDS as f64 + start[side]));
        let (middle, eyes) = (at(0), [at(4), at(6)]);
        let size = 1.5 * f64::from(place[2].max(place[3])) / FINDS as f64 * part.size;
        let turn = (eyes[1][1] - eyes[0][1]).atan2(eyes[1][0] - eyes[0][0]);
        (size > 24.0).then_some(Crop { middle, size, turn })
    }

    /// The points of the face in this part of the picture: across, down and away from the camera, all in pixels.
    fn mark(&mut self, picture: &Picture, crop: Crop, sure_enough: f32) -> Option<Vec<[f64; 3]>> {
        cut(picture, crop, MARKS, [0.0, 1.0], &mut self.input);
        let input = TensorRef::from_array_view(([1usize, 3, MARKS, MARKS], &*self.input)).ok()?;
        let found = self.marks.run(inputs![input]).ok()?;
        let numbers = |name: &str| found.get(name)?.try_extract_tensor::<f32>().ok().map(|(_, numbers)| numbers);
        let (points, sure, unit) = (numbers("points")?, numbers("sure")?, 1.0 / MARKS as f64);
        if points.len() != 3 * POINTS || *sure.first()? < sure_enough {
            return None;
        }
        let place = |one: &[f32; 3]| {
            let [x, y] = crop.outside([f64::from(one[0]) * unit, f64::from(one[1]) * unit]);
            [x, y, f64::from(one[2]) * unit * crop.size]
        };
        Some(points.as_chunks().0.iter().map(place).collect())
    }
}

/// Where the network begins to count for each of its 896 places: two for each field of 16 by 16, and six for each of 8 by 8.
fn anchor(number: usize) -> Point {
    let (field, many) = if number < 512 { (number / 2, 16) } else { ((number - 512) / 6, 8) };
    [(field % many) as f64, (field / many) as f64].map(|at| (at + 0.5) / many as f64)
}

/// This part of the picture, `wide` pixels wide and high: all of red, then green, then blue. Beyond the edge it is black.
fn cut(picture: &Picture, crop: Crop, wide: usize, [low, high]: [f32; 2], to: &mut Vec<f32>) {
    /// So many parts has the way from one pixel to the next. Whole numbers are much quicker here.
    const PARTS: i64 = 1 << 8;
    let (plane, step) = (wide * wide, crop.size / wide as f64);
    to.clear();
    to.resize(3 * plane, low);
    // Each place is read between four pixels. There are several places for each pixel of the result when it is made much
    // smaller, or thin lines would come and go.
    let fine = (step / 2.2).ceil().clamp(1.0, 5.0) as usize;
    let share = (high - low) / (255.0 * (fine * fine) as f32 * (PARTS * PARTS) as f32);
    let ([ox, oy], unit) = (crop.outside([0.0, 0.0]), 1.0 / (wide * fine) as f64);
    let ([ax, ay], [dx, dy]) = (crop.outside([unit, 0.0]), crop.outside([0.0, unit]));
    let (across, down) = ([ax - ox, ay - oy], [dx - ox, dy - oy]);
    let whole = |value: f64| (value * (PARTS << 16) as f64) as i64;
    let steps = across.map(whole);
    let ends = [(picture.width as i64 - 1) * PARTS, (picture.height as i64 - 1) * PARTS];
    let (red, others) = to.split_at_mut(plane);
    let (green, blue) = others.split_at_mut(plane);
    for row in 0..wide * fine {
        let r = row as f64 + 0.5;
        let mut x = whole(ox + across[0] * 0.5 + down[0] * r - 0.5);
        let mut y = whole(oy + across[1] * 0.5 + down[1] * r - 0.5);
        let start = row / fine * wide;
        for column in 0..wide * fine {
            let (px, py) = (x >> 16, y >> 16);
            (x, y) = (x + steps[0], y + steps[1]);
            if px < 0 || py < 0 || px >= ends[0] || py >= ends[1] {
                continue;
            }
            let (right, below) = ((px % PARTS) as u32, (py % PARTS) as u32);
            let at = 3 * ((py / PARTS) as usize * picture.width + (px / PARTS) as usize);
            let under = at + 3 * picture.width;
            let (Some(above), Some(beneath)) = (picture.rgb.get(at..at + 6), picture.rgb.get(under..under + 6)) else {
                continue;
            };
            let (left, over) = (PARTS as u32 - right, PARTS as u32 - below);
            let value = |colour: usize| {
                let above = u32::from(above[colour]) * left + u32::from(above[colour + 3]) * right;
                let beneath = u32::from(beneath[colour]) * left + u32::from(beneath[colour + 3]) * right;
                (above * over + beneath * below) as f32 * share
            };
            let place = start + column / fine;
            red[place] += value(0);
            green[place] += value(1);
            blue[place] += value(2);
        }
    }
}

fn around(points: &[[f64; 3]]) -> Crop {
    let flat = |point: &[f64; 3]| [point[0], point[1]];
    Crop::around(points.iter().map(flat), [flat(&points[LEFT[0]]), flat(&points[RIGHT[8]])])
}

fn reading(points: &[[f64; 3]], picture: &Picture, time: f64) -> Option<Reading> {
    let flat = |number: usize| [points[number][0], points[number][1]];
    let (left, one) = eye(&LEFT.map(flat), flat(LEFT_IRIS))?;
    let (right, other) = eye(&RIGHT.map(flat), flat(RIGHT_IRIS))?;
    let (wide, high) = (picture.width as f64, picture.height as f64);
    let way = |[from, to]: [usize; 2]| [0, 1, 2].map(|side| points[to][side] - points[from][side]);
    let (across, down) = (way(SIDES), way(ENDS));
    Some(Reading {
        time,
        left,
        right,
        // Who turns to one side moves the cheek there away from the camera, and who looks down the chin.
        yaw: across[2].atan2(across[0].hypot(across[1])),
        pitch: down[2].atan2(down[0].hypot(down[1])),
        roll: across[1].atan2(across[0]),
        place: [(one[0] + other[0]) / 2.0 / wide, (one[1] + other[1]) / 2.0 / high],
        span: (other[0] - one[0]).hypot(other[1] - one[1]) / wide,
    })
}

/// From the line around an eye, which begins at one corner and has the other one in the middle. Also gives its middle.
fn eye(line: &[Point; 16], iris: Point) -> Option<(Eye, Point)> {
    let (from, to) = (line[0], line[8]);
    let (way, middle) = ([to[0] - from[0], to[1] - from[1]], [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0]);
    let wide = way[0].hypot(way[1]);
    if wide < 4.0 {
        return None;
    }
    let along = way.map(|side| side / wide);
    let off = [iris[0] - middle[0], iris[1] - middle[1]];
    let area: f64 = (0..16).map(|n| (line[n], line[(n + 1) % 16])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum();
    let iris = [off[0] * along[0] + off[1] * along[1], off[1] * along[0] - off[0] * along[1]].map(|side| side / wide);
    Some((Eye { iris, open: area.abs() / 2.0 / (wide * wide) }, middle))
}
