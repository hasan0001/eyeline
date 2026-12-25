//! When everyone who takes pictures of the screen gets the next one.

use std::time::{Duration, Instant};

/// How often somebody wants a picture at most, and whether there is one that they have not had.
#[derive(Debug)]
pub struct Pace {
    every: Duration,
    /// Not before this.
    next: Option<Instant>,
    owed: bool,
}

/// What to do until somebody can take another picture.
#[derive(Debug, PartialEq)]
pub enum Plan {
    /// Nobody could use a new picture before that long, so the changes gather meanwhile.
    Rest(Duration),
    /// Wait for the screen to change, but no longer than that.
    Look(Duration),
    /// Nobody is left.
    End,
}

impl Pace {
    /// The first picture goes out as soon as there is one.
    pub fn new(fps: u32) -> Pace {
        Pace { every: Duration::from_secs(1) / fps.max(1), next: None, owed: true }
    }

    /// The screen has changed.
    pub fn change(&mut self) {
        self.owed = true;
    }

    /// They want to have the newest picture again, now.
    pub fn again(&mut self) {
        (self.owed, self.next) = (true, None);
    }

    /// Whether they get the newest picture now.
    pub fn take(&mut self, now: Instant) -> bool {
        let due = self.owed && self.rest(now).is_zero();
        if due {
            (self.owed, self.next) = (false, Some(now + self.every));
        }
        due
    }

    fn rest(&self, now: Instant) -> Duration {
        self.next.map_or(Duration::ZERO, |next| next.saturating_duration_since(now))
    }
}

/// What to do at the moment for which everyone who could take a picture was given one, and for how long at most.
pub fn plan<'a>(paces: impl Iterator<Item = &'a Pace>, now: Instant, longest: Duration) -> Plan {
    let (mut free, mut waits, mut rest) = (false, longest, None::<Duration>);
    for pace in paces {
        let left = pace.rest(now);
        free |= left.is_zero();
        rest = Some(rest.map_or(left, |least| least.min(left)));
        // One that is owed a picture now has not got it because there is none yet.
        if pace.owed && !left.is_zero() {
            waits = waits.min(left);
        }
    }
    match rest {
        None => Plan::End,
        Some(_) if free => Plan::Look(waits),
        Some(rest) => Plan::Rest(rest.min(longest)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONGEST: Duration = Duration::from_millis(100);

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn a_picture_goes_out_when_something_changed_and_no_sooner_than_wanted() {
        let start = Instant::now();
        let mut pace = Pace::new(10);
        assert!(pace.take(start), "the first one at once");
        assert!(!pace.take(start + ms(500)), "a still screen gives no pictures");
        pace.change();
        assert!(pace.take(start + ms(500)));
        pace.change();
        assert!(!pace.take(start + ms(550)));
        // The last change is not lost, even if nothing else happens.
        assert!(pace.take(start + ms(600)));
        assert!(!pace.take(start + ms(900)));
        pace.again();
        assert!(pace.take(start + ms(901)));
    }

    #[test]
    fn changes_gather_while_nobody_could_use_them() {
        let start = Instant::now();
        let (mut stills, mut video) = (Pace::new(1), Pace::new(20));
        assert_eq!(plan([].into_iter(), start, LONGEST), Plan::End);
        assert_eq!(plan([&stills].into_iter(), start, LONGEST), Plan::Look(LONGEST), "there is no picture yet");
        assert!(stills.take(start));
        assert_eq!(plan([&stills].into_iter(), start, LONGEST), Plan::Rest(LONGEST));
        assert_eq!(plan([&stills].into_iter(), start + ms(960), LONGEST), Plan::Rest(ms(40)));
        assert_eq!(plan([&stills].into_iter(), start + ms(1000), LONGEST), Plan::Look(LONGEST));
        assert!(video.take(start));
        assert_eq!(plan([&stills, &video].into_iter(), start, LONGEST), Plan::Rest(ms(50)));
        // The video looks on, but not past the moment when the stills are owed theirs.
        stills.change();
        assert_eq!(plan([&stills, &video].into_iter(), start + ms(970), LONGEST), Plan::Look(ms(30)));
    }
}
