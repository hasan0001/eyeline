//! What an AI has written already and nobody has carried out: the steps after a stop, or a whole act that was held back because
//! the person began to speak. `{"rest": true}` does it, so that the AI does not write the same list again while they wait.

use super::meant;
use crate::hub::lock;
use crate::input::Modifier;
use crate::orders::{is_risky, is_shortcut};
use crate::quiet::menu::key_name;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// The argument that asks for it.
pub const REST: &str = "rest";
/// Beside a step before which the rest ends, although only those that are done already tell why.
pub const SENDS: &str = "sends";
/// In seconds. What is older belongs to something that they have long left behind.
const KEPT: f64 = 180.0;
const NOTHING: &str =
    "Nothing was done, because nothing is left of an act of the last 3 minutes. Give the steps themselves.";
/// In a field with one of these words in its name, Return only looks for something. "Email address" is none of them.
const SEARCHES: [&str; 4] = ["search", "find", "url", "filter"];
/// With Command or Ctrl these only choose, copy, put in, take back or save.
const EDITS: [&str; 5] = ["a", "c", "v", "z", "s"];

/// An act that was not carried out, or not to its end.
#[derive(Clone, Debug, PartialEq)]
pub struct Rest {
    pub args: Map<String, Value>,
    /// When it was left, in seconds since 1970.
    pub at: f64,
}

/// By the task whose AI has written it. The conversation with the person has none. Without arguments: the last act has left
/// nothing, and what an older one had left is no longer what is meant.
static LEFT: Mutex<BTreeMap<String, Rest>> = Mutex::new(BTreeMap::new());
/// The controls that the AI or its script was told of here, by number, and whether they may do so. The eye tells its AI of others.
static NAMED: Mutex<BTreeMap<u64, bool>> = Mutex::new(BTreeMap::new());

/// The AI, or its script, was told of this control.
pub fn heed(control: &Value) {
    let may_send = control["label"].as_str().is_none_or(|name| name.trim().is_empty() || is_risky(name));
    if let Some(number) = control["id"].as_u64() {
        // Another list may have only the beginning of its name.
        *lock(&NAMED).entry(number).or_default() |= may_send;
    }
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64())
}

/// Keep it for whoever asks for the rest. How many of its steps would be done then.
pub fn keep(task: &str, rest: Rest) -> usize {
    let steps = steps_of(&rest.args).map_or(0, harmless);
    let rest = if steps > 0 { rest } else { Rest { args: Map::new(), ..rest } };
    lock(&LEFT).insert(task.into(), rest);
    steps
}

/// The last act was stopped, and nobody may go on with what is left of it.
pub fn nothing(task: &str) {
    lock(&LEFT).insert(task.into(), Rest { args: Map::new(), at: now() });
}

/// Another act was carried out, which began at `since` and did not ask for the rest. Some steps can have put right what went wrong.
/// But as many as were left are most likely the same once more, and whatever opens something or is a script leads elsewhere.
pub fn passed(task: &str, act: &Map<String, Value>, since: f64) {
    let mut left = lock(&LEFT);
    let Some(rest) = left.get_mut(task).filter(|rest| rest.at < since) else { return };
    let (steps, had) = (steps_of(act).unwrap_or_default(), steps_of(&rest.args).unwrap_or_default());
    let is_short = steps.is_empty() || steps.len() < had.len();
    if act.contains_key("script") || !is_short || steps.iter().any(|step| step["type"] == "open") {
        rest.args.clear();
    }
}

fn steps_of(args: &Map<String, Value>) -> Option<&[Value]> {
    args.get("actions")?.as_array().map(Vec::as_slice)
}

/// It was asked for, and nothing of it could be done.
pub fn put_back(task: &str, rest: Rest) {
    lock(&LEFT).entry(task.into()).or_insert(rest);
}

/// The newer one of what was left here and of what the program that runs this connector has written down, which is gone then.
pub fn take(task: &str) -> Result<Rest, String> {
    let here = lock(&LEFT).remove(task);
    let file = std::env::var_os("EYELINE_REST").filter(|file| !file.is_empty() && task.is_empty());
    let written = file.and_then(|file| read(file.into()));
    newest(here, written, now()).filter(|rest| !rest.args.is_empty()).ok_or_else(|| NOTHING.into())
}

fn newest(here: Option<Rest>, written: Option<Rest>, now: f64) -> Option<Rest> {
    let is_fresh = |rest: &Rest| now - rest.at <= KEPT;
    let here = here.filter(is_fresh);
    let Some(mut written) = written.filter(is_fresh) else { return here };
    // The program may count in whole seconds, and takes the file away when another act goes out.
    if here.as_ref().is_some_and(|here| here.at >= written.at + 1.0) {
        return here;
    }
    // What was held back was itself the wish for the rest.
    if written.args.remove(REST).is_some_and(|wants| is_yes(&wants)) {
        let here = here.filter(|here| !here.args.is_empty())?;
        return Some(Rest { args: joined(written.args, here.args), at: here.at });
    }
    Some(written)
}

/// `{"args": <the arguments of that act>, "at": <seconds since 1970>}`. Without arguments: nobody does that act any more, and what an
/// older one had left is no longer what is meant.
fn read(file: PathBuf) -> Option<Rest> {
    let text = std::fs::read(&file).ok()?;
    // Else it would be done with each wish for the rest once more.
    std::fs::remove_file(&file).ok()?;
    let said: Value = serde_json::from_slice(&text).ok()?;
    let mut args = meant::of(said["args"].as_object()?);
    // Some programs have their AI write a title beside the arguments. It is none, and for it the whole act would be refused.
    args.retain(|name, _| !name.starts_with("tool"));
    Some(Rest { args, at: said["at"].as_f64()? })
}

pub fn is_yes(value: &Value) -> bool {
    value == true || value.as_str().is_some_and(|word| word.trim().eq_ignore_ascii_case("true"))
}

/// First what the AI gives now, such as the step that puts right what went wrong, and then what was left.
pub fn joined(mut given: Map<String, Value>, mut left: Map<String, Value>) -> Map<String, Value> {
    // Which task it is for says the program with each call.
    left.remove("task");
    if let (Some(Value::Array(first)), Some(Value::Array(then))) = (given.get_mut("actions"), left.get_mut("actions")) {
        first.append(then);
        left.remove("actions");
    }
    left.extend(given);
    left
}

/// How many of these steps come before the first one that sends, buys or deletes something, as far as its words tell. That one
/// the AI gives itself, now that it knows what has gone wrong or what they have said since.
pub fn harmless(steps: &[Value]) -> usize {
    let closing = closing(steps);
    (0..steps.len())
        .find(|&at| closing == Some(at) || sends(&steps[at], at.checked_sub(1).map(|before| &steps[before])))
        .unwrap_or(steps.len())
}

/// The first press at a place below all that is typed. Nobody knows what lies there, and mostly it is the button that sends a form.
pub fn closing(steps: &[Value]) -> Option<usize> {
    let last = steps.iter().rposition(|step| step["type"] == "type" || step["type"] == "key")?;
    let is_form = steps[..=last].iter().any(|step| step["type"] == "type");
    let is_press =
        |step: &Value| step["type"] == "click" && ["name", "element", "area"].iter().all(|what| step[*what].is_null());
    (last + 1..steps.len()).find(|&at| is_form && is_press(&steps[at]))
}

fn sends(step: &Value, before: Option<&Value>) -> bool {
    let text = |step: &Value, what: &str| step[what].as_str().unwrap_or_default().to_lowercase();
    let searches = |step: &Value| {
        let name = text(step, "name");
        step["type"] == "type" && name.split(|c: char| !c.is_alphanumeric()).any(|word| SEARCHES.contains(&word))
    };
    if step[SENDS] == true {
        return true;
    }
    match step["type"].as_str() {
        Some("type") => text(step, "text").contains(['\n', '\r']) && !searches(step),
        Some("key") => {
            let held: Vec<Modifier> = serde_json::from_value(step["modifiers"].clone()).unwrap_or_default();
            match key_name(step["key"].as_str().unwrap_or_default()).as_str() {
                "enter" => !before.is_some_and(searches),
                "delete" | "backspace" => true,
                // Cmd+Shift+D sends a mail, and Cmd+W closes what was written.
                _ if held.iter().all(|one| *one == Modifier::Shift) => false,
                key => {
                    let edits = matches!(held[..], [Modifier::Meta | Modifier::Ctrl]) && EDITS.contains(&key);
                    !edits && !is_shortcut(key, &held)
                }
            }
        }
        Some("click") => {
            let name = text(step, "name");
            // Without a name nobody knows what it does.
            let may_send = |number| lock(&NAMED).get(&number).copied().unwrap_or(name.is_empty());
            is_risky(&name) || step["element"].as_u64().is_some_and(may_send)
        }
        _ => false,
    }
}

/// What the AI hears of such a step.
pub fn left_out(step: &Value) -> String {
    let what = ["name", "key", "text"].iter().find_map(|what| step[*what].as_str());
    let what = what.map_or_else(|| "One step".into(), |what| json!(what).to_string());
    format!(
        "{what} and what comes after it was left out: what may send, buy or delete is never done from a rest. Give it yourself, \
         if it is still right."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rest(args: Value, at: f64) -> Option<Rest> {
        Some(Rest { args: args.as_object().unwrap().clone(), at })
    }

    #[test]
    fn the_newer_one_counts_and_none_that_is_old() {
        let (here, written) = (|at| rest(json!({"actions": [1]}), at), |at| rest(json!({"script": "2"}), at));
        for (left, is) in [
            ((here(900.0), None), here(900.0)),
            ((None, written(900.0)), written(900.0)),
            ((here(900.0), written(901.0)), written(901.0)),
            ((here(900.8), written(900.0)), written(900.0)),
            ((here(901.0), written(900.0)), here(901.0)),
            ((here(819.0), None), None),
            ((None, written(819.0)), None),
            ((here(819.0), written(820.0)), written(820.0)),
            ((None, None), None),
        ] {
            assert_eq!(newest(left.0.clone(), left.1.clone(), 1000.0), is, "{left:?}");
        }
        // They spoke just as it wanted to go on, and it had something to put right first.
        let again = rest(json!({"rest": true, "actions": [0], "done": "Done."}), 950.0);
        assert_eq!(
            newest(here(900.0), again.clone(), 1000.0),
            rest(json!({"actions": [0, 1], "done": "Done."}), 900.0)
        );
        assert_eq!(newest(None, again.clone(), 1000.0), None);
        assert_eq!(newest(rest(json!({}), 900.0), again, 1000.0), None, "the last act has left nothing");
    }

    #[test]
    fn what_sends_buys_or_deletes_is_no_part_of_a_rest() {
        heed(&json!({"id": 5005, "label": "Send"}));
        heed(&json!({"id": 5006, "label": "Next"}));
        heed(&json!({"id": 5007, "label": ""}));
        let (enter, seven) =
            (json!({"type": "key", "key": "Enter"}), json!({"type": "type", "x": 1, "y": 2, "text": "7"}));
        for step in [
            json!({"type": "click", "name": "Send"}),
            json!({"type": "click", "name": "Buy now for 12 euros"}),
            json!({"type": "click", "name": "Delete the folder"}),
            json!({"type": "click", "element": 5005}),
            // One without a name, and those of which only the eye has told the AI.
            json!({"type": "click", "element": 5007}),
            json!({"type": "click", "element": 5008}),
            json!({"type": "click", "element": 5008, "name": "Send"}),
            json!({"type": "type", "name": "Message", "text": "On my way\n"}),
            json!({"type": "type", "name": "Reply in Outlook", "text": "Yes\n"}),
            json!({"type": "type", "name": "Email address", "text": "kim@example.com\n"}),
            json!({"type": "key", "key": "Del"}),
            json!({"type": "key", "key": "backspace", "modifiers": ["meta"]}),
            json!({"type": "key", "key": "\n"}),
            json!({"type": "key", "key": "d", "modifiers": ["cmd", "shift"]}),
            json!({"type": "key", "key": "s", "modifiers": ["alt"]}),
            json!({"type": "key", "key": "w", "modifiers": ["meta"]}),
            enter.clone(),
        ] {
            assert_eq!(harmless(&[seven.clone(), step.clone(), seven.clone()]), 1, "{step}");
        }
        let search = |text: &str| json!({"type": "type", "name": "Search", "text": text});
        for steps in [
            vec![search("cats\n")],
            vec![search("cats"), enter],
            vec![json!({"type": "key", "key": "A", "modifiers": ["meta"]}), seven.clone()],
            vec![json!({"type": "key", "key": "down", "modifiers": ["shift"]}), json!({"type": "key", "key": "tab"})],
            vec![json!({"type": "key", "key": "f", "modifiers": ["ctrl"]}), seven.clone()],
            vec![json!({"type": "click", "name": "Next"}), json!({"type": "click", "element": 5006}), seven.clone()],
            vec![json!({"type": "click", "element": 5008, "name": "Next"}), seven],
        ] {
            assert_eq!(harmless(&steps), steps.len(), "{steps:?}");
        }
    }
}
