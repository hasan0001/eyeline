use super::*;
use crate::reading::sitter::Dice;

#[test]
fn the_mark_rests_while_the_eyes_rest() {
    let (mut dice, mut steady) = (Dice(42), Steady::default());
    let places: Vec<Place> = (0..90)
        .map(|step| steady.see([0.5 + dice.noise(0.02), 0.5 + dice.noise(0.02)], f64::from(step) / 30.0))
        .collect();
    let end = &places[45..];
    let centre = [0, 1].map(|way| end.iter().map(|place| place[way]).sum::<f64>() / 45.0);
    let far = end.iter().map(|place| (place[0] - centre[0]).powi(2) + (place[1] - centre[1]).powi(2));
    let shake = (far.sum::<f64>() / 45.0).sqrt();
    assert!(shake < 0.012, "{shake}, and 0.028 without it");
}

#[test]
fn the_mark_follows_a_jump_within_a_quarter_of_a_second() {
    // Also with a slow camera.
    for (pictures, after) in [(30.0, 8), (15.0, 4)] {
        let mut steady = Steady::default();
        for step in 0..30 {
            steady.see([0.2, 0.2], f64::from(step) / pictures);
        }
        let mut place = [0.0; 2];
        for step in 30..30 + after {
            place = steady.see([0.8, 0.7], f64::from(step) / pictures);
        }
        assert!((place[0] - 0.8).hypot(place[1] - 0.7) < 0.1, "{place:?} with {pictures} pictures a second");
    }
}

#[test]
fn a_wrong_find_for_a_moment_does_not_move_the_mark() {
    let mut steady = Steady::default();
    for step in 0..60 {
        let wrong = if (30..32).contains(&step) { 0.4 } else { 0.0 };
        let place = steady.see([0.4 + wrong, 0.5], f64::from(step) / 30.0);
        assert!((place[0] - 0.4).abs() < 1e-9, "{place:?} at {step}");
    }
}

#[test]
fn after_a_pause_it_begins_anew() {
    let mut steady = Steady::default();
    steady.see([0.1, 0.1], 0.0);
    assert_eq!(steady.see([0.9, 0.9], 2.0), [0.9, 0.9]);
    steady.forget();
    assert_eq!(steady.see([0.3, 0.3], 2.03), [0.3, 0.3]);
}

/// The eyes are shut for so long, and 30 pictures a second are looked at.
fn news(shut: f64, closed: Option<f64>, shut_to: f64) -> Vec<News> {
    let mut blink = Blink::new(0.3, closed);
    let open = |time: f64| if (1.0..1.0 + shut).contains(&time) { shut_to } else { 0.3 };
    (0..120).map(|step| f64::from(step) / 30.0).filter_map(|time| blink.see(open(time), time)).collect()
}

#[test]
fn only_a_long_blink_is_a_click() {
    use News::*;
    let news = |shut| news(shut, Some(0.1), 0.1);
    assert_eq!(news(0.1), []);
    assert_eq!(news(0.3), [], "a slow blink");
    assert_eq!(news(0.6), [Armed, Click]);
    assert_eq!(news(1.2), [Armed, Click]);
    assert_eq!(news(2.5), [Armed], "they rest their eyes");
}

#[test]
fn looking_down_is_no_blink() {
    assert_eq!(news(0.8, Some(0.1), 0.2), []);
    assert_eq!(news(0.8, None, 0.2), []);
    assert_eq!(news(0.8, None, 0.1), [News::Armed, News::Click], "also when closed eyes were not learnt");
}

/// At the lower edge of the screen their eyes were 0.092 to 0.118 open, usually 0.15, and shut 0.07. That may not click.
#[test]
fn the_eyes_of_the_first_real_lesson_blink_only_when_shut() {
    let mut blink = Blink::new(0.152, Some(0.068));
    let below = [118, 100, 106, 102, 114, 104, 104, 113, 109, 102, 113, 92, 91, 98, 98, 101, 99, 107, 116, 113, 107, 114];
    let seen: Vec<_> = (0..66).filter_map(|i| blink.see(f64::from(below[i % 22]) / 1000.0, i as f64 / 30.0)).collect();
    assert_eq!(seen, []);
    let seen: Vec<_> = (66..90)
        .filter_map(|i| blink.see(if i < 85 { 0.061 + 0.015 * f64::from(i % 2) } else { 0.12 }, f64::from(i) / 30.0))
        .collect();
    assert_eq!(seen, [News::Armed, News::Click]);
}

#[test]
fn who_leaves_does_not_click() {
    let mut blink = Blink::new(0.3, Some(0.1));
    blink.see(0.1, 0.0);
    blink.see(0.1, 0.5);
    blink.forget();
    assert_eq!(blink.see(0.3, 0.6), None);
    assert!(!blink.is_shut());
}
