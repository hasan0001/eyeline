//! What small models write to `act`, put into the form that it takes. Nothing is guessed here: each of these can mean one
//! thing only. Most were seen in practice, and each cost a step of the AI, which reads all of the conversation again.

use super::rest::REST;
use crate::input::Modifier;
use serde_json::{Map, Value, json};

/// These belong beside the actions, and so not to a single one that was written without the list.
const BESIDE: [&str; 8] = ["app", "window", "done", "watch", "task", "script", "actions", REST];
/// What each of them wants comes with every answer of `act`, or for the last one with the answer of one that looks on.
const LOOKS: [&str; 4] = ["look", "read", "screenshot", WATCH];
const WATCH: &str = "watch";
/// In pixels. No cell in which one could type is less wide or high.
const THIN: f64 = 10.0;
/// For so many seconds they look on if they do not say how long, as with the tool of that name.
const WATCHES: f64 = 5.0;
const NUMBERS: [&str; 12] =
    ["element", "window", "x", "y", "count", "dx", "dy", "ms", "seconds", "within", WATCH, "times"];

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
    let is_script = args.contains_key("script") && !args.contains_key("actions");
    if is_script && args.get("type").is_some_and(|kind| kind != "open_app") {
        // {"type": "script", "script": ...}: what it is, it says itself.
        args.remove("type");
    }
    if args.get("type").is_some_and(Value::is_string) && !args.contains_key("actions") {
        let (beside, action): (Map<_, _>, Map<_, _>) =
            args.into_iter().partition(|(name, _)| BESIDE.contains(&name.as_str()));
        args = beside;
        args.insert("actions".into(), json!([action]));
    }
    if args.contains_key("app") && args.keys().all(|name| ["app", "done", "task"].contains(&name.as_str())) {
        args.insert("actions".into(), json!([{"type": "open_app"}]));
    }
    let (mut done, mut watch) = (None, args.remove(WATCH));
    if let Some(actions) = args.get_mut("actions").and_then(Value::as_array_mut) {
        // What was left stands beside the actions, and is no step of its own.
        let all = actions.len();
        actions.retain(|action| action["type"] != REST && (action[REST] != true || action["type"].is_string()));
        if actions.len() < all {
            args.insert(REST.into(), true.into());
        }
    }
    if args.contains_key(REST) {
        args.retain(|name, value| name != "actions" || value.as_array().is_none_or(|all| !all.is_empty()));
    }
    if let Some(actions) = args.get_mut("actions").and_then(Value::as_array_mut) {
        for action in actions.iter_mut().filter_map(Value::as_object_mut) {
            done = action.remove("done").filter(|says| !is_blank(says)).or(done);
            action.retain(|name, value| name == "text" || !is_blank(value));
            numbered(action);
            if action.get("type").is_none_or(|kind| kind != WATCH) {
                watch = action.remove(WATCH).or(watch);
            }
            if let Some(area) = action.get_mut("area")
                && let Some(meant) = area_of(area)
            {
                *area = meant;
            }
        }
    }
    // Any time is long enough for yes, and none for no.
    let watch = watch.map(|watch| watch.as_bool().map_or(watch, |on| if on { WATCHES.into() } else { 0.into() }));
    if let Some(watch) = watch.filter(|watch| watch.as_f64() != Some(0.0)) {
        let is_short = watch.as_f64().is_some_and(|seconds| seconds > 0.0 && seconds < 1.0);
        args.insert(WATCH.into(), if is_short { 1.into() } else { watch });
        // No step at all, only to look on.
        args.retain(|name, value| name != "actions" || value.as_array().is_none_or(|all| !all.is_empty()));
    }
    if let Some(done) = done {
        args.entry("done").or_insert(done);
    }
    script_in_list(&mut args);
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

/// A script that was written as one of the actions, such as {"type": "script", "script": ...}. The others stand before or behind it, so there
/// is no doubt which comes first.
fn script_in_list(args: &mut Map<String, Value>) {
    let Some(actions) = args.get("actions").and_then(Value::as_array).filter(|_| !args.contains_key("script")) else {
        return;
    };
    let scripts: Vec<_> = actions.iter().map(script_of).collect();
    let (Some(at), 1) = (scripts.iter().position(Option::is_some), scripts.iter().flatten().count()) else { return };
    let (code, one, mut others) = (scripts[at].unwrap_or_default().to_owned(), actions[at].clone(), actions.clone());
    others.remove(at);
    // Behind a script that gives something back nothing would be done any more. A wait is nothing that anybody would miss.
    let mut behind = others.split_off(at);
    behind.retain(|action| action["type"] != "wait");
    if !behind.is_empty() {
        return;
    }
    for beside in ["app", "window"] {
        // What it names counts for its steps, and what stood beside the list still for the others.
        let Some(own) = one.get(beside) else { continue };
        if let Some(before) = args.insert(beside.into(), own.clone()) {
            for other in others.iter_mut().filter_map(Value::as_object_mut) {
                other.entry(beside).or_insert_with(|| before.clone());
            }
        }
    }
    if one["type"] == "open_app" {
        others.push(json!({"type": "open_app"}));
    }
    let first: String = others.iter().map(|action| format!("act({action}); ")).collect();
    args.remove("actions");
    args.insert("script".into(), (first + &code).into());
}

/// The code of an action that is nothing but a script, whatever else it calls itself.
fn script_of(action: &Value) -> Option<&str> {
    let is_one = action["type"] == "script";
    let has_place = ["x", "y", "name", "element", "area", "grid", "from", "text", "key", "url", "path"]
        .iter()
        .any(|what| !action[*what].is_null());
    let code = || ["script", "code", "text"].iter().find_map(|name| action[*name].as_str());
    if is_one { code() } else { action["script"].as_str().filter(|_| !has_place) }
}

/// The steps, with one for each cell in place of one that fills many cells of a board, a table or a form.
pub fn in_cells(steps: Vec<Value>) -> Result<Vec<Value>, String> {
    let mut all = Vec::new();
    for mut step in steps {
        plain(&mut step);
        if step["grid"].is_null() && step["rows"].is_null() {
            all.push(step);
        } else {
            all.extend(cells(&step)?);
        }
    }
    Ok(all)
}

/// "cmd+l" as the key, with what is held in front of it, and a whole number to type or to press that stands without quotes. Of 3.50
/// only 3.5 is left by now, and nobody knows whether that counts.
fn plain(step: &mut Value) {
    let Some(step) = step.as_object_mut() else { return };
    for name in ["text", "key"] {
        if let Some(number) = step.get(name).filter(|value| value.is_i64() || value.is_u64()) {
            step.insert(name.into(), number.to_string().into());
        }
    }
    let parts = |text: &str| text.split('+').map(|part| part.trim().to_owned()).collect::<Vec<_>>();
    let Some(mut held) = step.get("key").and_then(Value::as_str).map(parts) else { return };
    let Some(key) = held.pop().filter(|key| !key.is_empty() && !held.is_empty()) else { return };
    let own = match step.get("modifiers") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(own)) => parts(own).into_iter().filter(|name| !name.is_empty()).collect(),
        Some(Value::Array(own)) => own.iter().map(|name| name.as_str().unwrap_or_default().to_owned()).collect(),
        Some(_) => return,
    };
    let (mut all, mut known) = (Vec::new(), Vec::new());
    for name in own.into_iter().chain(held) {
        // One that nobody knows, and what was meant is not clear.
        let Ok(modifier) = Modifier::try_from(name.clone()) else { return };
        if !known.contains(&modifier) {
            known.push(modifier);
            all.push(name);
        }
    }
    step.extend([("modifiers".to_string(), json!(all)), ("key".to_string(), key.into())]);
}

/// `grid: [left, top, right, bottom]` in the picture and `rows`, in which each cell has a letter, or each its text in a list. A
/// point leaves it as it is.
fn cells(step: &Value) -> Result<Vec<Value>, String> {
    let sides: Option<Vec<f64>> =
        step["grid"].as_array().and_then(|all| all.iter().map(|side| number_of(side)?.as_f64()).collect());
    let Some(&[left, top, right, bottom]) = sides.as_deref().filter(|all| all.len() == 4) else {
        return Err("grid must be [left, top, right, bottom], the outer edges of all cells in the picture.".into());
    };
    if left >= right || top >= bottom {
        return Err(
            "grid must be [left, top, right, bottom], so right is more than left and bottom more than top.".into()
        );
    }
    let given: Vec<Value> = match &step["rows"] {
        Value::Array(rows) => rows.clone(),
        // The lines of a script can all be set in.
        Value::String(text) => serde_json::from_str(text).unwrap_or_else(|_| even(text)),
        _ => Vec::new(),
    };
    // As one draws a table, with a line at both ends too.
    let drawn = |row: &Value| Some(row.as_str()?.trim().strip_prefix('|')?.strip_suffix('|')?.into());
    let given = given.iter().map(drawn).collect::<Option<Vec<Value>>>().unwrap_or(given);
    let rows: Option<Vec<Vec<Option<String>>>> = given.iter().map(row).collect();
    let rows = rows.filter(|rows| rows.first().is_some_and(|first| !first.is_empty())).ok_or(
        "rows must be a list with one text for each row of the grid: a letter for each cell, or texts with | between, and a \
         point, no blank, for a cell that stays as it is.",
    )?;
    let across = rows[0].len();
    // Else all that comes after the missing one would stand in the wrong cell.
    if let Some(at) = rows.iter().position(|row| row.len() != across) {
        let (nth, has) = (at + 1, rows[at].len());
        return Err(format!(
            "every row needs as many cells as the grid is wide, and row {nth} has {has}, the first one {across}. Nothing was \
             done. A cell that stays as it is gets a point."
        ));
    }
    // A whole board in one text or one list would go into a single row or column.
    let (wide, high) = ((right - left) / across as f64, (bottom - top) / rows.len() as f64);
    if (across == 1 || rows.len() == 1) && wide.min(high) < THIN {
        return Err(format!(
            "these rows would make cells of {wide:.0} x {high:.0} pixels: give one text for each row of the grid."
        ));
    }
    let middle = |from: f64, to: f64, nth: usize, of: usize| {
        let at = from + (to - from) * (nth as f64 + 0.5) / of as f64;
        (10.0 * at).round() / 10.0
    };
    let mut one = step.as_object().cloned().unwrap_or_default();
    one.retain(|name, _| !["grid", "rows", "x", "y", "text", "name", "element"].contains(&name.as_str()));
    let mut all = Vec::new();
    for (down, row) in rows.iter().enumerate() {
        for (right_of, cell) in row.iter().enumerate() {
            let Some(cell) = cell else { continue };
            let mut one = one.clone();
            one.insert("x".into(), middle(left, right, right_of, across).into());
            one.insert("y".into(), middle(top, bottom, down, rows.len()).into());
            if step["type"] == "type" {
                one.insert("text".into(), cell.as_str().into());
            }
            all.push(one.into());
        }
    }
    if all.is_empty() { Err("rows leaves every cell as it is, so nothing was done.".into()) } else { Ok(all) }
}

/// The lines of a text, without the blanks that all of them begin with, and without the ends of a text that was set over several
/// lines. Other blanks stay, so that nobody takes them for nothing.
fn even(text: &str) -> Vec<Value> {
    let mut lines: Vec<&str> = text.lines().collect();
    let blanks = |line: &str| line.len() - line.trim_start().len();
    let set_in = lines.iter().filter(|line| !line.trim().is_empty()).map(|line| blanks(line)).min().unwrap_or_default();
    if lines.first().is_some_and(|line| line.is_empty()) {
        lines.remove(0);
    }
    lines.pop_if(|line| line.trim().is_empty() && line.len() <= set_in);
    lines.iter().map(|line| line.get(set_in..).unwrap_or(line).into()).collect()
}

/// What goes into the cells of one row, with none for those that stay as they are. Nothing if it can be meant in two ways, since
/// the texts would then stand in the wrong cells.
fn row(given: &Value) -> Option<Vec<Option<String>>> {
    let cell = |text: String| Some(text).filter(|text| !text.is_empty() && text != ".");
    match given {
        // Longer ones have a line between them, as the words of a window have.
        Value::String(texts) if texts.contains('|') => {
            // Between the lines of a board stand three cells and not one: "53.|.7.|...".
            let is_one = |text: &str| {
                let is_point = |part: &str| part.chars().all(|letter| letter == '.');
                text.len() < 2 || !text.split_whitespace().any(is_point)
            };
            let texts: Vec<&str> = texts.split('|').map(str::trim).collect();
            texts.iter().all(|text| is_one(text)).then(|| texts.iter().map(|text| cell((*text).into())).collect())
        }
        Value::String(letters) => {
            // Some put a space between them, which is no cell. At an end it stands for one.
            let apart = letters.split_whitespace().collect::<Vec<_>>();
            let is_apart = apart.len() > 1 && 2 * apart.len() - 1 == letters.chars().count();
            let is_whole = apart.len() == 1 && apart[0].len() == letters.len();
            (is_apart || is_whole).then(|| {
                letters.chars().filter(|letter| !letter.is_whitespace()).map(|letter| cell(letter.into())).collect()
            })
        }
        Value::Array(all) => all
            .iter()
            .map(|one| match one {
                Value::Null => Some(None),
                Value::String(text) => Some(cell(text.clone())),
                Value::Number(number) => Some(cell(number.to_string())),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

/// Steps that only want to see what is there.
pub fn is_look(action: &Value) -> bool {
    action["type"].as_str().is_some_and(|kind| LOOKS.contains(&kind))
}

/// For how many seconds this step looks on, if that is what it is for. It may say so beside itself.
pub fn looks_on(action: &Value, beside: Option<f64>) -> Option<f64> {
    let given = |name: &str| action[name].as_f64();
    let time = || given("seconds").or_else(|| given(WATCH)).or_else(|| Some(given("ms")? / 1000.0));
    (action["type"] == WATCH).then(|| time().or(beside).unwrap_or(WATCHES).max(1.0))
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
        if let Some(value) = all.get_mut(name)
            && let Some(number) = number_of(value)
        {
            *value = number;
        }
    }
}

/// This number, also if it stands in quotes.
fn number_of(value: &Value) -> Option<Value> {
    let read = || serde_json::from_str(value.as_str()?.trim()).ok();
    Some(value.clone()).filter(Value::is_number).or_else(read).filter(Value::is_number)
}

/// A part of a picture as `[x, y, w, h]`, whether its four numbers have names or stand in one text.
fn area_of(given: &Value) -> Option<Value> {
    let four = |all: Vec<Option<Value>>| all.into_iter().collect::<Option<Vec<_>>>().filter(|all| all.len() == 4);
    let all = match given {
        Value::Array(all) => four(all.iter().map(number_of).collect()),
        Value::Object(named) => {
            let sides = [["x", "left"], ["y", "top"], ["w", "width"], ["h", "height"]];
            four(sides.iter().map(|names| names.iter().find_map(|name| number_of(named.get(*name)?))).collect())
        }
        Value::String(text) => match serde_json::from_str::<Value>(text) {
            Ok(inner) if inner.is_array() || inner.is_object() => return area_of(&inner),
            _ => {
                let parts = text.split([',', ';', ' ']).filter(|part| !part.is_empty());
                four(parts.map(|part| number_of(&part.into())).collect())
            }
        },
        _ => None,
    };
    all.map(Value::Array)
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

    /// {"type": "script"} was refused with "unknown variant", and one that called itself a click with "click needs x and y". Both had
    /// taken the AI twenty seconds to write.
    #[test]
    fn a_script_in_the_list_is_the_script() {
        let (code, open) = ("print(1)", json!({"type": "open_app", "app": "Chat"}));
        let click = json!({"type": "click", "name": "Start"});
        for one in [
            json!({"type": "script", "script": code, "app": "Orders"}),
            json!({"type": "click", "script": code, "app": "Orders", "window": null}),
            json!({"type": "script", "code": code, "app": "Orders"}),
        ] {
            is(json!({"actions": [one]}), json!({"app": "Orders", "script": code}));
            is(json!({"actions": [one, {"type": "wait", "ms": 9}]}), json!({"app": "Orders", "script": code}));
            is(json!({"actions": [click, one], "app": "Mail"}), {
                let click = json!({"type": "click", "name": "Start", "app": "Mail"});
                json!({"app": "Orders", "script": format!("act({click}); print(1)")})
            });
            is(one.clone(), json!({"app": "Orders", "script": code}));
        }
        is(
            json!({"watch": 3, "actions": [open, {"type": "script", "script": code, "done": "Done."}]}),
            json!({"watch": 3, "done": "Done.", "script": format!("act({open}); print(1)")}),
        );
        // Opening the app is a step of its own, which was lost without a word.
        let opens = json!({"type": "open_app", "app": "Orders", "script": code});
        for given in [opens.clone(), json!({"actions": [opens]})] {
            is(given, json!({"app": "Orders", "script": "act({\"type\":\"open_app\"}); print(1)"}));
        }
        // Here nobody knows what comes first, or what is meant.
        for unclear in [
            json!({"actions": [{"type": "script", "script": code}, click]}),
            json!({"actions": [{"type": "script", "script": code}, {"type": "script", "script": code}]}),
            json!({"actions": [{"type": "click", "x": 1, "y": 2, "script": code}]}),
            json!({"actions": [{"type": "script"}]}),
        ] {
            is(unclear.clone(), unclear);
        }
    }

    #[test]
    fn a_key_may_have_in_front_of_it_what_is_held_and_a_number_needs_no_quotes() {
        let one = |step: Value| in_cells(vec![step]).unwrap().remove(0);
        let key = |key: &str, held: Value| json!({"type": "key", "key": key, "modifiers": held});
        assert_eq!(one(json!({"type": "key", "key": "cmd+l"})), key("l", json!(["cmd"])));
        assert_eq!(one(json!({"type": "key", "key": "Ctrl + Shift + Tab"})), key("Tab", json!(["Ctrl", "Shift"])));
        assert_eq!(one(key("alt+a", json!(["shift"]))), key("a", json!(["shift", "alt"])));
        // Without "shift" that takes back something instead of doing it again.
        assert_eq!(one(key("cmd+z", json!("shift"))), key("z", json!(["shift", "cmd"])));
        assert_eq!(one(key("cmd+l", json!(["command"]))), key("l", json!(["command"])), "the same one twice");
        assert_eq!(one(key("cmd+l", json!(""))), key("l", json!(["cmd"])));
        for as_it_is in ["+", "cmd++", "a+b", "enter"] {
            let step = json!({"type": "key", "key": as_it_is});
            assert_eq!(one(step.clone()), step);
        }
        for unclear in [key("cmd+z", json!(["shfit"])), key("cmd+z", json!(1)), key("cmd+z", json!([1]))] {
            assert_eq!(one(unclear.clone()), unclear);
        }
        assert_eq!(one(json!({"type": "key", "key": 5})), json!({"type": "key", "key": "5"}));
        assert_eq!(
            one(json!({"type": "type", "x": 1, "y": 2, "text": 47})),
            json!({"type": "type", "x": 1, "y": 2, "text": "47"})
        );
        // 3.50, and a number that is too long to be kept as it was written.
        for lost in [json!(3.50), json!(1.0), serde_json::from_str("12345678901234567890123").unwrap()] {
            let step = json!({"type": "type", "x": 1, "y": 2, "text": lost});
            assert_eq!(one(step.clone()), step);
        }
        let typed = json!({"type": "type", "text": "cmd+l"});
        assert_eq!(one(typed.clone()), typed);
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
    fn numbers_and_places_are_taken_in_every_form_that_says_the_same() {
        let given = json!({"actions": [{"type": "click", "name": "Skip", "within": "10", "times": " 3 "}]});
        is(given, json!({"actions": [{"type": "click", "name": "Skip", "within": 10, "times": 3}]}));
        let click = |area: Value| json!({"actions": [{"type": "click", "area": area}]});
        for area in [
            json!([10, 20.5, 30, 40]),
            json!(["10", "20.5", "30", "40"]),
            json!({"x": 10, "y": 20.5, "w": 30, "h": 40}),
            json!({"x": "10", "y": 20.5, "width": 30, "height": 40}),
            json!("10, 20.5, 30, 40"),
            json!("10 20.5 30 40"),
            json!("[10, 20.5, 30, 40]"),
            json!(r#"{"x": 10, "y": 20.5, "w": 30, "h": 40}"#),
        ] {
            is(click(area), click(json!([10, 20.5, 30, 40])));
        }
        // The engine says what is wrong with these.
        for area in [json!([1, 2, 3]), json!({"x": 1, "y": 2}), json!("the board"), json!(5), json!("1, 2, 3, 4, 5")] {
            is(click(area.clone()), click(area));
        }
    }

    #[test]
    fn one_step_for_many_cells_is_one_for_each_that_is_filled_at_its_middle() {
        let of_grid = |rows: Value| {
            let step = json!({"type": "type", "grid": [10, "20", 40, 40], "rows": rows, "window": 7, "app": "Orders"});
            in_cells(vec![json!({"type": "wait"}), step])
        };
        let cell = |x: f64, y: f64, text: &str| json!({"type": "type", "x": x, "y": y, "text": text, "window": 7, "app": "Orders"});
        let filled = [json!({"type": "wait"}), cell(35.0, 25.0, "6"), cell(15.0, 35.0, "3")];
        for rows in [
            json!(["..6", "3.."]),
            json!([". . 6", "3 . ."]),
            json!([[null, ".", 6], ["3", "", null]]),
            json!("..6\n3.."),
            json!("[\"..6\", \"3..\"]"),
            json!([" | . | 6", "3 | | ."]),
            json!(["| | . | 6 |", "| 3 | | . |"]),
            json!("\n    ..6\n    3..\n"),
        ] {
            assert_eq!(of_grid(rows.clone()).unwrap(), filled, "{rows}");
        }
        for (rows, why) in [
            (json!(["..6", "3."]), "row 2 has 2, the first one 3"),
            (json!(["..", ".."]), "leaves every cell as it is"),
            (json!([]), "must be a list"),
            (json!(["one two"]), "must be a list"),
            (json!(null), "must be a list"),
            (json!(["  6", " 3 ", "1  "]), "no blank"),
            (json!(["1  ", "3  "]), "no blank"),
            (json!("  6\n3  "), "no blank"),
            (json!("123\n   \n456"), "no blank"),
            (json!("123\n456\n   "), "no blank"),
            (json!("1  \n3  "), "no blank"),
            (json!(["53.|.7.|...", "6..|195|..."]), "no blank"),
            (json!(["5 3 . | . 7 .", "6 . . | 1 9 5"]), "no blank"),
            (json!(["53..7....6..195..."]), "cells of 2 x 20 pixels"),
            (json!(["5", "3", ".", ".", "7", "."]), "cells of 30 x 3 pixels"),
        ] {
            assert!(of_grid(rows.clone()).unwrap_err().contains(why), "{rows}");
        }
        for grid in [json!([1, 2, 3]), json!([10, 20, 5, 40]), json!("the board"), json!(null)] {
            let step = json!({"type": "type", "grid": grid, "rows": ["1"]});
            assert!(in_cells(vec![step]).unwrap_err().contains("[left, top, right, bottom]"), "{grid}");
        }
        // A third of a pixel is nothing that anybody could hit.
        let click = json!({"type": "click", "grid": [0, 0, 100, 10], "rows": ["..x"]});
        assert_eq!(in_cells(vec![click]).unwrap(), [json!({"type": "click", "x": 83.3, "y": 5.0})]);
    }

    #[test]
    fn what_was_left_is_asked_for_beside_the_actions_wherever_that_was_written() {
        let click = json!({"type": "click", "name": "Seven"});
        is(json!({"actions": [{"rest": true}]}), json!({"rest": true}));
        is(json!({"actions": [click, {"type": "rest"}]}), json!({"actions": [click], "rest": true}));
        is(json!({"type": "click", "name": "Seven", "rest": true}), json!({"actions": [click], "rest": true}));
        is(json!({"actions": [], "rest": true}), json!({"rest": true}));
        is(json!({"actions": [click], "rest": null}), json!({"actions": [click]}));
    }

    #[test]
    fn to_look_on_stands_beside_the_actions_wherever_it_was_written() {
        let (key, watched) = (
            json!({"type": "key", "key": "a"}),
            |time: Value| json!({"actions": [{"type": "key", "key": "a"}], "watch": time}),
        );
        is(json!({"type": "key", "key": "a", "watch": 3}), watched(json!(3)));
        is(json!({"actions": [{"type": "key", "key": "a", "watch": "3"}]}), watched(json!(3)));
        is(json!({"actions": [key], "watch": true}), watched(json!(5.0)));
        is(json!({"actions": [key], "watch": 0.2}), watched(json!(1)));
        for none in [json!(0), json!("0"), json!(false), json!(null)] {
            is(json!({"actions": [key], "watch": none}), json!({"actions": [key]}));
        }
        is(json!({"app": "Mail", "watch": 3}), json!({"app": "Mail", "watch": 3}));
        is(json!({"actions": [], "watch": 3}), json!({"watch": 3}));
        is(json!({"actions": []}), json!({"actions": []}));
        let time = |action: Value| (is_look(&action), looks_on(&action, None));
        for (more, seconds) in [("seconds", 3.0), ("watch", 3.0), ("ms", 3000.0)] {
            assert_eq!(time(json!({"type": "watch", more: seconds})), (true, Some(3.0)));
        }
        is(
            json!({"actions": [{"type": "watch", "seconds": "12"}]}),
            json!({"actions": [{"type": "watch", "seconds": 12}]}),
        );
        assert_eq!(time(json!({"type": "watch"})), (true, Some(5.0)));
        assert_eq!(looks_on(&json!({"type": "watch"}), Some(3.0)), Some(3.0));
        assert_eq!(time(json!({"type": "look", "seconds": 3})), (true, None));
        assert_eq!(time(json!({"type": "wait", "ms": 3000})), (false, None));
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
