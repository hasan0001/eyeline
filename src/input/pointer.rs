//! Mouse events for macOS. Since macOS 27, AppKit drops a drag or a release whose event number differs from
//! that of the press, and enigo sets no number, so eyeline makes these events itself.

use super::{Button, Modifier, SCROLL_STEP};
use objc2_core_foundation::{CFRetained, CGPoint};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventType, CGMouseButton,
    CGScrollEventUnit,
};

type Event = CFRetained<CGEvent>;

/// Where the pointer is and which button it holds. The caller posts the events.
#[derive(Default)]
pub struct Pointer {
    at: (i32, i32),
    down: Option<(Button, u32)>,
    /// Shared by a press and everything up to its release.
    number: i64,
}

impl Pointer {
    pub fn moved(&mut self, from: (i32, i32), to: (i32, i32), held: &[Modifier]) -> Result<Event, String> {
        self.at = to;
        let (kind, button, nth) = match self.down {
            None => (CGEventType::MouseMoved, Button::Left, 0),
            Some((Button::Left, nth)) => (CGEventType::LeftMouseDragged, Button::Left, nth),
            Some((Button::Right, nth)) => (CGEventType::RightMouseDragged, Button::Right, nth),
            Some((Button::Middle, nth)) => (CGEventType::OtherMouseDragged, Button::Middle, nth),
        };
        let event = self.event(kind, button, nth, held)?;
        let set = |field, by: i32| CGEvent::set_integer_value_field(Some(&event), field, by.into());
        set(CGEventField::MouseEventDeltaX, to.0 - from.0);
        set(CGEventField::MouseEventDeltaY, to.1 - from.1);
        Ok(event)
    }

    /// `nth` is 2 for the second press of a double click: AppKit takes the count from the event.
    pub fn pressed(&mut self, button: Button, nth: u32, held: &[Modifier]) -> Result<Event, String> {
        self.number += 1;
        self.down = Some((button, nth));
        let kind = match button {
            Button::Left => CGEventType::LeftMouseDown,
            Button::Right => CGEventType::RightMouseDown,
            Button::Middle => CGEventType::OtherMouseDown,
        };
        self.event(kind, button, nth, held)
    }

    pub fn released(&mut self, button: Button, nth: u32, held: &[Modifier]) -> Result<Event, String> {
        self.down = None;
        let kind = match button {
            Button::Left => CGEventType::LeftMouseUp,
            Button::Right => CGEventType::RightMouseUp,
            Button::Middle => CGEventType::OtherMouseUp,
        };
        self.event(kind, button, nth, held)
    }

    fn event(&self, kind: CGEventType, button: Button, nth: u32, held: &[Modifier]) -> Result<Event, String> {
        let button = match button {
            Button::Left => CGMouseButton::Left,
            Button::Right => CGMouseButton::Right,
            Button::Middle => CGMouseButton::Center,
        };
        let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState);
        let at = CGPoint { x: self.at.0.into(), y: self.at.1.into() };
        let event = CGEvent::new_mouse_event(source.as_deref(), kind, at, button).ok_or("macOS made no mouse event")?;
        CGEvent::set_integer_value_field(Some(&event), CGEventField::MouseEventNumber, self.number);
        CGEvent::set_integer_value_field(Some(&event), CGEventField::MouseEventClickState, nth.into());
        CGEvent::set_flags(Some(&event), held.iter().fold(CGEventFlags::empty(), |all, m| all | flag(*m)));
        Ok(event)
    }
}

/// A turn of the wheel. It counts points: a turn that counts lines moves 10 points each in one app and 40 in another.
pub fn turned(dx: i32, dy: i32, held: &[Modifier]) -> Result<Event, String> {
    let points = |steps: i32| steps.saturating_mul(-SCROLL_STEP);
    let event = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 2, points(dy), points(dx), 0);
    let event = event.ok_or("macOS made no scroll event")?;
    CGEvent::set_flags(Some(&event), held.iter().fold(CGEventFlags::empty(), |all, m| all | flag(*m)));
    Ok(event)
}

pub fn flag(m: Modifier) -> CGEventFlags {
    match m {
        Modifier::Ctrl => CGEventFlags::MaskControl,
        Modifier::Shift => CGEventFlags::MaskShift,
        Modifier::Alt => CGEventFlags::MaskAlternate,
        Modifier::Meta => CGEventFlags::MaskCommand,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes events without posting them.
    #[test]
    fn a_press_its_drags_and_its_release_carry_one_number_that_the_next_press_does_not() {
        let mut pointer = Pointer::default();
        let read = |e: &Event, field| CGEvent::integer_value_field(Some(e), field);
        let number = |e: &Event| read(e, CGEventField::MouseEventNumber);
        let clicks = |e: &Event| read(e, CGEventField::MouseEventClickState);

        pointer.moved((0, 0), (10, 20), &[]).unwrap();
        let press = pointer.pressed(Button::Left, 1, &[Modifier::Meta]).unwrap();
        let drag = pointer.moved((10, 20), (15, 18), &[Modifier::Meta]).unwrap();
        let release = pointer.released(Button::Left, 1, &[Modifier::Meta]).unwrap();
        assert_eq!(CGEvent::r#type(Some(&drag)), CGEventType::LeftMouseDragged);
        assert_eq!((number(&drag), number(&release)), (number(&press), number(&press)));
        assert_eq!((read(&drag, CGEventField::MouseEventDeltaX), read(&drag, CGEventField::MouseEventDeltaY)), (5, -2));
        assert_eq!(CGEvent::location(Some(&release)), CGPoint { x: 15.0, y: 18.0 });
        for event in [&press, &drag, &release] {
            assert_eq!(CGEvent::flags(Some(event)), CGEventFlags::MaskCommand);
        }

        let second = pointer.pressed(Button::Left, 2, &[]).unwrap();
        let up = pointer.released(Button::Left, 2, &[]).unwrap();
        assert_ne!(number(&second), number(&press));
        assert_eq!((clicks(&second), clicks(&up)), (2, 2));
        let hover = pointer.moved((15, 18), (30, 30), &[]).unwrap();
        assert_eq!(CGEvent::r#type(Some(&hover)), CGEventType::MouseMoved);
    }
}
