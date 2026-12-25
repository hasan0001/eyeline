use super::*;
use crate::reading::sitter::Sitter;

const NEVER: std::ops::Range<f64> = 0.0..0.0;

/// Somebody with a common webcam.
fn sitter() -> Sitter {
    let mut sitter = Sitter::perfect();
    (sitter.noise, sitter.blinks) = (0.7, 0.25);
    sitter
}

fn take(sitter: &mut Sitter) -> Lesson {
    let mut lesson = Lesson::new(sitter.aspect);
    sitter.take(&mut lesson, NEVER);
    lesson
}

fn is_dot(lesson: &Lesson, place: Place) -> bool {
    matches!(lesson.page(), Page::Dot { place: dot, .. } if dot == place)
}

#[test]
fn a_lesson_teaches_the_eyes_in_less_than_a_minute() {
    let mut sitter = sitter();
    let mut lesson = Lesson::new(sitter.aspect);
    let time = sitter.take(&mut lesson, NEVER);
    assert!(time < 45.0, "{time} s");
    let Page::Done { verdict, error } = lesson.page() else { panic!("{:?}", lesson.page()) };
    assert_eq!(verdict, Verdict::Good, "{error}");
    let fit = lesson.fit().unwrap();
    assert!(fit.closed.unwrap() < 0.17 && fit.open > 0.25, "{fit:?}");
    assert_eq!(lesson.seen().0.len(), 13 * 22);
    assert_eq!(lesson.seen().1.len(), 4 * 22);
}

#[test]
fn it_waits_for_somebody_who_looks_away() {
    let mut lesson = Lesson::new(1.6);
    lesson.see(None, 0.0);
    lesson.see(None, 1.0);
    assert!(lesson.is_blind() && lesson.page() == Page::Dot { place: DOTS[0], filled: 0.0 });
    let mut sitter = sitter();
    let mut lesson = Lesson::new(sitter.aspect);
    sitter.take(&mut lesson, 5.0..12.0);
    assert!(!lesson.is_blind() && lesson.fit().unwrap().error < 0.09, "{:?}", lesson.page());
}

#[test]
fn who_keeps_the_eyes_open_teaches_nothing_about_blinks() {
    let mut sitter = sitter();
    sitter.closes = false;
    assert_eq!(take(&mut sitter).fit().unwrap().closed, None);
}

#[test]
fn a_bad_camera_is_told_honestly() {
    for seed in 0..10 {
        let mut sitter = Sitter::new(seed);
        sitter.noise = 12.0;
        let lesson = take(&mut sitter);
        assert!(!matches!(lesson.page(), Page::Done { verdict: Verdict::Good, .. }), "{:?}", lesson.page());
    }
}

/// Somebody at whom the lesson looks for a while: `open` says how far their eyes are open at each time.
fn watch(lesson: &mut Lesson, sitter: &mut Sitter, seconds: f64, open: impl Fn(f64) -> f64) -> Vec<f64> {
    let (began, mut told) = (sitter.time, Vec::new());
    while sitter.time - began < seconds {
        let at = if let Page::Dot { place, .. } = lesson.page() { place } else { [0.5, 0.5] };
        let mut reading = sitter.looks_at(at, 0.0);
        let share = open(sitter.time - began);
        reading.left.open *= share;
        reading.right.open *= share;
        lesson.see(Some(&reading), sitter.time);
        if lesson.wants_open_eyes(sitter.time) {
            told.push(sitter.time - began);
        }
    }
    told
}

/// Until they are to close their eyes.
fn all_dots(sitter: &mut Sitter) -> Lesson {
    let mut lesson = Lesson::new(sitter.aspect);
    while lesson.page() != Page::CloseEyes {
        watch(&mut lesson, sitter, 0.03, |_| 1.0);
    }
    lesson
}

/// In the first real lesson the eyes were half shut at the start of each dot for checking, and one was over before they opened.
#[test]
fn it_waits_until_the_eyes_are_open_again() {
    let mut sitter = Sitter::perfect();
    let mut lesson = all_dots(&mut sitter);
    let told = watch(&mut lesson, &mut sitter, 6.0, |_| 0.4);
    assert_eq!(lesson.page(), Page::CloseEyes);
    // At once, and then each second: 2.2, 3.2, 4.2 and 5.2.
    assert_eq!(told.len(), 4, "{told:?}");
    assert!((told[0] - 2.2).abs() < 0.1 && told.windows(2).all(|two| (two[1] - two[0] - 1.0).abs() < 0.1), "{told:?}");
    // They open slowly.
    let told = watch(&mut lesson, &mut sitter, 1.0, |time| (0.4 + time).min(1.0));
    assert!(told.len() <= 1 && is_dot(&lesson, CHECKS[0]), "{told:?} {:?}", lesson.page());
    assert_eq!(lesson.fit().unwrap().closed.map(|closed| (closed * 100.0).round()), Some(12.0));
}

/// Some face models lose a face with closed eyes. Nobody can read then that it waits.
#[test]
fn closed_eyes_that_are_not_found_do_not_stop_it() {
    let mut sitter = Sitter::perfect();
    let mut lesson = all_dots(&mut sitter);
    let mut told = 0;
    for _ in 0..90 {
        sitter.looks_at([0.5, 0.5], 1.0);
        lesson.see(None, sitter.time);
        told += usize::from(lesson.wants_open_eyes(sitter.time));
    }
    assert_eq!(told, 1, "in three seconds");
    watch(&mut lesson, &mut sitter, 0.5, |_| 1.0);
    assert!(is_dot(&lesson, CHECKS[0]) && lesson.fit().unwrap().closed.is_none());
}

#[test]
fn half_shut_eyes_fill_no_dot() {
    let mut sitter = Sitter::perfect();
    let mut lesson = Lesson::new(sitter.aspect);
    while !is_dot(&lesson, DOTS[1]) {
        watch(&mut lesson, &mut sitter, 0.03, |_| 1.0);
    }
    watch(&mut lesson, &mut sitter, 2.0, |_| 0.55);
    assert_eq!(lesson.page(), Page::Dot { place: DOTS[1], filled: 0.0 });
    watch(&mut lesson, &mut sitter, 1.0, |_| 1.0);
    assert!(is_dot(&lesson, DOTS[2]));
}

#[test]
fn who_squints_later_is_not_waited_for_all_day() {
    let mut sitter = Sitter::perfect();
    let mut lesson = all_dots(&mut sitter);
    watch(&mut lesson, &mut sitter, 2.5, |_| 0.4);
    // Less than before, but not shut.
    watch(&mut lesson, &mut sitter, 25.0, |_| 0.66);
    assert!(lesson.is_over(), "{:?}", lesson.page());
}

/// Eyes get narrower by themselves when they look down, and that must count.
#[test]
fn looking_down_is_not_half_shut() {
    let usually = 0.15;
    // As in the first real lesson.
    assert!(is_open(0.092, usually, 0.92) && is_open(0.104, usually, 0.71) && is_open(0.17, usually, 0.08));
    for (half, down) in [(0.09, 0.18), (0.09, 0.4), (0.08, 0.6), (0.07, 0.84)] {
        assert!(!is_open(half, usually, down), "{half} at {down}");
    }
}

#[test]
fn who_turns_the_head_is_told_again_and_has_time_to_read() {
    let read = |turns: f64| {
        let mut sitter = sitter();
        sitter.turns = turns;
        let mut lesson = Lesson::new(sitter.aspect);
        let mut read = Vec::new();
        while !lesson.is_over() {
            let before = sitter.time;
            while lesson.says_to_keep_still() {
                watch(&mut lesson, &mut sitter, 0.03, |_| 1.0);
            }
            if sitter.time > before {
                read.push(sitter.time - before);
            }
            watch(&mut lesson, &mut sitter, 0.03, |_| 1.0);
        }
        read
    };
    let (still, turned) = (read(0.05), read(0.9));
    assert!(still.len() == 1 && still[0] > 2.4, "at the first dot: {still:?}");
    assert!(turned.len() == 3 && turned.iter().all(|time| *time > 2.4), "{turned:?}");
}

/// Whatever the head does. And nobody may be told that it is good, and then click beside.
#[test]
fn it_works_with_a_still_head_and_with_one_that_moves() {
    let (mut good, mut wrong) = (0, 0);
    for (name, way) in WAYS {
        let all: Vec<Taken> = (0..25).filter_map(|seed| learnt(seed, way, 0.0)).collect();
        let (check, later) = (middle(all.iter().map(|one| one.check)), middle(all.iter().map(|one| one.later)));
        assert!(check < if way[0] == way[1] { 0.07 } else { 0.12 }, "{name}: {check} in the check");
        assert!(later < if (way[1] - way[2]).abs() < 0.5 { 0.08 } else { 0.14 }, "{name}: {later} later");
        // Who was asked to keep the head still, did, and turns it all the way later, does not count here.
        if way[2] < 0.5 {
            good += all.iter().filter(|one| one.verdict == Verdict::Good).count();
            wrong += all.iter().filter(|one| one.is_wrongly_good()).count();
        }
    }
    assert!(good >= 60 && wrong <= 2, "{wrong} of {good}");
}

/// How far beside it is after the lesson, at places that were never learnt, when they look for a second at each.
fn beside(sitter: &mut Sitter, fit: &Fit) -> f64 {
    let mut misses = Vec::new();
    let mut steady = crate::steady::Steady::default();
    for _ in 0..12 {
        let place = [sitter.dice.between(0.04, 0.96), sitter.dice.between(0.04, 0.96)];
        for picture in 0..36 {
            let reading = sitter.looks_at(place, 0.0);
            if !is_open(reading.open(), fit.open, 0.5) {
                continue;
            }
            let [x, y] = steady.see(fit.place(&reading), sitter.time);
            if picture >= 18 {
                misses.push(((x - place[0]) * sitter.aspect).hypot(y - place[1]));
            }
        }
    }
    middle(misses)
}

/// How they look at the dots, at those for checking, and later: the share of the way that the head does.
const WAYS: [(&str, [f64; 3]); 7] = [
    ("still, still", [0.03, 0.03, 0.03]),
    ("still, later a little", [0.03, 0.03, 0.3]),
    ("a little, a little", [0.3, 0.3, 0.3]),
    ("turned, checked still", [0.9, 0.03, 0.03]),
    ("turned, later still", [0.9, 0.9, 0.03]),
    ("turned, later a little", [0.9, 0.9, 0.3]),
    ("still, later turned", [0.03, 0.03, 0.9]),
];

/// How far beside the dots for checking it is, learnt from the others only, in the middle of the four.
fn beside_checks(lesson: &Lesson) -> f64 {
    let (learnt, checked) = lesson.seen();
    let fit = Fit::learn(learnt, lesson.aspect).expect("it has learnt");
    let misses = checked.chunk_by(|a, b| a.dot == b.dot).map(|some| {
        let places: Vec<Place> = some.iter().map(|one| fit.place(&one.reading)).collect();
        let [x, y] = [0, 1].map(|way| middle(places.iter().map(|place| place[way])) - some[0].dot[way]);
        (x * lesson.aspect).hypot(y)
    });
    middle(misses)
}

struct Taken {
    /// How far it was beside at the dots for checking, how far it says it is, and how far it is later.
    check: f64,
    says: f64,
    later: f64,
    verdict: Verdict,
}

impl Taken {
    fn is_wrongly_good(&self) -> bool {
        self.verdict == Verdict::Good && self.later > 0.13
    }
}

fn learnt(seed: u64, [learns, checks, later]: [f64; 3], careless: f64) -> Option<Taken> {
    let mut sitter = Sitter::new(seed);
    (sitter.turns, sitter.turns_later, sitter.careless, sitter.hears) = (learns, checks, careless, 0.7);
    let mut lesson = Lesson::new(sitter.aspect);
    sitter.take(&mut lesson, NEVER);
    let Page::Done { verdict, error: says } = lesson.page() else { return None };
    (sitter.turns, sitter.careless) = (later, 0.0);
    sitter.sits_differently(0.7);
    Some(Taken { check: beside_checks(&lesson), says, later: beside(&mut sitter, lesson.fit()?), verdict })
}

/// For whoever works on this: `cargo test -p eye-gaze how_well -- --ignored --nocapture`.
#[test]
#[ignore = "prints numbers and takes a while"]
fn how_well() {
    for careless in [0.0, 0.05, 0.1] {
        println!("they look {careless} heights beside the dots: check, says, later, later for one in five");
        for (name, way) in WAYS {
            let all: Vec<Taken> = (0..100).filter_map(|seed| learnt(seed, way, careless)).collect();
            let of = |number: fn(&Taken) -> f64| middle(all.iter().map(number));
            let mut later: Vec<f64> = all.iter().map(|one| one.later).collect();
            later.sort_by(f64::total_cmp);
            let [good, rough, poor] = [Verdict::Good, Verdict::Rough, Verdict::Poor]
                .map(|verdict| all.iter().filter(|one| one.verdict == verdict).count());
            println!(
                "{name:22} {:.3} {:.3} {:.3} {:.3}  good {good} rough {rough} poor {poor}  good, but more than 0.13: {}",
                of(|one| one.check),
                of(|one| one.says),
                of(|one| one.later),
                later[all.len() * 4 / 5],
                all.iter().filter(|one| one.is_wrongly_good()).count(),
            );
        }
    }
}
