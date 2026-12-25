use super::*;

fn target(id: u64, x: f64, y: f64) -> Target {
    sized(id, x, y, 80.0, 26.0)
}

fn sized(id: u64, x: f64, y: f64, w: f64, h: f64) -> Target {
    Target { id, frame: [x - w / 2.0, y - h / 2.0, w, h] }
}

#[test]
fn the_nearest_thing_is_marked_and_kept() {
    let mut aim = Aim::default();
    let two = [target(1, 200.0, 100.0), target(2, 330.0, 100.0)];
    let mut look = |x, y| aim.look([x, y], &two, 80.0).map(|target| target.id);
    assert_eq!(look(230.0, 120.0), Some(1));
    // A little nearer to the other one: it does not jump at once.
    assert_eq!(look(270.0, 120.0), Some(1));
    assert_eq!(look(320.0, 120.0), Some(2));
    assert_eq!(look(900.0, 700.0), None);
    assert_eq!(aim.chosen(), None);
}

#[test]
fn a_click_is_only_sure_when_nothing_else_is_near() {
    let aim = Aim::default();
    let far = [target(1, 200.0, 100.0), target(2, 900.0, 100.0)];
    let close = [target(1, 200.0, 100.0), target(2, 200.0, 135.0), target(3, 290.0, 100.0)];
    assert_eq!(aim.click([220.0, 130.0], &far, 90.0), Answer::One(far[0]));
    assert_eq!(aim.click([1500.0, 900.0], &far, 90.0), Answer::Nothing);
    let Answer::Several(some) = aim.click([205.0, 104.0], &close, 90.0) else { panic!("one of three was taken") };
    assert!(some[0].id == 1 && some.len() == 3);
    assert_eq!(aim.click([205.0, 104.0], &close, 12.0), Answer::One(close[0]), "with a better camera");
}

#[test]
fn a_thing_on_top_of_a_large_one_comes_first() {
    let things = [sized(1, 600.0, 400.0, 1100.0, 700.0), target(2, 300.0, 200.0)];
    assert_eq!(Aim::default().look([310.0, 205.0], &things, 60.0).map(|target| target.id), Some(2));
}

#[test]
fn the_same_thing_twice_is_one_for_the_eyes() {
    let link = [target(1, 300.0, 200.0), sized(2, 300.0, 200.0, 76.0, 20.0)];
    let Answer::One(_) = Aim::default().click([310.0, 205.0], &link, 60.0) else { panic!("it asks which") };
}

#[test]
fn no_more_are_offered_than_fit_on_the_screen() {
    let many: Vec<Target> = (0..9u8).map(|i| sized(i.into(), 300.0 + 12.0 * f64::from(i), 200.0, 10.0, 10.0)).collect();
    let Answer::Several(some) = Aim::default().click([340.0, 200.0], &many, 90.0) else { panic!("one was taken") };
    assert_eq!(some.len(), 6);
}
