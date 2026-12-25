use super::*;

fn camera(id: &str) -> Camera {
    Camera { id: id.into(), name: format!("The {id}"), is_virtual: false }
}

#[test]
fn those_that_are_there_from_the_start_can_be_used_at_once() {
    let mut present = Present::default();
    assert_eq!(present.steady(0.0), []);
    present.see(&[camera("usb")], None, 0.0);
    assert_eq!(present.steady(0.0), [camera("usb")]);
    present.see(&[camera("usb"), camera("phone")], None, 5.0);
    assert_eq!(present.steady(6.0), [camera("usb")], "it has only just come");
    assert_eq!(present.steady(6.6), [camera("usb"), camera("phone")]);
}

/// A real one did this 58 times in a minute, on a hub with a mouse and a receiver.
#[test]
fn a_camera_that_comes_and_goes_is_not_offered_and_told() {
    let mut present = Present::default();
    present.see(&[camera("usb"), camera("obs")], None, 0.0);
    for turn in 1..4 {
        present.see(&[camera("obs")], None, f64::from(turn));
        // It is back already.
        present.see(&[camera("usb"), camera("obs")], None, f64::from(turn) + 0.3);
        assert_eq!(present.steady(f64::from(turn) + 0.5), [camera("obs")]);
        assert_eq!(present.loose(f64::from(turn) + 0.5).is_some(), turn == 3);
    }
    assert_eq!(present.loose(3.5).as_deref(), Some("The usb"));
    assert_eq!(present.steady(5.0), [camera("usb"), camera("obs")], "it holds");
    assert_eq!(present.loose(14.0), None);
}

#[test]
fn one_that_was_lost_and_is_back_at_once_has_to_stay_first() {
    let mut present = Present::default();
    present.see(&[camera("usb")], None, 0.0);
    present.see(&[camera("usb")], Some("usb"), 10.0);
    assert_eq!(present.steady(11.0), []);
    assert_eq!(present.steady(11.6), [camera("usb")]);
}
