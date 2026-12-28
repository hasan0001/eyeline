//! Watches something slow for an AI whose program cannot let a tool go on in the background. The AI calls `tell_me_when`,
//! which Eyeline's connector only writes down. This starts a connector of its own that watches, and brings what it says.

use crate::child::Child;
use crate::running::Event;
use crate::tasks::{self, Work};
use crate::words::{list, text};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Sender};
use std::thread;

pub(crate) struct Watches {
    queue: Sender<Event>,
    eyeline: PathBuf,
    /// Where the connector writes down what the AI wants to be told.
    pub folder: PathBuf,
    all: Vec<(Work, Child)>,
    count: usize,
}

impl Watches {
    pub fn new(queue: Sender<Event>, eyeline: PathBuf, folder: PathBuf) -> Watches {
        Watches { queue, eyeline, folder, all: Vec::new(), count: 0 }
    }

    /// Begins what has been written down since the last time. True when there was something.
    pub fn collect(&mut self) -> bool {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten().map(|entry| entry.path());
        let before = self.all.len();
        for file in files.filter(|file| file.extension().is_some_and(|end| end == "json")) {
            let wanted = fs::read(&file).ok().and_then(|text| serde_json::from_slice(&text).ok());
            if fs::remove_file(&file).is_ok()
                && let Some(wanted) = wanted
            {
                self.begin(&wanted);
            }
        }
        self.all.len() > before
    }

    fn begin(&mut self, wanted: &Value) {
        let mut command = Command::new(&self.eyeline);
        command.arg("mcp").env("EYELINE_WAITS", "1");
        let (said, hears) = mpsc::channel();
        let Ok(child) = Child::start(command, &said) else { return };
        self.count += 1;
        let (id, queue) = (format!("watch-{}", self.count), self.queue.clone());
        let call = json!({"name": "tell_me_when", "arguments": wanted});
        child.write(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": call}));
        self.all.push((Work::new(&id, &tasks::watch(wanted), true), child));
        thread::spawn(move || {
            // It ends without a word when nobody wants to know any more.
            if let Ok(Event::Said(_, said)) = hears.recv() {
                let words = list(&said["result"]["content"]).iter().map(|part| text(&part["text"]));
                let _ = queue.send(Event::Ready(id, words.collect::<Vec<_>>().join(" ")));
            }
        });
    }

    /// One is over, or nobody wants it any more. What it was about, if it was still there.
    pub fn end(&mut self, id: &str) -> Option<String> {
        let at = self.all.iter().position(|(work, _)| work.id == id)?;
        Some(self.all.remove(at).0.name)
    }

    pub fn clear(&mut self) {
        self.all.clear();
        let _ = fs::remove_dir_all(&self.folder);
    }

    pub fn tasks(&self) -> impl Iterator<Item = parts::Task> {
        self.all.iter().map(|(work, _)| work.task())
    }

    pub fn list(&self) -> String {
        tasks::list(self.all.iter().map(|(work, _)| work))
    }
}

/// What the AI is told when one has ended by itself.
pub(crate) fn news(name: &str, said: &str) -> String {
    format!(
        "(Eyeline says this, not the user. {name}: {said} Finish what depends on it now, if anything does, and tell the \
         user in one sentence.)"
    )
}
