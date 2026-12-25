//! A short conversation of questions and answers with an AI's program: which models there are, or that somebody signs in.

use crate::child::{Child, Ends};
use crate::running::Event;
use serde_json::{Value, json};
use std::env;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

/// So long a program may take to save what it wants to keep.
const GOODBYE: Duration = Duration::from_secs(3);

pub(crate) struct Talk {
    child: Child,
    queue: Receiver<Event>,
    last_id: u64,
    end: Instant,
}

impl Talk {
    /// It is over after this time, whatever is still open then, or when `Event::Over` comes from the sender.
    pub fn start(mut command: Command, ends: Ends, longest: Duration) -> Option<(Talk, Sender<Event>)> {
        let (sender, queue) = mpsc::channel();
        command.current_dir(env::temp_dir());
        let child = Child::that_ends(ends, command, &sender).ok()?;
        Some((Talk { child, queue, last_id: 0, end: Instant::now() + longest }, sender))
    }

    /// What it answers, or why it refuses. None when it ends or takes too long.
    pub fn ask(&mut self, method: &str, params: Value) -> Option<Result<Value, Value>> {
        self.last_id += 1;
        self.child.write(&json!({"jsonrpc": "2.0", "id": self.last_id, "method": method, "params": params}));
        loop {
            let Event::Said(_, mut said) = self.hear(self.end)? else { return None };
            if said["id"] == self.last_id && said["method"].is_null() {
                return Some(match said.get_mut("error") {
                    Some(error) => Err(error.take()),
                    None => Ok(said["result"].take()),
                });
            }
        }
    }

    /// Something to which it does not answer.
    pub fn tell(&self, what: &Value) {
        self.child.write(what);
    }

    /// Lets it end by itself.
    pub fn finish(mut self) {
        self.child.say_goodbye();
        let end = Instant::now() + GOODBYE;
        while let Some(Event::Said(..)) = self.hear(end) {}
    }

    fn hear(&self, end: Instant) -> Option<Event> {
        self.queue.recv_timeout(end.saturating_duration_since(Instant::now())).ok()
    }
}
