//! Things come and go softly: what is really on the screen is a little behind what the panel shows.

use crate::panel::{Piece, Shown};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const COMES: Duration = Duration::from_millis(120);
const GOES: Duration = Duration::from_millis(150);
const STEP: Duration = Duration::from_millis(16);

#[derive(Default)]
pub struct Stage {
    there: BTreeMap<Piece, Actor>,
}

struct Actor {
    shown: Shown,
    leaves: bool,
    since: Instant,
    /// How much of it could be seen then.
    from: f32,
}

impl Actor {
    fn part(&self, now: Instant) -> f32 {
        let (time, to) = if self.leaves { (GOES, 0.0) } else { (COMES, 1.0) };
        let done = now.saturating_duration_since(self.since).as_secs_f32() / time.as_secs_f32();
        self.from + (to - self.from) * done.min(1.0)
    }
}

impl Stage {
    /// This is to be seen from now on. `at_once` are the pieces that do not fade.
    pub fn set(&mut self, scene: Vec<Shown>, at_once: impl Fn(Piece) -> bool, now: Instant) {
        for (piece, actor) in &mut self.there {
            if !actor.leaves && scene.iter().all(|shown| shown.piece != *piece) {
                (actor.from, actor.since, actor.leaves) = (actor.part(now), now, true);
            }
        }
        self.there.retain(|piece, actor| !actor.leaves || !at_once(*piece));
        for shown in scene {
            let piece = shown.piece;
            match self.there.get_mut(&piece) {
                Some(actor) => {
                    if actor.leaves {
                        (actor.from, actor.since, actor.leaves) = (actor.part(now), now, false);
                    }
                    actor.shown = shown;
                }
                None => {
                    let from = if at_once(piece) { 1.0 } else { 0.0 };
                    self.there.insert(piece, Actor { shown, leaves: false, since: now, from });
                }
            }
        }
    }

    /// What is on the screen at this moment.
    pub fn sight(&mut self, now: Instant) -> Vec<Shown> {
        self.there.retain(|_, actor| !actor.leaves || actor.part(now) > 0.0);
        let actors = self.there.values();
        actors.map(|actor| Shown { opacity: actor.shown.opacity * actor.part(now), ..actor.shown.clone() }).collect()
    }

    /// When the next step of something that comes or goes is due.
    pub fn next(&self, now: Instant) -> Option<Instant> {
        let moves = |actor: &Actor| if actor.leaves { true } else { actor.part(now) < 1.0 };
        self.there.values().any(moves).then(|| now + STEP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Taste;
    use crate::panel::View;
    use crate::pieces::{Pill, Touch};
    use crate::place::{Rect, Screen};
    use crate::state::Status;

    fn pill(text: &str) -> Shown {
        let whole = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let status = Status { text: text.into(), stops: false, lists: false };
        Shown {
            piece: Piece::Pill,
            view: View::Pill(Pill { status, touch: Touch::default(), taste: Taste::default() }),
            screen: Screen { whole, area: whole, unit: 1.0, dots: 1.0 },
            rect: Rect::new(10.0, 10.0, 80.0, 26.0),
            opacity: 1.0,
        }
    }

    fn part(stage: &mut Stage, now: Instant) -> Option<f32> {
        stage.sight(now).first().map(|shown| shown.opacity)
    }

    #[test]
    fn a_piece_comes_and_goes_softly_and_then_there_is_nothing_to_do() {
        let (mut stage, start) = (Stage::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        stage.set(vec![pill("Thinking")], |_| false, start);
        assert_eq!(part(&mut stage, start), Some(0.0));
        assert!(part(&mut stage, at(60)).is_some_and(|part| part > 0.4 && part < 0.6));
        assert!(stage.next(at(60)).is_some());
        assert_eq!(part(&mut stage, at(120)), Some(1.0));
        assert_eq!(stage.next(at(120)), None);
        // Another word in it does not begin anew.
        stage.set(vec![pill("Clicking")], |_| false, at(1000));
        assert_eq!(part(&mut stage, at(1000)), Some(1.0));
        // It keeps what it showed while it goes.
        stage.set(vec![], |_| false, at(2000));
        assert!(part(&mut stage, at(2075)).is_some_and(|part| part > 0.4 && part < 0.6));
        assert_eq!(part(&mut stage, at(2150)), None);
        assert_eq!(stage.next(at(2150)), None);
    }

    #[test]
    fn whatever_comes_back_does_not_flash() {
        let (mut stage, start) = (Stage::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        stage.set(vec![pill("Thinking")], |_| false, start);
        stage.set(vec![], |_| false, at(1000));
        let before = part(&mut stage, at(1050)).expect("it is still there");
        stage.set(vec![pill("Thinking")], |_| false, at(1050));
        assert_eq!(part(&mut stage, at(1050)), Some(before));
    }

    #[test]
    fn some_are_there_at_once() {
        let (mut stage, start) = (Stage::default(), Instant::now());
        stage.set(vec![pill("Thinking")], |_| true, start);
        assert_eq!(part(&mut stage, start), Some(1.0));
        assert_eq!(stage.next(start), None);
        stage.set(vec![], |_| true, start);
        assert_eq!(part(&mut stage, start), None);
    }
}
