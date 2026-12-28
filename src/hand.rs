//! Where eyeline's own hand is and what it does, so that the bar can draw it there.

use crate::hub::lock;
use crate::input::By;
use crate::input::Modifier;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// How many deeds are remembered. What one answer of an AI needs is far less.
const DEEDS: usize = 64;
/// How many steps are remembered with their times. One request has at most 100, and some of them go out in two parts.
const STEPS: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Doing {
    Click,
    Type,
    Scroll,
    Drag,
    Key,
    Open,
    #[default]
    Still,
}

/// The newest thing the hand does. `x` and `y` are points of the whole desktop, from the top left of the main display.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct News {
    pub seq: u64,
    pub x: f64,
    pub y: f64,
    pub doing: Doing,
    pub app: String,
    pub by: By,
}

/// One thing that the eye's AI did for what the owner had just said, so that the eye can do it by itself when they say it
/// again. The words that were typed are never in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Deed {
    pub doing: Doing,
    pub app: String,
    /// What was clicked, as `/elements` lists it. None for a mere place, and for a click that was more than a plain one.
    #[serde(flatten)]
    pub on: Option<Called>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<Modifier>,
    /// Nothing stood in its way.
    pub worked: bool,
}

/// What a control is and says.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Called {
    pub role: &'static str,
    pub label: String,
}

/// One step of the hand: when it began, what it was and at which point of the desktop.
#[derive(Clone, Copy, Debug)]
pub struct Went {
    pub when: Instant,
    pub doing: Doing,
    pub at: (f64, f64),
}

/// The newest steps, each with the session and the task that it was done for, and for whom the next ones are.
#[derive(Default)]
struct Steps {
    of: (String, String),
    went: VecDeque<((String, String), Went)>,
}

#[derive(Default)]
pub struct Hand {
    news: Mutex<News>,
    changed: Condvar,
    deeds: Mutex<VecDeque<(Instant, Deed)>>,
    steps: Mutex<Steps>,
}

impl Hand {
    /// What it does from now on is for this session and this one of its tasks.
    pub fn works_for(&self, (session, task): (&str, &str)) {
        lock(&self.steps).of = (session.into(), task.into());
    }

    /// What it has done for that one since then, the oldest first.
    pub fn went(&self, (session, task): (&str, &str), since: Instant) -> Vec<Went> {
        let steps = lock(&self.steps);
        let own = steps
            .went
            .iter()
            .filter(|((s, t), went)| (s.as_str(), t.as_str()) == (session, task) && went.when >= since);
        own.map(|(_, went)| *went).collect()
    }

    /// Say what comes next, right before it is done. Nobody is waited for.
    pub fn tell(&self, (x, y): (f64, f64), doing: Doing, app: &str, by: By) {
        {
            let mut steps = lock(&self.steps);
            if steps.went.len() >= STEPS {
                steps.went.pop_front();
            }
            let of = steps.of.clone();
            steps.went.push_back((of, Went { when: Instant::now(), doing, at: (x, y) }));
        }
        let mut news = lock(&self.news);
        *news = News { seq: news.seq + 1, x, y, doing, app: app.into(), by };
        self.changed.notify_all();
    }

    /// The work is done. The hand stays where it was.
    pub fn rest(&self) {
        let mut news = lock(&self.news);
        if news.doing != Doing::Still {
            (news.seq, news.doing) = (news.seq + 1, Doing::Still);
            self.changed.notify_all();
        }
    }

    /// Remember what was done, for a while and not on disk.
    pub fn note(&self, deed: Deed) {
        let mut deeds = lock(&self.deeds);
        if deeds.len() >= DEEDS {
            deeds.pop_front();
        }
        deeds.push_back((Instant::now(), deed));
    }

    /// What was noted in this time up to now, the oldest first.
    pub fn done(&self, within: Duration) -> Vec<Deed> {
        let deeds = lock(&self.deeds);
        deeds.iter().filter(|(when, _)| when.elapsed() <= within).map(|(_, deed)| deed.clone()).collect()
    }

    pub fn now(&self) -> News {
        lock(&self.news).clone()
    }

    /// News that the caller, who knows `after`, has not seen, or the old news once `time` is over. A number from
    /// before a restart of eyeline is one that this run has not reached, and is answered at once.
    pub fn after(&self, after: u64, time: Duration) -> News {
        let news = lock(&self.news);
        let waited = self.changed.wait_timeout_while(news, time, |news| news.seq == after);
        waited.unwrap_or_else(|e| e.into_inner()).0.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;
    use std::time::Instant;

    #[test]
    fn whoever_waits_hears_of_the_next_action_before_it_ends_and_of_the_rest_after_it() {
        let hand = Arc::new(Hand::default());
        let waiting = thread::spawn({
            let hand = hand.clone();
            move || hand.after(0, Duration::from_secs(5))
        });
        hand.tell((10.0, 20.0), Doing::Click, "Mail", By::Background);
        let news = waiting.join().unwrap();
        assert_eq!((news.seq, news.x, news.doing, news.app.as_str()), (1, 10.0, Doing::Click, "Mail"));
        hand.rest();
        hand.rest();
        let news = hand.after(1, Duration::from_secs(5));
        assert_eq!((news.seq, news.y, news.doing), (2, 20.0, Doing::Still));
        assert_eq!(
            serde_json::to_value(&news).unwrap(),
            serde_json::json!({"seq": 2, "x": 10.0, "y": 20.0, "doing": "still", "app": "Mail", "by": "background"})
        );
    }

    #[test]
    fn everybody_learns_of_their_own_steps_only() {
        let (hand, began) = (Hand::default(), Instant::now());
        for (task, x) in [("", 1.0), ("a", 2.0), ("", 3.0)] {
            hand.works_for(("eye-1", task));
            hand.tell((x, 0.0), Doing::Click, "Mail", By::Background);
        }
        let places = |of, since| hand.went(of, since).iter().map(|went| went.at.0).collect::<Vec<_>>();
        assert_eq!((places(("eye-1", ""), began), places(("eye-1", "a"), began)), (vec![1.0, 3.0], vec![2.0]));
        assert!(places(("claude", ""), began).is_empty() && places(("eye-1", ""), Instant::now()).is_empty());
        (0..2 * STEPS).for_each(|_| hand.tell((4.0, 0.0), Doing::Key, "Mail", By::Background));
        assert_eq!(lock(&hand.steps).went.len(), STEPS);
    }

    #[test]
    fn without_news_the_old_ones_come_once_the_time_is_over() {
        let hand = Hand::default();
        let began = Instant::now();
        assert_eq!(hand.after(0, Duration::from_millis(30)).seq, 0);
        assert!(began.elapsed() >= Duration::from_millis(30));
        assert_eq!(hand.after(99, Duration::from_secs(5)).seq, 0, "a number of an earlier run");
    }
}
