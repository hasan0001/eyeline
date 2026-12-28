//! What the person reads about what the AI does and wants to do.

use crate::memory::is_private;
use crate::system;
use parts::THINKING;
use serde_json::Value;
use std::path::Path;

/// What the AI answers when there is nothing to say.
pub(crate) const NOTHING: &str = "(nothing)";
/// How the connector begins what `act` was to say when it is done.
pub(crate) const TOLD: &str = "They have just been told: ";
/// How the engine begins what helped before with an order like this one. It stands under the order.
pub(crate) const HINT: &str = "\n(This worked before for ";
/// How the eye begins the list of what can be used in the app in front, which it writes under an order.
pub(crate) const CONTROLS: &str = "\n(What act can use now";

/// What it says there instead of an app that keeps passwords.
pub(crate) const VAULT: &str = "that app keeps passwords";

/// The same for an app that they have named and that is not in front. It stands under the other list.
pub(crate) const ELSEWHERE: &str = "\n(And in ";

/// How the eye says that the screen cannot be seen now.
pub(crate) const NO_PICTURE: &str = "\n(There is no picture";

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
        "act" => steps(input),
        _ => "Working".into(),
    }
}

/// The same with the words that this AI has for it, if it gives any. They are for the person to read and say nothing for certain: whatever
/// has to be known is in the words before them.
pub(crate) fn with_summary(doing: String, input: &Value) -> String {
    match summary(text(&input["toolSummary"])) {
        Some(summary) => format!("{doing}\n{summary}"),
        None => doing,
    }
}

/// So many letters have room beside the eye.
const ROOM: usize = 34;

/// Nothing that is typed or that is nobody's business: neither a quotation nor a long number nor an address.
fn summary(words: &str) -> Option<String> {
    let is_plain = |c: char| c.is_alphanumeric() || " -'.,&+/".contains(c);
    if !words.chars().all(is_plain) || is_private(words) {
        return None;
    }
    let mut short = String::new();
    for word in words.split_whitespace() {
        if short.chars().count() + word.chars().count() >= ROOM {
            break;
        }
        short += if short.is_empty() { "" } else { " " };
        short += word;
    }
    let short = ended(&short);
    (!short.is_empty()).then(|| begins_large(short))
}

fn begins_large(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().collect::<String>() + letters.as_str())
}

/// Without a small word at the end, after which something would have to come.
fn ended(words: &str) -> &str {
    let mut words = words.trim_end_matches([' ', '.', ',', '-']);
    while let Some((before, last)) = words.rsplit_once(' ') {
        if !SMALL.contains(&last.to_lowercase().as_str()) {
            break;
        }
        words = before.trim_end();
    }
    words
}

#[rustfmt::skip]
const SMALL: &[&str] = &[
    "the", "a", "an", "of", "for", "in", "on", "at", "by", "from", "with", "into", "as", "its", "their", "this", "these", "those", "my", "your",
];
/// Here a new part of the sentence begins.
#[rustfmt::skip]
const TURNS: &[&str] = &[
    "and", "or", "but", "that", "which", "while", "because", "before", "after", "then", "to", "is", "are", "was", "were", "if", "so", "since",
];

/// What it says when its thoughts tell nothing that could be shown.
const WORKS_IT_OUT: &str = "Working it out";

/// What an AI is thinking about, in a few words, for the person to read beside the eye: "Checking the last row". `thought`: what it has
/// told of its thoughts until now. Only how the title of a thought or its first sentence begins, when that tells what it does, and never a
/// name, a number or a quotation: thoughts are not written for anybody.
pub(crate) fn thought(thought: &str) -> String {
    let title = thought.rsplit("**").nth(1).filter(|_| thought.matches("**").count().is_multiple_of(2));
    let last = thought.trim_end().rsplit("\n\n").next().unwrap_or_default();
    let sentence = Some(last).filter(|last| last.contains(['.', ':']) || thought.ends_with("\n\n"));
    // "Checking". Whatever else comes first could be somebody's name.
    let tells = |words: &&str| {
        let first = words.split_whitespace().next().unwrap_or_default();
        first.chars().count() > 4 && first.ends_with("ing")
    };
    let words = title.or(sentence).filter(tells).and_then(|words| beginning(words.trim()));
    format!("{THINKING}\n{}", words.as_deref().unwrap_or(WORKS_IT_OUT))
}

fn beginning(words: &str) -> Option<String> {
    let mut short: Vec<&str> = Vec::new();
    for word in words.split(' ').take(4) {
        let is_end = word.ends_with([',', '.', ';', ':']);
        let word = word.trim_end_matches([',', '.', ';', ':']);
        let is_plain = word.contains(char::is_alphabetic) && word.chars().all(|c| c.is_alphabetic() || c == '-');
        let is_name = !short.is_empty() && word.starts_with(char::is_uppercase);
        let is_long =
            short.iter().map(|word| word.chars().count() + 1).sum::<usize>() + word.chars().count() > ROOM - 6;
        if !is_plain || is_name || is_long || TURNS.contains(&word) {
            break;
        }
        short.push(word);
        if is_end {
            break;
        }
    }
    let short = short.join(" ");
    let short = ended(&short);
    short.contains(' ').then(|| begins_large(short))
}

/// What `act` is to do, each with the app that stands beside them all, unless it names its own.
pub(crate) fn actions(input: &Value) -> Vec<Value> {
    let mut actions = written(input);
    if input["app"].is_string() {
        for action in actions.iter_mut().filter_map(Value::as_object_mut) {
            action.entry("app").or_insert_with(|| input["app"].clone());
        }
    }
    actions
}

/// The actions as the connector reads them: some write the list in quotes, or one action without a list around it.
fn written(input: &Value) -> Vec<Value> {
    let quoted = input["actions"].as_str().and_then(|text| serde_json::from_str(text).ok());
    match quoted.unwrap_or_else(|| input["actions"].clone()) {
        Value::Array(all) => all,
        one @ Value::Object(_) => vec![one],
        _ if input["type"].is_string() => vec![input.clone()],
        _ => Vec::new(),
    }
}

/// Whether a step goes to a place in the picture of the whole screen, and not in that of one window.
pub(crate) fn goes_to_the_screen(input: &Value) -> bool {
    let is_there = |step: &Value| ["x", "from", "area", "grid"].iter().any(|place| !step[*place].is_null());
    let is_of_screen = |step: &Value| step["window"].is_null() && is_there(step);
    input["window"].is_null() && written(input).iter().any(is_of_screen)
}

/// How many steps the AI does with one call of `act`.
pub(crate) fn count(input: &Value) -> usize {
    input["actions"].as_array().map_or(1, Vec::len)
}

/// How it reads when one click stands for all that comes up in a place, for as long as something does.
const CATCHING: &str = "clicking what comes up";

/// Whether it is to look on for some seconds. That may stand in quotes, or be a mere yes.
fn is_time(watch: &Value) -> bool {
    let seconds = || watch.as_f64().or_else(|| text(watch).trim().parse().ok());
    watch.as_bool().unwrap_or_else(|| seconds().is_some_and(|seconds| seconds > 0.0))
}

fn steps(input: &Value) -> String {
    let actions = actions(input);
    // It ends with a look at what comes of it, wherever that was written.
    let watches =
        is_time(&input["watch"]) || actions.iter().any(|action| action["type"] == "watch" || is_time(&action["watch"]));
    let mut steps: Vec<String> = Vec::new();
    for action in &actions {
        // Some fill in with nothing what they leave out.
        let has_area = !action["area"].is_null() && action["area"] != "";
        let step = match text(&action["type"]) {
            "click" if has_area => CATCHING.into(),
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
        // A click before that, such as the one that starts it, need not be told as well.
        if step == CATCHING && steps.last().is_some_and(|last| last == "clicking") {
            steps.pop();
        }
        if steps.last() != Some(&step) {
            steps.push(step);
        }
    }
    if watches {
        steps.push("watching the screen".into());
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

/// The person's own words, without all that Eyeline has written under them.
pub(crate) fn theirs(message: &str) -> &str {
    message.split_once("\n(").map_or(message, |(words, _)| words)
}

/// Whether an act is to carry out what was left of the one before, in each way in which the connector takes that.
pub(crate) fn wants_rest(input: &Value) -> bool {
    let is_yes = input["rest"] == true || text(&input["rest"]).trim().eq_ignore_ascii_case("true");
    is_yes || written(input).iter().any(is_rest)
}

/// And nothing else before that.
pub(crate) fn wants_only_rest(input: &Value) -> bool {
    wants_rest(input) && !input["script"].is_string() && written(input).iter().all(is_rest)
}

/// Some write it as a step.
fn is_rest(step: &Value) -> bool {
    step["type"] == "rest" || (step["rest"] == true && !step["type"].is_string())
}

/// What `act` was to say when it is done. Small models write it into one of the actions, and the connector takes it from there.
pub(crate) fn done(input: &Value) -> Option<String> {
    let actions = written(input);
    let all = std::iter::once(&input["done"]).chain(actions.iter().rev().map(|action| &action["done"]));
    all.filter_map(Value::as_str).find(|words| !words.is_empty()).map(String::from)
}

/// What the person has been told, by a part of an answer of the connector that says nothing else first. It is just what the AI
/// wanted to say, one of `closings`, whatever words of the screen stand in there.
pub(crate) fn told(part: &str, closings: &[String]) -> Option<String> {
    let mut rest = serde_json::Deserializer::from_str(part.strip_prefix(TOLD)?).into_iter::<String>();
    let in_one_line = |words: &str| words.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = in_one_line(&rest.next()?.ok()?);
    (!words.is_empty() && closings.iter().any(|done| words == in_one_line(done))).then_some(words)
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
        // One click for all that comes up there, and an act that ends with a look at what comes of it.
        let area = json!({"type": "click", "area": [0, 0, 400, 300], "times": 30, "within": 20});
        assert_eq!(act(json!([{"type": "click", "name": "Start"}, area])), "Clicking what comes up");
        let watched = |actions: Value| eyeline("act", &json!({"actions": actions, "watch": 5}));
        assert_eq!(watched(json!([{"type": "click"}, {"type": "wait"}])), "Clicking, watching the screen");
        assert_eq!(watched(json!([{"type": "wait", "ms": 100}])), "Watching the screen");
        // Some fill in all that they leave out.
        for none in [json!(null), json!(0)] {
            let input = json!({"actions": [{"type": "click", "area": null}], "watch": none});
            assert_eq!(eyeline("act", &input), "Clicking");
        }
        // The connector takes both in other forms as well.
        for time in [json!("5"), json!(true)] {
            let (beside, within) =
                (json!({"actions": [{"type": "click"}], "watch": time}), json!({"type": "click", "watch": time}));
            assert_eq!(eyeline("act", &beside), "Clicking, watching the screen", "{beside}");
            assert_eq!(act(json!([within])), "Clicking, watching the screen", "{within}");
        }
        for none in [json!("0"), json!(false), json!("")] {
            let input = json!({"actions": [{"type": "click", "area": ""}], "watch": none});
            assert_eq!(eyeline("act", &input), "Clicking", "{input}");
        }
        let looks_on = json!({"type": "watch", "seconds": 5});
        assert_eq!(act(json!([{"type": "click"}, looks_on])), "Clicking, watching the screen");
        assert_eq!(act(json!([looks_on])), "Watching the screen");
        for area in [json!({"x": 1, "y": 2, "w": 3, "h": 4}), json!("1, 2, 3, 4")] {
            assert_eq!(act(json!([{"type": "click", "area": area}])), "Clicking what comes up", "{area}");
        }
        // Or else a step that clicks would pass for a mere look.
        let click = json!({"type": "click", "app": "Mail", "watch": 5});
        for input in [click.clone(), json!({"actions": click}), json!({"actions": json!([click]).to_string()})] {
            assert_eq!(eyeline("act", &input), "Clicking, watching the screen", "{input}");
        }
        assert_eq!(eyeline("something new", &json!(null)), "Working");
        assert_eq!((count(&json!({"actions": [1, 2, 3]})), count(&json!(null))), (3, 1));
    }

    #[test]
    fn tells_in_a_few_words_what_it_is_thinking_about() {
        let about = |words: &str| parts::shown(&thought(words)).to_owned();
        for (words, short) in [
            ("Parsing the puzzle grid yields initial placements. Row two needs", "Parsing the puzzle grid"),
            ("First.\n\nEvaluating column five constraints then isolates six.\n\n", "Evaluating column five"),
            ("Cross-referencing row three and column five then confirms it.", "Cross-referencing row three"),
            ("**Checking the board**\n\nI see that", "Checking the board"),
            ("**One thing**\n\nIt is so.\n\n**Comparing the two lists**", "Comparing the two lists"),
            // It has only begun with that, or it tells nothing of what it does.
            ("Parsing the puz", WORKS_IT_OUT),
            ("**Checking the bo", WORKS_IT_OUT),
            ("Row constraints isolate 5 at coordinates one and two.", WORKS_IT_OUT),
            ("", WORKS_IT_OUT),
            // Neither names nor numbers nor what somebody has written.
            ("Writing to Kim Miller about the money.", WORKS_IT_OUT),
            ("Typing 4000 into the field.", WORKS_IT_OUT),
            ("**Reading the mail from Kim**", "Reading the mail"),
            ("**Miller owes money**", WORKS_IT_OUT),
            ("**Checking the grid - row five**", "Checking the grid"),
            ("Typing \"I am ill\" into the field.", WORKS_IT_OUT),
        ] {
            assert_eq!(about(words), short, "{words}");
        }
        assert_eq!(parts::known(&thought("Checking the last row.")), "Thinking");
    }

    #[test]
    fn an_act_is_shown_in_the_words_of_the_ai() {
        let act = |summary: &str| {
            let input = json!({"actions": [{"type": "type", "text": "4"}], "toolSummary": summary});
            with_summary(eyeline("act", &input), &input)
        };
        assert_eq!(act("Fill all 43 Sudoku cells"), "Typing\nFill all 43 Sudoku cells");
        assert_eq!(
            act("open the settings of the program with the long name"),
            "Typing\nOpen the settings of the program"
        );
        for none in ["", "Type \"I am ill\"", "Call 555 010 0123", "Write to ann@example.com", "A\nB"] {
            assert_eq!(act(none), "Typing", "{none}");
        }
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
