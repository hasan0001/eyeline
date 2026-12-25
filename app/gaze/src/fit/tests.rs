use super::*;
use crate::reading::sitter::Sitter;

const DOTS: [Place; 13] = [
    [0.5, 0.5],
    [0.06, 0.08],
    [0.94, 0.08],
    [0.94, 0.92],
    [0.06, 0.92],
    [0.5, 0.08],
    [0.94, 0.5],
    [0.5, 0.92],
    [0.06, 0.5],
    [0.28, 0.29],
    [0.72, 0.29],
    [0.72, 0.71],
    [0.28, 0.71],
];
const OTHERS: [Place; 4] = [[0.2, 0.2], [0.8, 0.35], [0.35, 0.8], [0.62, 0.6]];

/// They have arrived at each place, and so many pictures are taken there.
fn samples(sitter: &mut Sitter, dots: &[Place], pictures: usize) -> Vec<Sample> {
    let mut all = Vec::new();
    for dot in dots {
        for picture in 0..pictures + 20 {
            let reading = sitter.looks_at(*dot, 0.0);
            if picture >= 20 {
                all.push(Sample { dot: *dot, reading });
            }
        }
    }
    all
}

fn learn(sitter: &mut Sitter) -> Fit {
    let samples = samples(sitter, &DOTS, 24);
    Fit::learn(&samples, sitter.aspect).expect("enough dots")
}

/// How far beside places that were not learnt, in heights of the screen.
fn miss(fit: &Fit, sitter: &mut Sitter) -> f64 {
    let misses = OTHERS.map(|place| {
        let mut seen = samples(sitter, &[place], 24);
        // Not what it sees in a blink.
        seen.retain(|one| is_open(one.reading.open(), fit.open, place[1]));
        let seen: Vec<Place> = seen.iter().map(|one| fit.place(&one.reading)).collect();
        let [x, y] = [0, 1].map(|way| middle(seen.iter().map(|at| at[way])));
        ((x - place[0]) * sitter.aspect).hypot(y - place[1])
    });
    misses.iter().sum::<f64>() / 4.0
}

/// Of twenty people, in the middle.
fn usual_miss(learns: impl Fn(&mut Sitter), looks: impl Fn(&mut Sitter)) -> f64 {
    middle((0..20).map(|seed| {
        let mut sitter = Sitter::new(seed);
        learns(&mut sitter);
        let fit = learn(&mut sitter);
        looks(&mut sitter);
        miss(&fit, &mut sitter)
    }))
}

#[test]
fn it_learns_where_somebody_looks() {
    let mut sitter = Sitter::perfect();
    sitter.noise = 0.5;
    let fit = learn(&mut sitter);
    let miss = miss(&fit, &mut sitter);
    // On a screen of 30 cm height this is 1.5 cm.
    assert!(miss < 0.05, "{miss}");
    assert!(fit.error < 0.07, "{}", fit.error);
}

/// Somebody did that in the first real lesson: the head went to each dot, and later only the eyes moved. It was half of the
/// screen beside.
#[test]
fn who_turns_the_head_while_learning_can_keep_it_still_later() {
    let miss = usual_miss(|sitter| sitter.turns = 0.9, |sitter| sitter.turns = 0.0);
    assert!(miss < 0.13, "{miss}");
}

#[test]
fn who_keeps_the_head_still_while_learning_can_move_it_later() {
    let little = usual_miss(|sitter| sitter.turns = 0.0, |sitter| sitter.turns = 0.3);
    assert!(little < 0.08, "{little}");
    let much = usual_miss(|sitter| sitter.turns = 0.0, |sitter| sitter.turns = 0.9);
    assert!(much < 0.13, "{much}");
}

#[test]
fn an_iris_in_the_wrong_place_does_little_harm() {
    let wrong = |much: f64| usual_miss(|sitter| sitter.wrong = much, |_| {});
    let (without, with) = (wrong(0.0), wrong(0.15));
    assert!(with < without + 0.03, "{without} without, {with} with");
    // One picture, long after the lesson: the left iris jumps by an eighth of the eye, which is a third of the screen.
    let mut sitter = Sitter::perfect();
    sitter.noise = 0.3;
    let fit = learn(&mut sitter);
    let seen = samples(&mut sitter, &[[0.4, 0.6]], 1)[0].reading;
    for beside in [-0.13, 0.13, -0.2] {
        let mut wrong = seen;
        wrong.left.iris[0] += beside;
        let (real, guess) = (fit.place(&seen), fit.place(&wrong));
        assert!((real[0] - guess[0]).abs() < 0.05, "{beside}: {real:?} {guess:?}");
    }
}

#[test]
fn what_it_says_about_itself_is_honest() {
    for (noise, careless) in [(0.5, 0.0), (1.0, 0.0), (2.0, 0.03)] {
        let mut worse = 0;
        for seed in 0..20 {
            let mut sitter = Sitter::new(seed);
            (sitter.noise, sitter.careless) = (noise, careless);
            let fit = learn(&mut sitter);
            sitter.careless = 0.0;
            worse += usize::from(miss(&fit, &mut sitter) > 1.6 * fit.error + 0.01);
        }
        assert!(worse <= 2, "{worse} of 20 are much further beside than it says, with a noise of {noise}");
    }
}

/// Their eyes were hardly moved in the lesson, so nobody can know how well it goes when they are.
#[test]
fn who_turned_the_head_is_not_told_that_all_is_well() {
    let says = |turns: f64| {
        middle((0..20).map(|seed| {
            let mut sitter = Sitter::new(seed);
            sitter.turns = turns;
            learn(&mut sitter).error
        }))
    };
    let (still, turned) = (says(0.0), says(0.9));
    assert!(still < 0.08 && turned > 1.4 * still, "{still} {turned}");
}

#[test]
fn blinks_while_learning_do_no_harm() {
    let miss = usual_miss(|sitter| sitter.blinks = 1.0, |sitter| sitter.blinks = 0.0);
    assert!(miss < 0.075, "{miss}");
}

#[test]
fn looking_elsewhere_at_one_dot_does_little_harm() {
    let mut sitter = Sitter::perfect();
    sitter.noise = 0.5;
    let mut samples = samples(&mut sitter, &DOTS, 24);
    // At the lower right they still look at the middle.
    let middle: Vec<Reading> = samples[..24].iter().map(|sample| sample.reading).collect();
    for (sample, reading) in samples.iter_mut().filter(|sample| sample.dot == [0.94, 0.92]).zip(middle) {
        sample.reading = reading;
    }
    let miss = miss(&Fit::learn(&samples, sitter.aspect).unwrap(), &mut sitter);
    assert!(miss < 0.08, "{miss}");
}

/// Some cameras, and OBS, show a mirror.
#[test]
fn a_mirrored_picture_is_no_problem() {
    let mut sitter = Sitter::perfect();
    let mirrored = |reading: &mut Reading| {
        std::mem::swap(&mut reading.left, &mut reading.right);
        (reading.left.iris[0], reading.right.iris[0]) = (-reading.left.iris[0], -reading.right.iris[0]);
        (reading.yaw, reading.place[0]) = (-reading.yaw, 1.0 - reading.place[0]);
    };
    let mut samples = samples(&mut sitter, &DOTS, 8);
    samples.iter_mut().for_each(|sample| mirrored(&mut sample.reading));
    let fit = Fit::learn(&samples, sitter.aspect).unwrap();
    let mut reading = self::samples(&mut sitter, &[[0.2, 0.3]], 1)[0].reading;
    mirrored(&mut reading);
    let place = fit.place(&reading);
    assert!((place[0] - 0.2).hypot(place[1] - 0.3) < 0.05, "{place:?}");
}

#[test]
fn too_few_dots_teach_nothing() {
    let mut sitter = Sitter::perfect();
    assert_eq!(Fit::learn(&samples(&mut sitter, &DOTS[..5], 24), 1.6), None);
    assert_eq!(Fit::learn(&[], 1.6), None);
}

#[test]
fn it_follows_when_the_person_sits_differently() {
    let mut sitter = Sitter::perfect();
    let mut fit = learn(&mut sitter);
    // Everything is a little lower and further left than before.
    let mut wrong = |fit: &Fit, dot: Place| {
        let place = fit.place(&samples(&mut sitter, &[dot], 1)[0].reading);
        [place[0] - 0.06, place[1] + 0.05]
    };
    for dot in OTHERS.iter().cycle().take(12) {
        let guess = wrong(&fit, *dot);
        fit.correct(guess, *dot, 0.4);
    }
    let left: Vec<Place> =
        OTHERS.iter().map(|dot| (wrong(&fit, *dot), dot)).map(|(a, b)| [a[0] - b[0], a[1] - b[1]]).collect();
    let [x, y] = [0, 1].map(|way| left.iter().map(|miss| miss[way]).sum::<f64>() / 4.0);
    assert!(x.hypot(y) < 0.03, "{x} {y}");
    // One wild correction cannot throw it off the screen.
    fit.correct([0.0, 0.0], [9.0, 9.0], 1.0);
    let place = wrong(&fit, [0.5, 0.5]);
    assert!((place[0] - 0.5).hypot(place[1] - 0.5) < 0.5, "{place:?}");
}

#[test]
fn what_was_learnt_can_be_kept() {
    let mut sitter = Sitter::new(3);
    let fit = learn(&mut sitter);
    let again: Fit = serde_json::from_str(&serde_json::to_string(&fit).unwrap()).unwrap();
    let reading = sitter.looks_at([0.3, 0.3], 0.0);
    let (one, other) = (again.place(&reading), fit.place(&reading));
    assert!((one[0] - other[0]).hypot(one[1] - other[1]) < 1e-9);
}

/// What a real person did, as `EYELINE_LESSON` keeps it on the Mac: `EYELINE_LESSON=file cargo test -p eye-gaze real_lesson --
/// --ignored --nocapture`.
#[test]
#[ignore = "needs the numbers of a real person"]
fn a_real_lesson() {
    let file = std::env::var("EYELINE_LESSON").expect("the file");
    let [learnt, checked]: [Vec<Sample>; 2] = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let first = Fit::learn(&learnt, 1.6).unwrap();
    println!("{first:#?}");
    let open = middle(learnt.iter().map(|sample| sample.reading.open()));
    for some in checked.chunk_by(|a, b| a.dot == b.dot) {
        let dot = some[0].dot;
        let good: Vec<_> = some.iter().filter(|one| is_open(one.reading.open(), open, dot[1])).collect();
        let places: Vec<Place> = good.iter().map(|one| first.place(&one.reading)).collect();
        let place = [0, 1].map(|way| middle(places.iter().map(|at| at[way])));
        println!("{dot:?}: {} of {} with open eyes, at {place:.3?}", good.len(), some.len());
    }
    println!("with the checks: {:?}", Fit::learn_and_check(&learnt, &checked, 1.6).map(|fit| fit.error));
}
