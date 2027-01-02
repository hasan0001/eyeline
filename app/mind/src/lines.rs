//! Steps that an AI writes into its answer, one on each line: "> click 211". A call of a tool is only heard of when all of it is
//! written, and the AI is asked once more after it. A line is heard of as soon as it ends, and nobody has to be asked again.
//! Every AI can write them, whichever program it comes with.

use crate::system::System;
use crate::words::text;
use serde_json::{Value, json};
use std::mem::take;

/// How a line with a step begins. Nothing that is spoken does.
const MARK: char = '>';

/// For the AI, among its instructions.
pub(crate) fn how(system: System) -> String {
    let held = if system == System::Mac { "cmd" } else { "ctrl" };
    format!(
        "Steps: the quickest way to do something is to write the steps into your answer, each on a line of its own that begins \
         with \"> \". Eyeline does each one as soon as its line is written, while you write the next, just as act would do it. \
         Use act itself only for what these lines cannot say: a script, a grid, a drag, a place in a picture, watch.\n\
         > in Chat\n\
         > click 211\n\
         > click \"Send later\"\n\
         > type 210 Hello, how are you?\n\
         > key {held}+s\n\
         > scroll down 5\n\
         > open Notes\n\
         > open https://example.com\n\
         > done Sent it to Kim.\n\
         \"in\" names the app for the steps after it. An app that runs already needs no open. A control is its number, or its name \
         in quotes. What follows it after type is the text, up to the end of the line, with \\n for Return.\n\
         Write all steps of the order in one answer, also when you do the same for several things: choose one, press its button, \
         choose the next. What only comes or becomes usable with a step, such as Approve once an order is chosen, you click by its \
         name in quotes right after that step. Each step is watched: if one goes wrong, the rest is not done and you are told. So \
         never stop to look whether it has worked. End with done and the few words that the user is to hear. They hear them once \
         it has worked, so write nothing else before or after. Only when you have to read something that decides what comes next, \
         end with \"> look\" instead. Then you are told the words in the window and what can be pressed there. \
         The user hears everything else that you write."
    )
}

/// What a part of an answer is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Piece {
    /// For the person to hear.
    Say(String),
    /// One of the actions of `act`, or all that it is given.
    Step(Value),
    /// All is in the steps. The person hears this when it has worked.
    Done(String),
    /// The AI wants to know what came of the steps, and what can be pressed in this app now.
    Look(Option<String>),
    /// A step that nobody can read.
    Unread(String),
}

/// Reads an answer while it is written.
#[derive(Default)]
pub(crate) struct Lines {
    /// The beginning of a line with a step, or what could become one.
    held: String,
    /// Something is spoken in this line, so no step can begin in it.
    is_spoken: bool,
    /// The app that was named last.
    app: Option<String>,
}

impl Lines {
    /// `more`: what comes next of the answer.
    pub fn hear(&mut self, more: &str) -> Vec<Piece> {
        let (mut pieces, mut said) = (Vec::new(), String::new());
        for letter in more.chars() {
            if self.is_spoken {
                said.push(letter);
                self.is_spoken = letter != '\n';
                continue;
            }
            if letter != '\n' {
                self.held.push(letter);
                // Spaces before the mark change nothing.
                if !self.held.trim_start().is_empty() && !self.held.trim_start().starts_with(MARK) {
                    said += &take(&mut self.held);
                    self.is_spoken = true;
                }
                continue;
            }
            self.end_line(&mut pieces, &mut said);
        }
        say(&mut pieces, &mut said);
        pieces
    }

    /// The answer is over, and the last line may have had no end.
    pub fn end(&mut self) -> Vec<Piece> {
        let (mut pieces, mut said) = (Vec::new(), String::new());
        self.end_line(&mut pieces, &mut said);
        *self = Lines::default();
        pieces
    }

    fn end_line(&mut self, pieces: &mut Vec<Piece>, said: &mut String) {
        let line = take(&mut self.held);
        let Some(step) = line.trim_start().strip_prefix(MARK).map(str::trim) else { return };
        say(pieces, said);
        if !step.is_empty() {
            pieces.extend(self.step(step));
        }
    }

    /// None: it only says for which app the next ones are.
    fn step(&mut self, line: &str) -> Option<Piece> {
        if line.starts_with('{') {
            let Ok(step) = serde_json::from_str::<Value>(line) else { return Some(Piece::Unread(line.into())) };
            return Some(Piece::Step(self.in_app(step)));
        }
        let (verb, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim_start();
        let step = match verb.to_lowercase().trim_end_matches(':') {
            "in" if !rest.is_empty() => {
                self.app = Some(unquoted(rest).into());
                return None;
            }
            "done" => return Some(Piece::Done(unquoted(rest).into())),
            "look" => {
                let named = Some(unquoted(rest)).filter(|name| !name.is_empty()).map(String::from);
                return Some(Piece::Look(named.or_else(|| self.app.clone())));
            }
            "rest" if rest.is_empty() => Some(json!({"type": "rest"})),
            "click" => click(rest),
            "type" => types(rest),
            "key" => key(rest),
            "scroll" => scroll(rest),
            "open" if !rest.is_empty() => Some(self.open(rest)),
            _ => None,
        };
        Some(step.map_or_else(|| Piece::Unread(line.into()), |step| Piece::Step(self.in_app(step))))
    }

    fn open(&mut self, what: &str) -> Value {
        if what.contains("://") {
            return json!({"type": "open", "url": what});
        }
        if let Some(file) = what.strip_prefix("file ") {
            return json!({"type": "open", "name": unquoted(file)});
        }
        // What follows belongs there.
        self.app = Some(unquoted(what).into());
        json!({"type": "open_app"})
    }

    /// With the app that was named, unless the step names one itself. A page or a file is opened in none.
    fn in_app(&self, mut step: Value) -> Value {
        if let (Some(app), Some(step)) = (&self.app, step.as_object_mut())
            && step.get("type").is_none_or(|kind| kind != "open" && kind != "rest")
        {
            step.entry("app").or_insert_with(|| app.as_str().into());
        }
        step
    }
}

fn say(pieces: &mut Vec<Piece>, said: &mut String) {
    if !said.is_empty() {
        pieces.push(Piece::Say(take(said)));
    }
}

fn unquoted(words: &str) -> &str {
    let words = words.trim();
    words.strip_prefix('"').and_then(|words| words.strip_suffix('"')).unwrap_or(words)
}

/// The control at the beginning of a line, by its number or its name in quotes, and what follows it.
fn control(words: &str) -> Option<(&'static str, Value, &str)> {
    if let Some(words) = words.strip_prefix('"') {
        let (name, rest) = words.split_once('"')?;
        return (!name.trim().is_empty()).then(|| ("name", name.into(), rest));
    }
    let (number, rest) = words.split_once(char::is_whitespace).unwrap_or((words, ""));
    Some(("element", number.parse::<u64>().ok()?.into(), rest))
}

fn click(words: &str) -> Option<Value> {
    let (how, words) = match words.split_once(char::is_whitespace) {
        Some(("double", rest)) => (Some(("count", json!(2))), rest.trim_start()),
        Some(("right", rest)) => (Some(("button", json!("right"))), rest.trim_start()),
        _ => (None, words),
    };
    // Whoever writes a name without quotes means all of it.
    let (by, what) = match control(words) {
        Some((by, what, rest)) if rest.trim().is_empty() => (by, what),
        None if !words.is_empty() && !words.contains('"') => ("name", words.into()),
        _ => return None,
    };
    let mut step = json!({"type": "click", by: what});
    if let Some((name, value)) = how {
        step[name] = value;
    }
    Some(step)
}

fn types(words: &str) -> Option<Value> {
    let (by, what, rest) = control(words)?;
    let text = rest.strip_prefix([' ', ':']).unwrap_or(rest).replace("\\n", "\n");
    (!text.is_empty()).then(|| json!({"type": "type", by: what, "text": text}))
}

fn key(words: &str) -> Option<Value> {
    // "+" itself is a key too.
    let (held, key) = match words.strip_suffix('+') {
        Some(before) => (before.trim_end_matches('+'), "+"),
        None => words.rsplit_once('+').unwrap_or(("", words)),
    };
    let held: Option<Vec<_>> = held.split('+').filter(|name| !name.is_empty()).map(held_key).collect();
    let (held, key) = (held?, key.trim());
    if key.is_empty() || key.contains(char::is_whitespace) {
        return None;
    }
    let mut step = json!({"type": "key", "key": key});
    if !held.is_empty() {
        step["modifiers"] = held.into();
    }
    Some(step)
}

fn held_key(name: &str) -> Option<&'static str> {
    Some(match name.trim().to_lowercase().as_str() {
        "cmd" | "command" | "meta" | "win" | "super" => "meta",
        "ctrl" | "control" => "ctrl",
        "alt" | "option" | "opt" => "alt",
        "shift" => "shift",
        _ => return None,
    })
}

fn scroll(words: &str) -> Option<Value> {
    let (to, far) = words.split_once(char::is_whitespace).unwrap_or((words, "5"));
    let far: i64 = far.trim().parse().ok().filter(|far| (1..=100).contains(far))?;
    Some(match to {
        "down" => json!({"type": "scroll", "dy": far}),
        "up" => json!({"type": "scroll", "dy": -far}),
        "right" => json!({"type": "scroll", "dx": far}),
        "left" => json!({"type": "scroll", "dx": -far}),
        _ => return None,
    })
}

/// The steps in an act, as the AI would have written them.
pub(crate) fn written(act: &Value) -> String {
    let steps = crate::words::list(&act["actions"]).iter().map(|step| format!("> {step}"));
    let done = Some(text(&act["done"])).filter(|says| !says.is_empty()).map(|says| format!("> done {says}"));
    steps.chain(done).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;

    /// The same however it is cut into pieces, as far as it is not spoken.
    fn read(answer: &str) -> Vec<Piece> {
        let whole = {
            let mut lines = Lines::default();
            let mut all = lines.hear(answer);
            all.extend(lines.end());
            all
        };
        let mut lines = Lines::default();
        let mut one_by_one: Vec<Piece> = Vec::new();
        let letters = answer.chars().flat_map(|letter| lines.hear(&letter.to_string())).collect::<Vec<_>>();
        for piece in letters.into_iter().chain(lines.end()) {
            match (one_by_one.last_mut(), piece) {
                (Some(Say(before)), Say(more)) => before.push_str(&more),
                (_, piece) => one_by_one.push(piece),
            }
        }
        assert_eq!(whole, one_by_one, "{answer}");
        whole
    }

    #[test]
    fn reads_every_kind_of_step() {
        let answer = "> in Chat\n> click 211\n> click \"Send later\"\n> click double 7\n> click right 7\n> type 210 Hi, 5 of us\\n\n\
            > type \"To\" Kim\n> key cmd+shift+s\n> key enter\n> key cmd++\n> scroll down 3\n> scroll up\n> rest\n> done Sent it.\n";
        let steps = [
            json!({"type": "click", "element": 211, "app": "Chat"}),
            json!({"type": "click", "name": "Send later", "app": "Chat"}),
            json!({"type": "click", "element": 7, "count": 2, "app": "Chat"}),
            json!({"type": "click", "element": 7, "button": "right", "app": "Chat"}),
            json!({"type": "type", "element": 210, "text": "Hi, 5 of us\n", "app": "Chat"}),
            json!({"type": "type", "name": "To", "text": "Kim", "app": "Chat"}),
            json!({"type": "key", "key": "s", "modifiers": ["meta", "shift"], "app": "Chat"}),
            json!({"type": "key", "key": "enter", "app": "Chat"}),
            json!({"type": "key", "key": "+", "modifiers": ["meta"], "app": "Chat"}),
            json!({"type": "scroll", "dy": 3, "app": "Chat"}),
            json!({"type": "scroll", "dy": -5, "app": "Chat"}),
            json!({"type": "rest"}),
        ];
        let expected: Vec<_> = steps.into_iter().map(Step).chain([Done("Sent it.".into())]).collect();
        assert_eq!(read(answer), expected);
    }

    #[test]
    fn what_is_opened_is_where_the_next_steps_go() {
        assert_eq!(
            read("> in Chat\n> open Notes\n> click 3\n> open https://example.com/a\n> open file Invoices"),
            [
                Step(json!({"type": "open_app", "app": "Notes"})),
                Step(json!({"type": "click", "element": 3, "app": "Notes"})),
                Step(json!({"type": "open", "url": "https://example.com/a"})),
                Step(json!({"type": "open", "name": "Invoices"})),
            ]
        );
    }

    #[test]
    fn takes_an_action_as_act_does_and_keeps_the_app_that_it_names() {
        assert_eq!(
            read(
                "> in Chat\n> {\"type\":\"click\",\"x\":4,\"y\":5,\"app\":\"Mail\"}\n> {\"type\":\"wait\",\"ms\":90}\n"
            ),
            [
                Step(json!({"type": "click", "x": 4, "y": 5, "app": "Mail"})),
                Step(json!({"type": "wait", "ms": 90, "app": "Chat"})),
            ]
        );
    }

    #[test]
    fn what_is_spoken_is_spoken_at_once_and_a_step_never_is() {
        assert_eq!(read("Five > three.\nYes."), [Say("Five > three.\nYes.".into())]);
        assert_eq!(
            read("Checking the orders.\n> click 4\n> look\nSo."),
            [
                Say("Checking the orders.\n".into()),
                Step(json!({"type": "click", "element": 4})),
                Look(None),
                Say("So.".into())
            ]
        );
        let mut lines = Lines::default();
        assert_eq!(lines.hear("Hel"), [Say("Hel".into())]);
        assert_eq!(lines.hear("lo.\n  >"), [Say("lo.\n".into())]);
        assert_eq!(lines.hear(" click"), []);
        assert_eq!(lines.hear(" 4"), []);
        assert_eq!(lines.hear("\n"), [Step(json!({"type": "click", "element": 4}))]);
    }

    #[test]
    fn a_look_is_for_the_app_that_was_named_last() {
        let chat = || Look(Some("Chat".into()));
        assert_eq!(read("> in Chat\n> look"), [chat()]);
        assert_eq!(read("> in Mail\n> look Chat"), [chat()]);
    }

    #[test]
    fn a_step_that_cannot_be_read_is_never_guessed() {
        for line in [
            "press 4",
            "click",
            "click \"Send",
            "click 4 5",
            "type 210",
            "type Hello there",
            "key",
            "key hyper+s",
            "key a b",
            "scroll around",
            "scroll down 4000",
            "open",
            "in",
            "{\"type\":",
        ] {
            assert_eq!(read(&format!("> {line}\n")), [Unread(line.into())], "{line}");
        }
        assert_eq!(read(">\n> \n"), []);
    }

    #[test]
    fn the_next_answer_names_its_app_anew() {
        let mut lines = Lines::default();
        lines.hear("> in Chat\n> click 4");
        assert_eq!(lines.end(), [Step(json!({"type": "click", "element": 4, "app": "Chat"}))]);
        assert_eq!(lines.hear("> click 4\n"), [Step(json!({"type": "click", "element": 4}))]);
    }
}
