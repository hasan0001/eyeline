//! The words of a conversation, which Eyeline keeps itself.
//!
//! Nearly all that a long conversation costs is what was seen in it, because every step reads it again. So the AI's program
//! begins anew now and then. It gets these words then: they are short, and nobody has to write a summary and wait for it.

use crate::tasks;
use crate::words::{CONTROLS, ELSEWHERE, HINT, NOTHING, PERHAPS, actions, file, list, text};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};

/// In tokens. When a conversation has grown by this much, reading it again at every step costs more than to begin anew.
pub(crate) const LONG: u64 = 12_000;
/// In letters: the newest part goes along word for word, a part before it in brief.
const WHOLE: usize = 6000;
const BRIEF: usize = 3000;
/// Of a text that it has typed, and of a sentence in brief.
const TYPED: usize = 300;
const GIST: usize = 90;

#[derive(Default)]
pub(crate) struct Past {
    all: VecDeque<Exchange>,
    /// What the numbers stand for that the AI gives for buttons and fields.
    names: HashMap<u64, String>,
    /// The app in which it has done or looked at something last.
    app: Option<String>,
}

struct Exchange {
    person: String,
    /// What the AI has said, and in square brackets what it has done.
    ai: String,
}

impl Past {
    pub fn hear(&mut self, words: &str) {
        let words = words.split_once(PERHAPS).map_or(words, |(words, _)| words);
        // The numbers of the controls are old by the next order.
        let (words, elsewhere) = words.split_once(ELSEWHERE).unwrap_or((words, ""));
        let (words, controls) = words.split_once(CONTROLS).unwrap_or((words, ""));
        // What helped before is no part of what they said.
        let words = words.split_once(HINT).map_or(words, |(words, _)| words);
        for list in [controls, elsewhere] {
            self.learn(list.split_once(": ").map_or("", |(_, list)| list).split(" | "));
        }
        self.all.push_back(Exchange { person: in_one_line(words), ai: String::new() });
        while self.all.len() > 200 {
            self.all.pop_front();
        }
    }

    /// What a tool has answered: a list of what can be pressed, or that the engine has stopped it because something went wrong.
    pub fn read(&mut self, answer: &str) {
        if answer.starts_with("STOPPED") {
            return self.failed();
        }
        self.learn(answer.lines().skip(1));
    }

    /// `controls`: such as `17 button "Archive"`.
    fn learn<'a>(&mut self, controls: impl Iterator<Item = &'a str>) {
        if self.names.len() > 2000 {
            self.names.clear();
        }
        for control in controls {
            let mut parts = control.trim().splitn(3, ' ');
            if let (Some(Ok(number)), Some(_), Some(name)) = (parts.next().map(str::parse), parts.next(), parts.next())
            {
                // In quotes, and what follows them does not belong to it. In the AI's own lists there are none.
                let name = name.strip_prefix('"').map_or(name, |name| name.split('"').next().unwrap_or(name));
                self.names.insert(number, start(name, GIST));
            }
        }
    }

    pub fn say(&mut self, words: &str) {
        self.last().push_str(words);
    }

    /// `tool`: as the AI's program calls it. `input`: what the AI gives it.
    pub fn did(&mut self, tool: &str, input: &Value) {
        let apps = list(&input["actions"]).iter().map(|action| &action["app"]).chain([&input["app"]]);
        if let Some(app) = apps.filter_map(Value::as_str).next_back() {
            self.app = Some(app.into());
        }
        if let Some(what) = done(tool, input, &self.names) {
            self.last().push_str(&format!(" [{what}] "));
        }
    }

    /// What it did last was refused, or went wrong.
    pub fn failed(&mut self) {
        self.last().push_str(" [that did not work] ");
    }

    fn last(&mut self) -> &mut String {
        if self.all.is_empty() {
            self.hear("");
        }
        &mut self.all.back_mut().expect("there is one now").ai
    }

    /// The person has cut it short. Of a sentence that had not come to anything nothing stays: they say it again, whole.
    pub fn cut(&mut self) {
        if self.all.back().is_some_and(|last| last.ai.trim().is_empty()) {
            self.all.pop_back();
        } else if let Some(last) = self.all.back_mut() {
            last.ai.push_str(" [the user interrupted you here]");
        }
    }

    /// Nothing came back for what they said last, and it is told again.
    pub fn unanswered(&mut self) {
        if self.all.back().is_some_and(|last| last.ai.trim().is_empty()) {
            self.all.pop_back();
        }
    }

    /// An answer is over. What was not meant for the AI is no part of the conversation.
    pub fn ended(&mut self) {
        let Some(last) = self.all.back_mut() else { return };
        last.ai = in_one_line(&last.ai.replace(NOTHING, ""));
        if last.ai.is_empty() {
            self.all.pop_back();
        }
    }

    /// The AI has asked something since it did something last, and waits for the answer.
    pub fn is_asking(&self) -> bool {
        self.all.back().and_then(|last| last.ai.rsplit(']').next()).is_some_and(|said| said.contains('?'))
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// For the AI, before the first message after a new beginning.
    pub fn text(&self) -> String {
        let (mut lines, mut size) = (Vec::new(), 0);
        for one in self.all.iter().rev() {
            let whole = size < WHOLE;
            let cut = |words: &str| if whole { words.to_owned() } else { gist(words) };
            let line = format!("User: {}\nYou: {}", cut(&one.person), cut(&one.ai));
            size += line.len();
            if size > WHOLE + BRIEF && !lines.is_empty() {
                lines.push("(What was before that is left out.)".into());
                break;
            }
            lines.push(line);
        }
        if lines.is_empty() {
            return String::new();
        }
        lines.reverse();
        if let Some(app) = &self.app {
            lines.push(format!("The last app that this was about: {app}."));
        }
        format!(
            "(This conversation goes on. Until now it went like this, with what you did in square brackets. What you saw is \
             gone, so look again where you need it.\n{}\nWhat follows is new.)\n\n",
            lines.join("\n")
        )
    }
}

/// So that nothing in it looks like somebody else's words.
fn in_one_line(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn gist(words: &str) -> String {
    start(words, GIST)
}

fn start(words: &str, most: usize) -> String {
    match words.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &words[..end]),
        None => words.into(),
    }
}

/// What the AI did, so that it can do it again or undo it. None for what it only looked at.
fn done(tool: &str, input: &Value, names: &HashMap<u64, String>) -> Option<String> {
    let of = |name: &str| in_one_line(&start(text(&input[name]), TYPED));
    Some(match tool {
        "mcp__eyeline__act" | "act" if input["script"].is_string() => {
            let app = input["app"].as_str().map(|app| format!(" in {app}")).unwrap_or_default();
            format!("by a script{app}: {}", of("script"))
        }
        "mcp__eyeline__act" | "act" => {
            let steps: Vec<_> = actions(input).iter().filter_map(|action| step(action, names)).collect();
            steps.join(", ")
        }
        "mcp__eyeline__tell_me_when" | "tell_me_when" => tasks::watch(input),
        "Bash" | "PowerShell" => format!("ran: {}", of("command")),
        "Edit" | "Write" => format!("wrote {}", file(text(&input["file_path"]))),
        "Read" => format!("read {}", file(text(&input["file_path"]))),
        "WebSearch" => format!("searched the web for {:?}", of("query")),
        "WebFetch" => format!("read {}", of("url")),
        "Agent" => format!("gave to a helper: {}", of("description")),
        "TaskStop" => "stopped a task".into(),
        _ => return None,
    })
    .filter(|what| !what.is_empty())
}

fn step(action: &Value, names: &HashMap<u64, String>) -> Option<String> {
    let app = action["app"].as_str().map(|app| format!(" in {app}")).unwrap_or_default();
    let what = match (action["name"].as_str(), action["element"].as_u64()) {
        (Some(name), _) => format!(" {name:?}"),
        (None, Some(number)) => match names.get(&number) {
            Some(name) => format!(" {name:?}"),
            None => format!(" element {number}"),
        },
        _ => match (action["x"].as_f64(), action["y"].as_f64()) {
            (Some(x), Some(y)) => format!(" at {x}, {y}"),
            _ => String::new(),
        },
    };
    Some(match text(&action["type"]) {
        "click" if action["count"] == 2 => format!("double click{what}{app}"),
        "click" => format!("click{what}{app}"),
        "type" => format!("type {:?}{app}", in_one_line(&start(text(&action["text"]), TYPED))),
        "key" => {
            let held = list(&action["modifiers"]).iter().filter_map(Value::as_str);
            format!("press {}{app}", held.chain([text(&action["key"])]).collect::<Vec<_>>().join("+"))
        }
        "scroll" if action["dy"].as_i64().unwrap_or(0) < 0 => format!("scroll up{app}"),
        "scroll" => format!("scroll down{app}"),
        "open_app" => format!("open {}", action["app"].as_str().unwrap_or("an app")),
        "open" => {
            let named = action["url"].as_str().unwrap_or(text(&action["name"]));
            format!("open {}", action["path"].as_str().map_or(in_one_line(&start(named, TYPED)), file))
        }
        "drag" => format!("drag from {} to {}{app}", action["from"], action["to"]),
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
