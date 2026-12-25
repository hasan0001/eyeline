//! Signing in with one click. The AI's own program does it: it opens its page in the person's browser, waits there for their yes,
//! and keeps the login itself. Eyeline sees no password and no key. Whoever is signed in to the page already has only to
//! approve it.

use crate::child::{Ends, Once, output};
use crate::find::{Places, Program};
use crate::running::Event;
use serde_json::Value;
use std::env;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::Duration;

/// A page that nobody has answered for so long is closed long ago.
const LONGEST: Duration = Duration::from_secs(600);
/// So long a program may take to say whether somebody is signed in.
const SAYING_TAKES: Duration = Duration::from_secs(10);

pub(crate) struct Login {
    queue: Sender<Event>,
    page: Option<Once>,
    longest: Duration,
}

impl Login {
    pub fn new(queue: Sender<Event>) -> Login {
        Login { queue, page: None, longest: LONGEST }
    }

    /// Opens the page. `Event::SignedIn` tells how it has ended, but not after `close`.
    pub fn open(&mut self, places: &Places, program: Option<&Program>, words: &[&str]) {
        self.close();
        let queue = self.queue.clone();
        let done = move |said: Option<Vec<u8>>| drop(queue.send(Event::SignedIn(said.is_some())));
        self.page = program.and_then(|program| {
            let mut command = command(places, program, words);
            // Its browser may keep it open for longer.
            command.stdout(Stdio::null());
            Once::start(command, Ends::Itself, self.longest, done).ok()
        });
        if self.page.is_none() {
            let _ = self.queue.send(Event::SignedIn(false));
        }
    }

    pub fn close(&mut self) {
        self.page = None;
    }
}

/// Of these it is known how to ask. It asks only their programs, and nothing goes to an AI.
pub(crate) fn elsewhere(places: &Places, besides: &str) -> Option<&'static str> {
    let is_in = |id: &str, words: &[&str]| {
        let said = places.find(id).and_then(|program| output(command(places, &program, words), SAYING_TAKES));
        // Codex ends with an error when nobody is signed in. Claude Code says it in JSON.
        said.is_some_and(|said| {
            id == "codex" || serde_json::from_slice(&said).is_ok_and(|said: Value| said["loggedIn"] == true)
        })
    };
    let all = [("claude", ["auth", "status"]), ("codex", ["login", "status"])];
    all.into_iter().find(|(id, words)| *id != besides && is_in(id, words)).map(|(id, _)| id)
}

fn command(places: &Places, program: &Program, words: &[&str]) -> Command {
    let mut command = places.command(program);
    command.args(words);
    as_from_the_desktop(&mut command);
    command
}

/// From a terminal inside Claude Code come variables that make another one behave as its child, with its login.
pub(crate) fn as_from_the_desktop(command: &mut Command) {
    for (name, _) in env::vars_os() {
        let known = name.to_string_lossy().to_uppercase();
        if known.starts_with("CLAUDE") || known.starts_with("ANTHROPIC") {
            command.env_remove(name);
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
