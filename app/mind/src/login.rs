//! Signing in with one click. The AI's own program does it: it opens its page in the person's browser, waits there for their yes,
//! and keeps the login itself. Eyeline sees no password and no key. Whoever is signed in to the page already has only to
//! approve it.

use crate::acp;
use crate::child::{Ends, Once, output};
use crate::find::{Places, Program};
use crate::running::Event;
use crate::talk::Talk;
use serde_json::{Value, json};
use std::env;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

/// A page that nobody has answered for so long is closed long ago.
const LONGEST: Duration = Duration::from_secs(600);
/// So long a program may take to say whether somebody is signed in.
const SAYING_TAKES: Duration = Duration::from_secs(10);

pub(crate) struct Login {
    queue: Sender<Event>,
    page: Option<Page>,
    longest: Duration,
}

/// It closes when this is dropped, and nobody is told.
enum Page {
    /// Of a program that does nothing else.
    Once(#[expect(dead_code, reason = "it lives as long as this")] Once),
    /// Of a program that was asked for it.
    Asked { is_wanted: Arc<AtomicBool>, stop: Sender<Event> },
}

impl Drop for Page {
    fn drop(&mut self) {
        if let Page::Asked { is_wanted, stop } = self {
            is_wanted.store(false, SeqCst);
            let _ = stop.send(Event::Over);
        }
    }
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
            Once::start(command, Ends::Itself, self.longest, done).ok().map(Page::Once)
        });
        if self.page.is_none() {
            let _ = self.queue.send(Event::SignedIn(false));
        }
    }

    /// The same for a program that speaks the Agent Client Protocol, where `method` is its own name for this way to sign in.
    /// `Event::TurnedAway` tells why it did not work, if the program says so.
    pub fn ask(&mut self, mut command: Command, method: &'static str) {
        self.close();
        as_from_the_desktop(&mut command);
        let Some((talk, stop)) = Talk::start(command, Ends::Itself, self.longest) else {
            return drop(self.queue.send(Event::SignedIn(false)));
        };
        let is_wanted = Arc::new(AtomicBool::new(true));
        self.page = Some(Page::Asked { is_wanted: is_wanted.clone(), stop });
        let queue = self.queue.clone();
        thread::spawn(move || {
            let ended = authenticate(talk, method);
            if is_wanted.load(SeqCst) {
                let _ = queue.send(ended);
            }
        });
    }

    pub fn close(&mut self) {
        self.page = None;
    }
}

fn authenticate(mut talk: Talk, method: &str) -> Event {
    let mut ask = || {
        talk.ask("initialize", acp::hello())?.ok()?;
        talk.ask("authenticate", json!({"methodId": method}))
    };
    match ask() {
        None => Event::SignedIn(false),
        Some(Err(why)) => Event::TurnedAway(acp::reason(&why)),
        Some(Ok(_)) => {
            // The next one has to find what this one keeps.
            talk.finish();
            Event::SignedIn(true)
        }
    }
}

/// Of these it is known how to ask. It asks only their programs, and nothing goes to an AI.
pub(crate) fn elsewhere(places: &Places, besides: &str) -> Option<&'static str> {
    let is_in = |name: &str, words: &[&str]| {
        let said = places.find(name).and_then(|program| output(command(places, &program, words), SAYING_TAKES));
        // Claude Code says it in JSON. The others end with an error when nobody is signed in.
        said.is_some_and(|said| {
            name != "claude" || serde_json::from_slice(&said).is_ok_and(|said: Value| said["loggedIn"] == true)
        })
    };
    // Gemini can only be asked by beginning a conversation, which may open its page.
    let all = [
        ("claude", "claude", ["auth", "status"]),
        ("codex", "codex", ["login", "status"]),
        ("antigravity", "agy", ["login", "--status"]),
    ];
    all.into_iter().find(|(id, name, words)| *id != besides && is_in(name, words)).map(|(id, ..)| id)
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
