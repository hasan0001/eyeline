//! What the person reads about what the AI does and wants to do.

use crate::system;
use serde_json::Value;
use std::path::Path;

/// What the AI answers when there is nothing to say.
pub(crate) const NOTHING: &str = "(nothing)";
/// How the engine begins what helped before with an order like this one. It stands under the order.
pub(crate) const HINT: &str = "\n(This worked before for ";
/// How the eye begins the list of what can be used in the app in front, which it writes under an order.
pub(crate) const CONTROLS: &str = "\n(What act can use now";

/// The same for an app that they have named and that is not in front. It stands under the other list.
pub(crate) const ELSEWHERE: &str = "\n(And in ";

/// How the eye begins to say that a sentence was perhaps not for the AI. It stands at the end.
pub(crate) const PERHAPS: &str = "\n(This does not sound like an order.";

/// For a tool of Eyeline's own. `input` is what the AI gives it.
pub(crate) fn eyeline(tool: &str, input: &Value) -> String {
    match tool {
        "look" => "Looking at the screen".into(),
        "watch" => "Watching the screen".into(),
        "elements" => "Looking for the right button".into(),
        "wait_for_change" => "Waiting for the screen to change".into(),
        "tell_me_when" => "Watching until it is ready".into(),
        "act" if input["script"].is_string() => "Working it out".into(),
        "act" => steps(&actions(input)),
        _ => "Working".into(),
    }
}

/// What `act` is to do, each with the app that stands beside them all, unless it names its own.
pub(crate) fn actions(input: &Value) -> Vec<Value> {
    let mut actions = list(&input["actions"]).to_vec();
    if input["app"].is_string() {
        for action in actions.iter_mut().filter_map(Value::as_object_mut) {
            action.entry("app").or_insert_with(|| input["app"].clone());
        }
    }
    actions
}

/// How many steps the AI does with one call of `act`.
pub(crate) fn count(input: &Value) -> usize {
    input["actions"].as_array().map_or(1, Vec::len)
}

fn steps(actions: &[Value]) -> String {
    let mut steps: Vec<String> = Vec::new();
    for action in actions {
        let step = match text(&action["type"]) {
            "click" => "clicking".into(),
            "type" => "typing".into(),
            "key" => "pressing keys".into(),
            "scroll" => "scrolling".into(),
            "drag" => "dragging".into(),
            "move" => "moving the pointer".into(),
            "open_app" => format!("opening {}", action["app"].as_str().unwrap_or("an app")),
            "open" if action["url"].is_string() => "opening a page".into(),
            "open" => "opening a file".into(),
            _ => continue,
        };
        if steps.last() != Some(&step) {
            steps.push(step);
        }
    }
    let line = steps.join(", ");
    match line.split_at_checked(1) {
        Some((first, rest)) => first.to_uppercase() + rest,
        None if actions.iter().any(|action| action["type"] == "wait") => "Waiting".into(),
        None => "Using the mouse".into(),
    }
}

/// The beginning of a long text, and how much is missing. A question that nobody reads to its end protects nobody.
pub(crate) fn shortened(text: &str) -> String {
    const MOST: usize = 700;
    match text.char_indices().nth(MOST) {
        None => text.into(),
        Some((end, _)) => format!("{}\n(and {} more characters)", &text[..end], text[end..].chars().count()),
    }
}

/// With ~ for the home folder.
pub(crate) fn file(path: &str) -> String {
    match Path::new(path).strip_prefix(system::home()) {
        Ok(rest) if !rest.as_os_str().is_empty() => Path::new("~").join(rest).display().to_string(),
        _ => path.into(),
    }
}

// What an AI's program says is taken as it comes: what is missing is empty.

pub(crate) fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}

pub(crate) fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn says_what_eyeline_does_in_plain_words() {
        let act = |actions: Value| eyeline("act", &json!({ "actions": actions }));
        assert_eq!(
            act(json!([{"type": "open_app", "app": "Mail"}, {"type": "click"}, {"type": "click"}])),
            "Opening Mail, clicking"
        );
        assert_eq!(act(json!([{"type": "open_app", "app": "\u{dc}bersicht"}])), "Opening \u{dc}bersicht");
        let beside = json!({"app": "Mail", "actions": [{"type": "open_app"}, {"type": "open_app", "app": "Chat"}]});
        assert_eq!(eyeline("act", &beside), "Opening Mail, opening Chat");
        assert_eq!(
            act(json!([{"type": "open", "url": "https://example.com/a?b=c"}, {"type": "open", "name": "Ads"}])),
            "Opening a page, opening a file"
        );
        assert_eq!(act(json!([{"type": "wait", "ms": 100}])), "Waiting");
        assert_eq!(act(json!(null)), "Using the mouse");
        assert_eq!(eyeline("something new", &json!(null)), "Working");
        assert_eq!((count(&json!({"actions": [1, 2, 3]})), count(&json!(null))), (3, 1));
    }

    #[test]
    fn a_long_text_says_how_much_is_missing() {
        assert_eq!(shortened("short"), "short");
        let long = shortened(&"\u{e4}".repeat(900));
        assert!(long.starts_with("\u{e4}\u{e4}") && long.ends_with("\n(and 200 more characters)"));
    }

    #[test]
    fn a_file_at_home_is_shown_from_there() {
        let plan = system::home().join("plan.txt");
        assert_eq!(file(plan.to_str().unwrap()), Path::new("~").join("plan.txt").display().to_string());
        assert_eq!(file("/work/plan.txt"), "/work/plan.txt");
    }
}
