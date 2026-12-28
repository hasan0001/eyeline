//! What goes on in the background while the AI talks and works on.

use crate::system;
use crate::words;
use parts::Task;
use serde_json::Value;
use std::thread;
use std::time::Instant;

/// So many jobs with many steps go on at once. They run in the one program that is there, but each uses an app, and a small
/// computer has little room for apps that work at the same time.
pub(crate) fn helpers() -> usize {
    let cores = thread::available_parallelism().map_or(1, usize::from);
    if system::memory().is_some_and(|bytes| bytes > 8 << 30) && cores > 4 { 3 } else { 2 }
}

pub(crate) struct Work {
    pub id: String,
    pub name: String,
    /// Eyeline watches something for the AI, and it is no work of its own.
    pub is_watch: bool,
    began: Instant,
    /// Its last step, for the AI to tell when it is asked.
    pub doing: String,
}

impl Work {
    pub fn new(id: &str, name: &str, is_watch: bool) -> Work {
        Work { id: id.into(), name: name.into(), is_watch, began: Instant::now(), doing: String::new() }
    }

    pub fn task(&self) -> Task {
        Task { id: self.id.clone(), name: self.name.clone() }
    }
}

/// What Eyeline watches for the AI, by what it gave `tell_me_when`.
pub(crate) fn watch(input: &Value) -> String {
    let app = input["app"].as_str().unwrap_or("it");
    match (input["says"].as_str(), input["gone"].as_str(), input["file"].as_str()) {
        (Some(says), ..) => format!("Waiting until {app} says “{says}”"),
        (_, Some(gone), _) => format!("Waiting until {app} no longer says “{gone}”"),
        (.., Some(file)) => format!("Waiting for the file {}", words::file(file)),
        _ => format!("Waiting for {app}"),
    }
}

/// "Typing in Chat".
pub(crate) fn step(doing: String, input: &Value) -> String {
    match words::actions(input).iter().find_map(|action| action["app"].as_str()) {
        Some(app) => format!("{doing} in {app}"),
        None => doing,
    }
}

/// For the AI, with what the person says. Nothing when nothing goes on.
pub(crate) fn list<'a>(works: impl IntoIterator<Item = &'a Work>) -> String {
    let all: Vec<String> = works
        .into_iter()
        .map(|work| {
            let doing = if work.doing.is_empty() { String::new() } else { format!(", last step: {}", work.doing) };
            let seconds = work.began.elapsed().as_secs();
            format!("{}, for {seconds} seconds{doing} (task_id {})", work.name, work.id)
        })
        .collect();
    if all.is_empty() {
        return String::new();
    }
    format!("\n(In the background now: {}.)", all.join("; "))
}
