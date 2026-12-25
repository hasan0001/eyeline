//! "Stop", said by the user: from that moment on nothing more is done, until they say something new. Taking a stop back
//! allows nothing that was not allowed before.

use super::tasks::{BAR_SESSION, is_of_the_eye};
use crate::hub::lock;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// What an AI is told that wants to go on.
pub const STOPPED: &str = "The user said stop. Do nothing more until they say something new.";
/// The most single tasks, and the most sessions, that are remembered. The oldest ones have long ended.
const MOST: usize = 200;

/// A session, and which of its tasks. The empty one is its conversation with the user, and without any it is something that
/// only a stop of everything ends.
pub type Who<'a> = (&'a str, Option<&'a str>);

#[derive(Clone, Copy, Default)]
struct Halt {
    on: bool,
    /// Which one of all stops it was.
    came: u64,
}

#[derive(Default)]
struct Known {
    count: u64,
    everything: Halt,
    /// By the id of the task, and the conversation with the eye by an empty one.
    tasks: Vec<(String, Halt)>,
    /// The AIs that an eye has started, and how many stops there had been before.
    begun: Vec<(String, u64)>,
}

impl Known {
    /// Whoever began before a stop is held by it until it is taken back. Only an eye does that, so for the AI of another
    /// program a stop of everything ends what is going on, and nothing else. An eye that comes after one that is gone is free.
    fn stops(&self, (session, task): Who, since: u64) -> bool {
        let is_the_eyes = is_of_the_eye(session);
        let is_mine = |(id, _): &&(String, u64)| id == session || session == BAR_SESSION;
        let begun = self.begun.iter().filter(is_mine).map(|(_, count)| *count).max();
        let ends = |halt: &Halt| {
            halt.came > since || (halt.on && is_the_eyes && begun.is_none_or(|before| before < halt.came))
        };
        let own = self.tasks.iter().filter(|(id, _)| is_the_eyes && Some(id.as_str()) == task);
        ends(&self.everything) || own.map(|(_, halt)| halt).any(ends)
    }
}

/// What the user has stopped: everything, or single tasks by their ids.
#[derive(Default)]
pub struct Halts {
    known: Mutex<Known>,
    news: Condvar,
}

fn put<T>(list: &mut Vec<(String, T)>, id: &str, what: T) {
    list.retain(|(known, _)| known != id);
    list.push((id.into(), what));
    if list.len() > MOST {
        list.remove(0);
    }
}

impl Halts {
    pub fn halt(&self, task: Option<&str>) {
        let mut known = lock(&self.known);
        known.count += 1;
        let halt = Halt { on: true, came: known.count };
        match task {
            None => known.everything = halt,
            Some(id) => put(&mut known.tasks, id, halt),
        }
        self.news.notify_all();
    }

    /// What was going on when the stop came stays stopped all the same. A task that was stopped by itself goes on only when
    /// it is named.
    pub fn lift(&self, task: Option<&str>) {
        let mut known = lock(&self.known);
        match task {
            None => known.everything.on = false,
            Some(id) => known.tasks.iter_mut().filter(|(known, _)| known == id).for_each(|(_, halt)| halt.on = false),
        }
    }

    /// An eye has started this AI just now. One that acts without having said so may have begun before the stop.
    pub fn begins(&self, session: &str) {
        let mut known = lock(&self.known);
        if is_of_the_eye(session) && !known.begun.iter().any(|(id, _)| id == session) {
            let count = known.count;
            put(&mut known.begun, session, count);
        }
    }

    /// How many stops there have been. Whoever begins something remembers it for the questions below.
    pub fn count(&self) -> u64 {
        lock(&self.known).count
    }

    /// Whether this one is stopped, or was since then.
    pub fn stops(&self, who: Who, since: u64) -> bool {
        lock(&self.known).stops(who, since)
    }

    /// Sleep for this long, or until this one is stopped.
    pub fn sleep(&self, time: Duration, who: Who, since: u64) -> bool {
        let going = |known: &mut Known| !known.stops(who, since);
        let waited: Result<(MutexGuard<Known>, _), _> = self.news.wait_timeout_while(lock(&self.known), time, going);
        waited.unwrap_or_else(|e| e.into_inner()).0.stops(who, since)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const TALK: Who = ("eye-1", Some(""));
    const A: Who = ("eye-1", Some("a"));

    #[test]
    fn what_was_going_on_stays_stopped_also_when_the_stop_is_taken_back() {
        let halts = Halts::default();
        let before = halts.count();
        assert!(!halts.stops(TALK, before));
        halts.halt(None);
        for who in [TALK, A, ("eye-1", None), (BAR_SESSION, Some(""))] {
            assert!(halts.stops(who, before) && halts.stops(who, halts.count()), "{who:?}");
        }
        halts.lift(None);
        assert!(halts.stops(TALK, before) && !halts.stops(TALK, halts.count()));
    }

    #[test]
    fn one_task_is_stopped_alone_until_it_is_named_again() {
        let halts = Halts::default();
        halts.halt(Some("a"));
        let now = halts.count();
        assert!(halts.stops(A, now) && !halts.stops(("eye-1", Some("b")), 0) && !halts.stops(TALK, 0));
        halts.lift(None);
        halts.lift(Some(""));
        assert!(halts.stops(A, now));
        halts.lift(Some("a"));
        assert!(!halts.stops(A, now) && halts.stops(A, now - 1));
        (0..2 * MOST).for_each(|i| halts.halt(Some(&i.to_string())));
        assert!(lock(&halts.known).tasks.len() <= MOST);
    }

    #[test]
    fn a_plain_stop_is_for_the_conversation_and_not_for_what_goes_on_in_the_background() {
        let halts = Halts::default();
        halts.halt(Some(""));
        let now = halts.count();
        assert!(halts.stops(TALK, now) && halts.stops((BAR_SESSION, Some("")), now));
        assert!(!halts.stops(A, 0), "a task in the background");
        assert!(!halts.stops(("eye-1", None), 0), "a watch");
        assert!(!halts.stops(("claude", Some("")), 0), "the conversation with another program");
        halts.lift(None);
        assert!(halts.stops(TALK, now), "only everything was taken back");
        halts.lift(Some(""));
        assert!(!halts.stops(TALK, now));
    }

    #[test]
    fn another_program_is_ended_and_not_locked_out() {
        let halts = Halts::default();
        for other in ["", "claude"].map(|session| (session, Some(""))) {
            let before = halts.count();
            halts.halt(None);
            assert!(halts.stops(other, before) && !halts.stops(other, halts.count()), "{other:?}");
        }
    }

    #[test]
    fn a_new_eye_does_not_find_itself_stopped_and_the_old_one_does_not_go_on() {
        let halts = Halts::default();
        halts.begins("eye-1");
        halts.halt(None);
        halts.halt(Some(""));
        let now = halts.count();
        let bar = (BAR_SESSION, Some(""));
        // One that says nothing of itself can have been thinking when the stop came.
        assert!(halts.stops(TALK, now) && halts.stops(bar, now) && halts.stops(("eye-2", Some("")), now));
        halts.begins("eye-1");
        assert!(halts.stops(TALK, now), "it is not new");
        halts.begins("eye-2");
        assert!(!halts.stops(("eye-2", Some("")), now) && !halts.stops(bar, now) && halts.stops(TALK, now));
        halts.halt(None);
        assert!(halts.stops(("eye-2", Some("")), halts.count()) && halts.stops(bar, halts.count()));
    }

    #[test]
    fn whoever_sleeps_wakes_up_at_the_stop() {
        let halts = Halts::default();
        assert!(!halts.sleep(Duration::from_millis(5), A, 0));
        std::thread::scope(|scope| {
            let began = Instant::now();
            let sleeps = scope.spawn(|| halts.sleep(Duration::from_secs(5), A, 0));
            std::thread::sleep(Duration::from_millis(20));
            halts.halt(Some("b"));
            halts.halt(Some("a"));
            assert!(sleeps.join().unwrap() && began.elapsed() < Duration::from_secs(1));
        });
    }
}
