use super::*;
use crate::reading::sitter::Dice;

/// An eye as a webcam shows it: soft, grainy, with the upper lid over the iris.
struct DrawnEye {
    centre: [f64; 2],
    width: f64,
    dark: f64,
    white: f64,
    glint: bool,
    pupil: bool,
}

const SIZE: usize = 120;
const RADIUS: f64 = 9.5;

impl DrawnEye {
    fn at(centre: [f64; 2]) -> DrawnEye {
        DrawnEye { centre, width: 50.0, dark: 60.0, white: 175.0, glint: true, pupil: true }
    }

    fn pixels(&self, dice: &mut Dice) -> Vec<u8> {
        let mut out = Vec::with_capacity(SIZE * SIZE);
        for (y, x) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (y as f64, x as f64))) {
            let parts = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
            let light: f64 = parts.iter().map(|(dx, dy)| self.light(x + dx, y + dy)).sum();
            out.push((light / 4.0 + dice.noise(4.0)).clamp(0.0, 255.0) as u8);
        }
        out
    }

    fn light(&self, x: f64, y: f64) -> f64 {
        let middle = SIZE as f64 / 2.0;
        let across = (x - middle) / (self.width / 2.0);
        let bow = 1.0 - across * across;
        if bow <= 0.0 || y < middle - 7.0 * bow || y > middle + 8.0 * bow {
            return 150.0;
        }
        let (x, y) = (x - self.centre[0], y - self.centre[1]);
        let at = (x - 0.5).hypot(y - 0.5);
        if self.glint && (x - 3.0).hypot(y + 2.0) < 1.6 {
            return 240.0;
        }
        if self.pupil && at < RADIUS * 0.4 {
            return 25.0;
        }
        // The edge is about two pixels soft.
        self.dark + (self.white - self.dark) * ((at - RADIUS) / 2.0 + 0.5).clamp(0.0, 1.0)
    }

    fn found(&self, dice: &mut Dice, near: [f64; 2], radius: Option<f64>) -> Option<Iris> {
        let bytes = self.pixels(dice);
        Iris::find(&Grey { bytes: &bytes, width: SIZE, height: SIZE, row: SIZE }, near, self.width, radius)
    }
}

#[test]
fn the_iris_is_found_between_the_pixels() {
    let mut dice = Dice(42);
    let mut beside = 0.0;
    for step in 0..40 {
        let real = [56.0 + 8.0 * dice.roll(), 59.0 + 2.0 * dice.roll()];
        // What is known before is up to three pixels wrong.
        let near = [real[0] + if step % 2 == 0 { 3.0 } else { -3.0 }, real[1] + 1.0];
        let found = DrawnEye::at(real).found(&mut dice, near, None).expect("an iris");
        beside += (found.centre[0] - real[0]).abs() / 40.0;
        assert!((found.radius - RADIUS).abs() < 1.6, "{found:?}");
    }
    assert!(beside < 0.25, "{beside} of a pixel beside it on average");
}

#[test]
fn a_step_of_half_a_pixel_is_seen() {
    let mut dice = Dice(42);
    let mut place = |x: f64| {
        let eye = DrawnEye::at([x, 60.0]);
        (0..8).map(|_| eye.found(&mut dice, [60.0, 60.0], Some(9.5)).expect("an iris").centre[0]).sum::<f64>() / 8.0
    };
    let step = place(60.5) - place(60.0);
    assert!((step - 0.5).abs() < 0.15, "{step}");
}

#[test]
fn skin_has_no_iris() {
    let mut dice = Dice(42);
    let skin = DrawnEye { dark: 150.0, white: 150.0, glint: false, pupil: false, ..DrawnEye::at([60.0; 2]) };
    assert_eq!(skin.found(&mut dice, [60.0; 2], None), None);
    let far_away = DrawnEye { width: 12.0, ..DrawnEye::at([60.0; 2]) };
    assert_eq!(far_away.found(&mut dice, [60.0; 2], None), None);
}

/// The picture may be smaller than what is looked for, and its lines may be longer than it is wide.
#[test]
fn the_edge_of_the_picture_is_no_problem() {
    let bytes: Vec<u8> = (0..40 * 30).map(|at| (at % 40) as u8).collect();
    let grey = Grey { bytes: &bytes, width: 32, height: 30, row: 40 };
    assert_eq!((grey.at(3.5, 7.0), grey.at(-5.0, 100.0)), (3.5, 0.0));
    assert!(grey.at(500.0, -3.0) > 30.9);
    for near in [[0.0, 0.0], [31.0, 29.0], [-90.0, 400.0]] {
        Iris::find(&grey, near, 40.0, None);
    }
    assert_eq!(Iris::find(&Grey { bytes: &[], width: 0, height: 0, row: 0 }, [0.0; 2], 40.0, None), None);
}

#[test]
fn a_tilted_head_changes_nothing() {
    // An almond, 40 wide and 12 high, with the iris a quarter of it to the right and a little below the middle.
    let turned = |[x, y]: [f64; 2], by: f64| [100.0 + x * by.cos() - y * by.sin(), 50.0 + x * by.sin() + y * by.cos()];
    let almond = [[-20.0, 0.0], [-8.0, -6.0], [8.0, -6.0], [20.0, 0.0], [8.0, 6.0], [-8.0, 6.0]];
    for by in [0.0, 0.3, -0.4] {
        let eye = Outline::new(&almond.map(|point| turned(point, by))).unwrap();
        let [x, y] = eye.inside(turned([10.0, 2.0], by));
        assert!((x - 0.25).abs() < 1e-9 && (y - 0.05).abs() < 1e-9, "{x} {y}");
        assert!((eye.width - 40.0).abs() < 1e-9 && (eye.open - 0.21).abs() < 1e-9, "{eye:?}");
        assert!((eye.middle[0] - 100.0).abs() < 1e-9 && (eye.middle[1] - 50.0).abs() < 1e-9);
    }
    assert_eq!(Outline::new(&almond[..5]), None);
    assert_eq!(Outline::new(&[[3.0, 3.0]; 8]), None);
}
