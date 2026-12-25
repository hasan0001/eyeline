//! Several tasks of an AI at the same time: which of them has which app. An app belongs to one of them at a time, and
//! only the conversation with the user may use the real mouse and keyboard.

use super::{ActError, Asker};
use crate::apps::App;
use serde::Deserialize;
use std::time::{Duration, Instant};

/// How long an app stays with the conversation after it was last used there. The AI thinks for some seconds between two
/// actions.
const TALKS: Duration = Duration::from_secs(8);
/// The same for a task in the background of which nobody says that it still goes on.
const WORKS: Duration = Duration::from_secs(90);
/// What the bar calls itself. What it does by itself, the user has just said.
pub const BAR_SESSION: &str = "bar";
/// How the session of the AI begins that the user talks to through the eye.
pub const EYE: &str = "eye-";
const LONGEST_NAME: usize = 80;

pub const NO_MOUSE: &str = "a task in the background has no real mouse or keyboard; leave this step out, do the rest, and \
                            say in your answer what is left";

/// What an action belongs to. The program between the AI and eyeline says it, not the AI.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Task {
    /// Empty for the conversation with the user itself.
    #[serde(default)]
    pub id: String,
    /// What it is about, for the others to read.
    #[serde(default)]
    pub name: String,
    /// The ids of all tasks that still go on, if somebody keeps count. What the other ones had is free.
    pub running: Option<Vec<String>>,
}

/// Whether an eye is behind this session: its own hand, or the AI in it.
pub fn is_of_the_eye(session: &str) -> bool {
    session == BAR_SESSION || session.starts_with(EYE)
}

impl Asker {
    pub fn is_background(&self) -> bool {
        !self.task.id.is_empty()
    }

    /// It does what the user has just said to the eye.
    pub fn is_an_answer(&self) -> bool {
        self.session.starts_with(EYE) && !self.is_background()
    }

    /// Tells everybody who asks from everybody else.
    pub fn who(&self) -> (&str, &str) {
        (&self.session, &self.task.id)
    }

    /// The user's own order, or a program without a name.
    fn goes_first(&self) -> bool {
        self.session.is_empty() || self.session == BAR_SESSION
    }
}

struct Claim {
    app: App,
    session: String,
    task: Task,
    used: Instant,
}

impl Claim {
    fn is_of(&self, asker: &Asker) -> bool {
        (self.session.as_str(), self.task.id.as_str()) == asker.who()
    }

    /// Whether whoever had the app is still at work there, as far as `asker` knows.
    fn holds(&self, asker: &Asker) -> bool {
        match &asker.task.running {
            Some(running) if self.session == asker.session && !self.task.id.is_empty() => {
                running.contains(&self.task.id)
            }
            _ => self.used.elapsed() < if self.task.id.is_empty() { TALKS } else { WORKS },
        }
    }
}

/// Which task has which app.
#[derive(Default)]
pub struct Claims(Vec<Claim>);

impl Claims {
    /// `asker` is about to do something in `app`, which is theirs from now on. Or the reason why it is not.
    pub fn take(&mut self, app: &App, asker: &Asker) -> Result<(), ActError> {
        if asker.goes_first() {
            return Ok(());
        }
        self.0.retain(|claim| claim.is_of(asker) || claim.holds(asker));
        match self.0.iter_mut().find(|claim| claim.app.pid == app.pid) {
            Some(claim) if claim.is_of(asker) => claim.used = Instant::now(),
            // The conversation has often just given this app away, so a task may wait for it.
            Some(claim) => {
                let later = asker.is_background() && claim.task.id.is_empty();
                return Err(ActError { later, ..ActError::new(409, taken(claim, asker)) });
            }
            None => {
                let task = Task { name: asker.task.name.chars().take(LONGEST_NAME).collect(), ..asker.task.clone() };
                self.0.push(Claim { app: app.clone(), session: asker.session.clone(), task, used: Instant::now() });
            }
        }
        Ok(())
    }

    /// The app that this task in the background used last. Its keys go there when they name none.
    pub fn last(&self, asker: &Asker) -> Option<App> {
        let own = self.0.iter().filter(|claim| asker.is_background() && claim.is_of(asker));
        own.max_by_key(|claim| claim.used).map(|claim| claim.app.clone())
    }

    #[cfg(test)]
    pub fn age(&mut self, by: Duration) {
        self.0.iter_mut().for_each(|claim| claim.used = claim.used.checked_sub(by).unwrap_or(claim.used));
    }
}

fn taken(claim: &Claim, asker: &Asker) -> String {
    let app = &claim.app.name;
    let who = match (claim.task.id.is_empty(), claim.task.name.trim()) {
        (true, _) if claim.session == asker.session => "your conversation with the user is using it".to_string(),
        (true, _) => "another AI is using it".into(),
        (_, "") => "another task in the background is using it".into(),
        (_, name) => format!("the task {name:?} in the background is using it"),
    };
    let instead = match (asker.is_background(), claim.task.id.is_empty()) {
        (true, _) => "Do what you can in your other apps, and say in your answer what is left",
        (_, true) => "Try again in some seconds",
        (_, false) => "Leave it to that task, or stop the task first if the user wants this now",
    };
    format!("{app} is taken, so nothing was done there: {who}. {instead}.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn app(pid: u32) -> App {
        App { name: format!("App {pid}"), bundle_id: None, pid }
    }

    fn asker(session: &str, id: &str, running: Option<&[&str]>) -> Asker {
        let running = running.map(|ids| ids.iter().map(ToString::to_string).collect());
        let name = if id.is_empty() { String::new() } else { format!("Task {id}") };
        let task = Task { id: id.into(), name, running };
        Asker { session: session.into(), task, waits: Arc::new(|| true), since: 0, care: Default::default() }
    }

    fn refusal(claims: &mut Claims, pid: u32, asker: &Asker) -> String {
        claims.take(&app(pid), asker).err().map(|e| e.message).unwrap_or_default()
    }

    #[test]
    fn an_app_belongs_to_one_task_and_the_others_are_told_who_has_it() {
        let mut claims = Claims::default();
        let both = Some(&["a", "b"][..]);
        let (a, b, talk) = (asker("s", "a", both), asker("s", "b", both), asker("s", "", both));
        claims.take(&app(1), &a).unwrap();
        claims.take(&app(2), &b).unwrap();
        claims.take(&app(3), &talk).unwrap();
        // As long as the task goes on, also when it waits for something slow.
        claims.age(Duration::from_secs(3600));
        assert!(refusal(&mut claims, 1, &b).contains("\"Task a\" in the background is using it"));
        assert!(refusal(&mut claims, 1, &talk).contains("stop the task first if the user wants this now"));
        claims.take(&app(1), &a).unwrap();
        assert_eq!((claims.last(&a).map(|app| app.pid), claims.last(&b).map(|app| app.pid)), (Some(1), Some(2)));
        assert_eq!(claims.last(&talk), None);
    }

    #[test]
    fn what_a_task_had_is_free_once_it_is_over() {
        let mut claims = Claims::default();
        claims.take(&app(1), &asker("s", "a", Some(&["a"]))).unwrap();
        assert!(!refusal(&mut claims, 1, &asker("s", "", Some(&["a"]))).is_empty());
        claims.take(&app(1), &asker("s", "", Some(&[]))).unwrap();
        // The conversation has it only while it works there.
        let next = asker("s", "b", Some(&["b"]));
        let refused = claims.take(&app(1), &next).unwrap_err();
        assert!(refused.later && refused.message.contains("your conversation with the user"), "{refused:?}");
        claims.age(TALKS);
        claims.take(&app(1), &next).unwrap();
    }

    #[test]
    fn an_ai_that_is_gone_keeps_nothing_and_the_user_goes_first() {
        let mut claims = Claims::default();
        claims.take(&app(1), &asker("one", "a", Some(&["a"]))).unwrap();
        for first in ["", BAR_SESSION] {
            claims.take(&app(1), &asker(first, "", None)).unwrap();
        }
        let other = asker("two", "", Some(&[]));
        assert!(!refusal(&mut claims, 1, &other).is_empty());
        claims.age(WORKS);
        claims.take(&app(1), &other).unwrap();
    }
}
