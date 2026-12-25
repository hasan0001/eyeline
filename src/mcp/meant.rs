//! What small models write to `act`, put into the form that it takes. Nothing is guessed here: each of these can mean one
//! thing only. Most were seen in practice, and each cost a step of the AI, which reads all of the conversation again.

use serde_json::{Map, Value, json};

/// These belong beside the actions, and so not to a single one that was written without the list.
const BESIDE: [&str; 6] = ["app", "window", "done", "task", "script", "actions"];
/// What each of them wants comes with every answer of `act`.
const LOOKS: [&str; 3] = ["look", "read", "screenshot"];
const NUMBERS: [&str; 8] = ["element", "window", "x", "y", "count", "dx", "dy", "ms"];

/// The arguments of `act` as they are meant.
pub fn of(given: &Map<String, Value>) -> Map<String, Value> {
    let mut args = given.clone();
    args.retain(|_, value| !is_blank(value));
    numbered(&mut args);
    // The list as JSON in quotes, or one action without a list around it.
    let list = args.get("actions").and_then(Value::as_str).and_then(|text| serde_json::from_str(text).ok());
    match list.or_else(|| args.get("actions").cloned()) {
        Some(one @ Value::Object(_)) => drop(args.insert("actions".into(), json!([one]))),
        Some(list @ Value::Array(_)) => drop(args.insert("actions".into(), list)),
        _ => {}
    }
    if args.get("type").is_some_and(Value::is_string) && !args.contains_key("actions") && !args.contains_key("script") {
        let (beside, action): (Map<_, _>, Map<_, _>) =
            args.into_iter().partition(|(name, _)| BESIDE.contains(&name.as_str()));
        args = beside;
        args.insert("actions".into(), json!([action]));
    }
    if args.contains_key("app") && args.keys().all(|name| ["app", "done", "task"].contains(&name.as_str())) {
        args.insert("actions".into(), json!([{"type": "open_app"}]));
    }
    let mut done = None;
    if let Some(actions) = args.get_mut("actions").and_then(Value::as_array_mut) {
        for action in actions.iter_mut().filter_map(Value::as_object_mut) {
            done = action.remove("done").filter(|says| !is_blank(says)).or(done);
            action.retain(|name, value| name == "text" || !is_blank(value));
            numbered(action);
        }
    }
    if let Some(done) = done {
        args.entry("done").or_insert(done);
    }
    // First to the app, and then the script. Anything else could be the same steps twice.
    let goes = |action: &Value| ["open_app", "open", "wait"].iter().any(|kind| action["type"] == *kind);
    if let (Some(actions), Some(script)) = (args.get("actions").and_then(Value::as_array), args.get("script"))
        && let (true, Some(script)) = (actions.iter().all(goes), script.as_str())
    {
        let first: String = actions.iter().map(|action| format!("act({action}); ")).collect();
        let whole = first + script;
        args.remove("actions");
        args.insert("script".into(), whole.into());
    }
    args
}

/// Steps that only want to see what is there.
pub fn is_look(action: &Value) -> bool {
    action["type"].as_str().is_some_and(|kind| LOOKS.contains(&kind))
}

/// The app that this step opens. Some say its name as `name`, or `open` for `open_app`.
pub fn opened(action: &Map<String, Value>) -> Option<Value> {
    let is = |kind: &str| action.get("type").is_some_and(|given| given == kind);
    let has_more = ["name", "path", "url"].iter().any(|what| action.contains_key(*what));
    match action.get("app") {
        _ if is("open_app") => action.get("name").or(action.get("app")).cloned(),
        app if is("open") && !has_more => app.cloned(),
        _ => None,
    }
}

/// An order that is carried out with nothing but opening an app was to see it, so that comes to the front. Small models said
/// "Done." of one that had opened behind the others. Whoever gives `front` is taken at their word.
pub fn to_be_seen(actions: &mut [Value]) {
    if actions.iter().any(|action| !["open_app", "open", "wait"].iter().any(|kind| action["type"] == *kind)) {
        return;
    }
    if let Some(last) = actions.iter_mut().rfind(|action| action["type"] != "wait").and_then(Value::as_object_mut) {
        last.entry("front").or_insert(true.into());
    }
}

fn is_blank(value: &Value) -> bool {
    value.is_null() || value.as_str().is_some_and(str::is_empty)
}

/// Numbers in quotes.
fn numbered(all: &mut Map<String, Value>) {
    for name in NUMBERS {
        let Some(value) = all.get_mut(name) else { continue };
        let number = value.as_str().and_then(|text| serde_json::from_str::<Value>(text.trim()).ok());
        if let Some(number) = number.filter(Value::is_number) {
            *value = number;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(given: Value, meant: Value) {
        assert_eq!(Value::from(of(given.as_object().unwrap())), meant, "{given}");
    }

    #[test]
    fn one_action_needs_no_list_around_it() {
        let click = json!({"type": "click", "name": "Order 5"});
        is(json!({"type": "click", "app": "Orders", "name": "Order 5"}), json!({"app": "Orders", "actions": [click]}));
        is(json!({"actions": click, "done": "Done."}), json!({"actions": [click], "done": "Done."}));
        is(json!({"actions": json!([click]).to_string()}), json!({"actions": [click]}));
        is(json!({"actions": "click"}), json!({"actions": "click"}));
    }

    #[test]
    fn an_app_alone_is_opened_and_a_script_begins_there() {
        is(json!({"app": "Orders"}), json!({"app": "Orders", "actions": [{"type": "open_app"}]}));
        let open = json!({"type": "open_app", "app": "Chat"});
        let both = |action: &Value| json!({"actions": [action], "script": "print(1)"});
        is(both(&open), json!({"script": format!("act({open}); print(1)")}));
        // This could be the same step twice.
        let click = json!({"type": "click", "name": "Send"});
        is(both(&click), both(&click));
    }

    #[test]
    fn what_is_filled_in_with_nothing_is_left_out_and_done_may_stand_in_the_last_action() {
        let given = json!({"app": "", "done": "", "actions": [{"type": "type", "name": "To", "role": "", "url": null, "text": ""}]});
        is(given, json!({"actions": [{"type": "type", "name": "To", "text": ""}]}));
        let given =
            json!({"actions": [{"type": "key", "key": " "}, {"type": "click", "element": "18", "done": "Sent."}]});
        is(given, json!({"done": "Sent.", "actions": [{"type": "key", "key": " "}, {"type": "click", "element": 18}]}));
        is(
            json!({"window": "3", "actions": [{"type": "type", "text": "3"}]}),
            json!({"window": 3, "actions": [{"type": "type", "text": "3"}]}),
        );
    }

    #[test]
    fn what_was_only_to_be_opened_comes_to_the_front() {
        let seen = |mut actions: Value| {
            to_be_seen(actions.as_array_mut().unwrap());
            actions
        };
        let (open, wait) = (json!({"type": "open_app", "name": "Orders"}), json!({"type": "wait", "ms": 500}));
        let front = json!({"type": "open_app", "name": "Orders", "front": true});
        assert_eq!(seen(json!([open, wait])), json!([front, wait]));
        let more = json!([open, {"type": "click", "name": "Order 1"}]);
        assert_eq!(seen(more.clone()), more, "then the click was the order, and may happen behind");
        let behind = json!([{"type": "open_app", "app": "Orders", "front": false}]);
        assert_eq!(seen(behind.clone()), behind);
        assert_eq!(seen(json!([wait])), json!([wait]));
    }

    #[test]
    fn an_app_is_opened_by_whatever_names_it() {
        let app = |action: Value| opened(action.as_object().unwrap());
        assert_eq!(app(json!({"type": "open_app", "app": "Mail"})), Some("Mail".into()));
        assert_eq!(app(json!({"type": "open_app", "name": "Chat", "app": "Mail"})), Some("Chat".into()));
        assert_eq!(app(json!({"type": "open", "app": "Mail"})), Some("Mail".into()));
        for other in [
            json!({"type": "open", "app": "Safari", "url": "https://example.com"}),
            json!({"type": "click", "app": "Mail"}),
        ] {
            assert_eq!(app(other), None);
        }
    }
}
