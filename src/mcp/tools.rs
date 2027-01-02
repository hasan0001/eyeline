//! What an AI can ask for: `look`, `elements`, `wait_for_change` and `watch` to see, `act` to use apps, `tell_me_when`
//! where an AI can wait in the background, and `open_bar` where Eyeline's bar is installed. `act` works only while the owner
//! allows it in Eyeline's window, which no tool can do for them. `list` holds what an AI reads about them.

use super::engine::{ANSWER_LIMIT, Engine, Fault, Frame, Order, Picture, Window};
use super::meant;
use super::rest::{self, REST, Rest};
use super::script::{self, No};
use super::words;
use crate::bar;
use crate::hub::{HISTORY, lock};
use crate::input::{MAX_ACTIONS, STOPPED};
use crate::quiet::elements::ABSENT;
use crate::quiet::menu::key_name;
use crate::token::random_token;
use data_encoding::BASE64;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Codex gives up on a tool after 60 seconds.
const CALL_LIMIT: Duration = Duration::from_secs(55);
/// The size of the pictures of `look` and `wait_for_change`.
const FULL: &str = "preset=claude";
/// The same for a single window. An AI pays for each square of 28 pixels that a picture has a part in, and 1280 x 800 has
/// a strip at two of its sides that costs as much as a whole row and shows nearly nothing. A smaller window stays as it is.
const WINDOW: &str = "preset=claude&max_w=1260&max_h=784";
/// For a frame that is wanted for its number and its change, not for its picture.
const GLANCE: &str = "max_w=64&max_h=64&q=1";
/// The same while something is being done, so often that a pause between two frames means that nothing changes.
const OFTEN: &str = "max_w=64&max_h=64&q=1&fps=20";
/// What the eye goes by when it says that something is done, before the AI has seen it. The words follow, as JSON.
const TOLD: &str = "They have just been told: ";
/// Longer words than this are not said at once.
const TOLD_MOST: usize = 200;
const PRINTED: &str = "Printed by the script: ";
/// With one of these words they are told something that nobody can take back or that they rely on. That has to be seen gone from
/// where it was before it is said, so that nobody hears of a folder that is still there that it is deleted.
#[rustfmt::skip]
const CLAIMS: &[&str] = &[
    "deleted", "removed", "trashed", "trash", "bin", "binned", "erased", "emptied", "cleared", "discarded", "wiped", "gone",
    "uninstalled", "sent", "resent", "posted", "published", "submitted", "shared", "replied", "emailed", "mailed", "messaged", "texted",
    "invited", "forwarded", "tweeted", "uploaded", "delivered", "bought", "purchased", "ordered", "order", "paid", "booked", "reserved",
    "subscribed", "unsubscribed", "cancelled", "canceled", "transferred", "donated", "refunded", "saved", "confirmed",
    "approved", "accepted", "merged", "deployed", "overwritten",
];
/// With a view: the picture is not for the AI, so it does not know what that shows.
const UNSEEN: &str = "&unseen=1";
/// For `watch`. Twelve pictures of this size stay under the 10,000 tokens at which Claude Code warns.
const SMALL: &str = "max_w=896&max_h=560&q=70&fps=4";
const SMALL_GAP: Duration = Duration::from_millis(250);
/// Two squares of the engine's 32x18 grid. A blinking cursor changes one.
const NOTICEABLE: f64 = 0.002;
/// Less than one square. The first frame of a new capture has a new number even when nothing changed.
const ANYTHING: f64 = 0.001;

/// The first and the longest pause between two looks of `tell_me_when`. The longer it takes, the less often it looks.
const LOOKS: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(10));
/// It spends at most this part of its time on looking.
const EASY: u32 = 20;
/// What has not changed for this long, or for a sixth of the whole time, is taken for finished.
const RESTS: Duration = Duration::from_secs(6);
/// Words that have not come after this long may never come. From then on the AI is told if the window has not changed for as
/// long again, or for a third of the whole time. Until a watch ends, the eye cannot begin its conversation anew, and every step
/// of the AI costs more than the one before.
const GUESSED: Duration = Duration::from_secs(60);
const AGAIN: &str = "Look yourself how far it is, and call this again to go on waiting.";
/// A file that an app still has open is taken for finished only after this long, because something else may have opened it.
const WRITES: Duration = Duration::from_secs(120);

/// How long the screen may take to answer an action, and then at most to finish changing.
const REACTS: Duration = Duration::from_millis(1000);
const SETTLES: Duration = Duration::from_millis(250);
/// What is opened may take so long to show, and all waits of one request together no longer than the engine allows.
const OPENS: u64 = 2500;
/// What can be filled in on a page that has just opened is told with its picture: so many things at most, and only if the
/// app names them by then.
const FILLS: usize = 40;
const NAMES: Duration = Duration::from_millis(1500);
/// The person hears that it is done when the whole answer is there. So long they wait at most for words that only the AI needs,
/// as long as the eye waits for a list before it passes an order on.
const SOON: Duration = Duration::from_millis(450);
/// So much of a name is told in a list that nobody asked for, as the engine does it. The row of a mail or of the news is called
/// by all that stands in it.
const NAME: usize = 60;
const WAITS: u64 = 10_000;
/// For so many seconds the engine looks on at most, and so long all that one request names may take to come.
const WATCHES: f64 = 20.0;
const COMES: f64 = 20.0;
/// So long an area is pressed in if the AI does not say how long.
const CATCHES: f64 = 10.0;
/// So much of a call is kept from looking on: for the first picture, for steps that wait until the user's hands are still, and
/// for what is told afterwards.
const SPARE: Duration = Duration::from_secs(8);
/// What has not changed for this long after it did has finished. A button shows at once that it was pressed, and what
/// comes of it a moment later.
const CALM: Duration = Duration::from_millis(100);
/// Between two looks of a script at the words in a window.
const BLINK: Duration = Duration::from_millis(40);

/// What the engine says when nothing says in which app to look for a control, and when another app lies over the one that is
/// meant.
const NOWHERE: &str = "not chosen an app yet";
const COVERED: &str = "at that point";
/// When the AI has put a look between its actions.
const LOOKS_BETWEEN: &str = "What comes after the look was left out, because nobody can look between the actions: do now what \
                             still fits.";
const OTHER_SIZE: &str = "Nothing was done, because that window has another size since then. Give the steps anew, with places from \
                          its new picture.";
const SCRIPT_BESIDE: &str = "Nothing was done: a script is no action. Give act one script instead of actions, and in it act({...}) for \
                             each other step.";
/// The rest was asked for beside other steps, which are right whether there is one or not.
const NO_REST: &str = "Besides, nothing was left of an act before this one.";
/// The keys that delete what is chosen, as `key_name` calls them.
const DELETE: [&str; 2] = ["delete", "backspace"];
/// How a script begins to tell that it did not come to its end.
const TOOK: &str = "The script took";
const NOT_TOLD: &str = " They have not been told anything yet.";
/// Whoever wants to look on wants to know what comes of it before anything is said.
const SEES_FIRST: &str = "They have not been told anything yet, because you wanted to see this first.";
/// An engine from before an update knows nothing of looking on.
const TOO_OLD: &str = "Nobody watched, because the Eyeline that runs is an older one. The user has to start it again.";
/// How the engine ends its words when there was nothing to see.
const STILL: &str = " Nothing changed.";
const NO_TIME: &str = "Nobody watched, because there was no time left in this call. Use watch now.";
const TOO_LONG: &str = "This took longer than there is time for, so the rest was left out";
const NO_PLACE: &str =
    "nothing was done, because x and y are pixels in a picture, and you have had no picture of this yet";
const NOT_DONE: &str = "Not done: ";
const BEFORE_IT: &str = "Actions carried out before it";
/// With these words a step was refused that the AI cannot put right before it knows what is there now. Most of them send it to
/// look, which is one more trip, in which it reads the whole conversation again. All others say themselves what to do.
const HAS_TO_SEE: [&str; 9] = [
    "look again",
    "look at a new frame",
    "list the elements again",
    COVERED,
    "is greyed out",
    "were typed",
    "moved to another field",
    NO_PLACE,
    BEFORE_IT,
];
/// The program that gives an AI the pictures along goes by these words too, see `app/mind/src/shown.rs`.
const KEEPS_PASSWORDS: &str = "keeps passwords, so what stands there is told to nobody";
/// Apps that keep passwords, by a part of their names, since the engine tells no more of an app. What an AI is told goes to
/// those who made it.
#[rustfmt::skip]
const VAULTS: &[&str] = &[
    "bitwarden", "lastpass", "dashlane", "keepass", "enpass", "nordpass", "proton pass", "protonpass", "roboform", "seahorse", "kwallet",
    // The two of a Mac are called differently in every language, as their bundles say. First Passwords, and with it 1Password.
    "passw", "passord", "contrase", "mots de passe", "senhas", "palavras‑passe", "wachtwoorden", "lösenord", "adgangskoder", "salasanat",
    "hasła", "hesla", "heslá", "gesla", "lozinke", "jelszavak", "parole", "parolalar", "mật khẩu", "kata sandi", "kata laluan",
    "пароли", "паролі", "συνθηματικά", "סיסמאות", "كلمات السر", "पासवर्ड", "รหัสผ่าน", "パスワード", "암호", "密码", "密碼",
    // Then Keychain Access.
    "keychain", "schlüsselbund", "trousseau", "llaveros", "clauers", "portachiavi", "porta‑chaves", "às chaves", "sleutelhanger",
    "nyckelhanterare", "nøkkelring", "nøglering", "avainnippu", "pęku kluczy", "klíčenka", "kľúčenka", "verig ključev",
    "privjesku ključeva", "kulcskarika", "portchei", "anahtar zinciri", "chuỗi khóa", "rantai kunci", "связка ключей", "ключар",
    "κλειδοθήκη", "צרור המפתחות", "سلسلة المفاتيح", "कीचेन", "พวงกุญแจ", "キーチェーン", "키체인", "钥匙串", "鑰匙圈",
];

/// The size of the last full picture this AI got. The coordinates it gives are pixels in a picture of that size.
static PICTURE: Mutex<Option<(u32, u32)>> = Mutex::new(None);
/// The same for the pictures of single windows, by the number of the window.
static WINDOWS: Mutex<BTreeMap<u64, Of>> = Mutex::new(BTreeMap::new());
struct Of {
    app: String,
    size: (u32, u32),
    /// Since when it has this size, in seconds since 1970. A place from before that means nothing any more.
    since: f64,
}
/// The one whose picture the AI got last.
static SHOWN: Mutex<Option<u64>> = Mutex::new(None);

/// What it does one press at a time, with a look after each.
static ONE_BY_ONE: Mutex<OneByOne> = Mutex::new(OneByOne { at: None, many: 0 });
struct OneByOne {
    /// The app, the window and the place of the last press.
    at: Option<[Value; 4]>,
    many: usize,
}
/// Small models read this among the arguments and did not do it: thirty targets took them thirty calls and two minutes. Where they are at
/// it, they do.
const ALL_AT_ONCE: &str = "These were single clicks, each at another place. If more such things come up one after the other, press all of \
                           them in one call, which is much quicker: one click with area, [x, y, w, h] of the part of the picture where they \
                           come up, and times, how many.";
/// After so many single presses it is said, and once more after as many others.
const SINGLE: usize = 3;

/// The app of every control that this AI was told of.
static LISTED: Mutex<BTreeMap<u64, String>> = Mutex::new(BTreeMap::new());

/// Run `tool`, as `list::find` gives it. Whatever goes wrong is told in words that the AI can pass on.
pub fn call(tool: &Value, given: &Value, client: &str, stop: &AtomicBool) -> Value {
    let (began, since, mut taken, mut acts) = (Instant::now(), rest::now(), None, None);
    let is_act = tool["name"] == "act";
    let task = given.as_object().filter(|_| is_act).map_or("", task_of);
    if !task.is_empty() {
        // Another AI hears what comes of it, and the one that talks with them has none of these words.
        words::forget();
    }
    let meant = if is_act { with_rest(given, &mut taken) } else { Ok(given.clone()) };
    let content = meant.and_then(|meant| checked(tool, &meant)).map_err(Fault::Problem).and_then(|args| {
        acts = is_act.then(|| args.clone());
        if tool["name"] == "tell_me_when"
            && let Some(folder) = std::env::var_os("EYELINE_WAITS").filter(|set| set != "1")
        {
            Slow::from(&args)?;
            return hand_over(Path::new(&folder), &args);
        }
        if tool["name"] == "open_bar" {
            bar::open(args.get("mind").and_then(Value::as_str)).map_err(Fault::Problem)?;
            return Ok(vec![text("Eyeline's bar is open. The user can talk to it there.")]);
        }
        let mut engine = Engine::reach(client, stop)?;
        engine.by = (tool["name"] != "tell_me_when").then(|| began + CALL_LIMIT);
        let eye = Eye { engine, stop };
        let number = |name: &str| args.get(name).and_then(Value::as_f64).unwrap_or_default();
        let seconds = number("seconds");
        let after = args.get("after").and_then(Value::as_u64);
        let app = args.get("app").and_then(Value::as_str);
        match tool["name"].as_str() {
            Some("look") => {
                words::forget();
                eye.see(app, after, ANSWER_LIMIT)
            }
            Some("elements") => eye.elements(app, args.contains_key("only")),
            Some("wait_for_change") => {
                let time = Duration::from_secs_f64(seconds).min(CALL_LIMIT.saturating_sub(began.elapsed()));
                eye.wait_for_change(after, number("min_change"), time)
            }
            Some("act") => eye.act_out(&args, began),
            Some("tell_me_when") => {
                let task = args.get("task").and_then(|task| task["id"].as_str());
                eye.tell_me_when(&Slow::from(&args)?, Duration::from_secs_f64(60.0 * number("minutes")), task)
            }
            _ if is_of_the_eye() => eye.look_on(app, seconds, None, began, 0),
            _ => eye.watch(app, seconds, number("max_pictures") as usize),
        }
    });
    // Where nobody knows how far it came, it counts as done: what is typed twice into the same place can be gone again.
    let has_begun = stop.load(SeqCst)
        || match &content {
            Ok(_) | Err(Fault::Silent | Fault::Strange(_)) => true,
            Err(Fault::Problem(why)) => [BEFORE_IT, TOOK].iter().any(|says| why.contains(says)),
            Err(_) => false,
        };
    let (mut content, is_error) =
        content.map_or_else(|fault| (vec![text(explain(fault))], true), |parts| (parts, false));
    match (taken, &acts) {
        (Some(Taken { says, .. }), _) if has_begun => says.iter().for_each(|says| add(&mut content, says)),
        (Some(Taken { rest: Some(rest), .. }), _) => rest::put_back(task, rest),
        (None, Some(args)) if has_begun => rest::passed(task, args, since),
        _ => {}
    }
    if let Some(args) = acts.as_ref().filter(|_| !is_error && task.is_empty())
        && is_worth_a_word(args, &mut lock(&ONE_BY_ONE))
    {
        add(&mut content, ALL_AT_ONCE);
    }
    if stop.load(SeqCst) || !task.is_empty() {
        // Nobody reads this answer.
        words::forget();
    }
    // Where one text is made of all parts, the eye sees at its beginning that the steps were stopped.
    if may_read() && content.len() > 1 && content[0]["type"] == "image" {
        content.swap(0, 1);
    }
    content.iter_mut().for_each(says_nothing_else);
    if is_error { json!({"content": content, "isError": true}) } else { json!({"content": content}) }
}

/// The AI has asked for the rest.
struct Taken {
    /// What it was, if anything was left.
    rest: Option<Rest>,
    /// What is to be said of what was left out, or was not there.
    says: Option<String>,
}

/// The arguments of `act` with what is left of the one before, if the AI asks for that.
fn with_rest(given: &Value, taken: &mut Option<Taken>) -> Result<Value, String> {
    let Some(given) = given.as_object() else { return Ok(given.clone()) };
    let mut own = meant::of(given);
    if !own.remove(REST).is_some_and(|wants| rest::is_yes(&wants)) {
        return Ok(own.into());
    }
    let left = match rest::take(task_of(given)) {
        Err(_) if own.contains_key("actions") || own.contains_key("script") => {
            let yet = own.remove("done").map_or("", |_| NOT_TOLD);
            *taken = Some(Taken { rest: None, says: Some(format!("{NO_REST}{yet}")) });
            return Ok(own.into());
        }
        left => left?,
    };
    let mut then = left.args.clone();
    let mut says = None;
    // Each with the app and the window that stand beside it.
    let steps = |args: &mut Map<String, Value>| -> Result<Option<Vec<Value>>, String> {
        let Some(Value::Array(steps)) = args.remove("actions") else { return Ok(None) };
        Ok(Some(spread(meant::in_cells(steps)?, args, &mut None)))
    };
    if let Some(mut all) = steps(&mut then)? {
        if !is_as_before(&all, left.at) {
            return Err(OTHER_SIZE.into());
        }
        let many = rest::harmless(&all);
        says = all.get(many).map(rest::left_out);
        all.truncate(many);
        if let (true, Some(says)) = (all.is_empty(), &says) {
            return Err(format!("Nothing was done. {says}"));
        }
        then.insert("actions".into(), all.into());
        for beside in ["app", "window"] {
            then.remove(beside);
        }
        if let Some(first) = steps(&mut own)? {
            own.insert("actions".into(), first.into());
        }
        for beside in ["app", "window"] {
            own.remove(beside);
        }
    } else {
        // Nobody knows its steps before it runs.
        then.insert(REST.into(), true.into());
    }
    let mut args = rest::joined(own, then);
    if let Some(says) = &mut says {
        args.remove("watch");
        *says += args.remove("done").map_or("", |_| NOT_TOLD);
    }
    *taken = Some(Taken { rest: Some(left), says });
    Ok(args.into())
}

/// Whether the windows in which these steps have a place still have the size of then, as far as the AI has seen them. Steps that
/// were on their way already say it themselves.
fn is_as_before(steps: &[Value], then: f64) -> bool {
    let windows = lock(&WINDOWS);
    steps.iter().filter(|step| has_place(step)).all(|step| {
        let Some(of) = step["window"].as_u64().and_then(|number| windows.get(&number)) else { return true };
        match (step["w"].as_u64(), step["h"].as_u64()) {
            (Some(w), Some(h)) => (w, h) == (of.size.0.into(), of.size.1.into()),
            // The program that wrote it down may count in whole seconds.
            _ => of.since <= then + 1.0,
        }
    })
}

fn has_place(action: &Value) -> bool {
    ["x", "y", "from", "to", "area"].iter().any(|place| action.get(place).is_some())
}

/// So many steps of the same answer went before these, and whether more of them follow at once. Then nobody waits for a picture.
const BEFORE: &str = "before";
const MORE: &str = "more";

/// The arguments with the defaults filled in, or what is wrong with them.
fn checked(tool: &Value, given: &Value) -> Result<Map<String, Value>, String> {
    let name = tool["name"].as_str().unwrap_or_default();
    let known = tool["inputSchema"]["properties"].as_object().expect("every tool lists its arguments");
    let defaults = known.iter().filter_map(|(name, p)| Some((name.clone(), p.get("default")?.clone())));
    let mut args: Map<String, Value> = defaults.collect();
    let none = Map::new();
    let given =
        if given.is_null() { &none } else { given.as_object().ok_or("The arguments must be a JSON object.")? };
    let mut meant = if name == "act" { meant::of(given) } else { given.clone() };
    if let Some(Value::Array(steps)) = meant.get_mut("actions") {
        // One that `meant` could put into its place is gone from there.
        if name == "act" && steps.iter().any(|step| step["type"] == "script" || step["script"].is_string()) {
            return Err(SCRIPT_BESIDE.into());
        }
        *steps = meant::in_cells(std::mem::take(steps))?;
        if steps.len() > MAX_ACTIONS {
            let many = steps.len();
            let says = "actions must be a list of 1 to";
            return Err(format!("{says} {MAX_ACTIONS}, and these are {many} steps: give the others in the next call."));
        }
    }
    for (argument, value) in &meant {
        // What was held back as a whole was a script, and is watched for what it sends.
        if name == "act" && argument == REST {
            args.insert(argument.clone(), value.clone());
            continue;
        }
        // Not for the AI, so no list has it: the program that runs this connector says which task acts.
        if matches!(name, "act" | "tell_me_when") && argument == "task" && value.is_object() {
            args.insert(argument.clone(), value.clone());
            continue;
        }
        // Nor these: the eye does the steps of one answer in several calls, while its AI still writes the next ones.
        let is_part = (argument == BEFORE && value.is_u64()) || (argument == MORE && value.is_boolean());
        if name == "act" && is_part {
            args.insert(argument.clone(), value.clone());
            continue;
        }
        // Nobody can say it at once here, and nothing else is lost.
        if name == "act" && argument == "done" && !known.contains_key(argument) {
            continue;
        }
        let Some(p) = known.get(argument) else {
            let names: Vec<&str> = known.keys().map(String::as_str).collect();
            return Err(format!("{name} has no argument {argument:?}. It takes: {}.", names.join(", ")));
        };
        // Some fill in every argument that there is.
        if value.is_null() || value == "" {
            continue;
        }
        if let Some(choices) = p["enum"].as_array() {
            if !choices.contains(value) {
                let choices: Vec<&str> = choices.iter().filter_map(Value::as_str).collect();
                return Err(format!("{argument} must be one of: {}.", choices.join(", ")));
            }
            args.insert(argument.clone(), value.clone());
            continue;
        }
        if p["type"] == "array" {
            if !value.as_array().is_some_and(|items| (1..=MAX_ACTIONS).contains(&items.len())) {
                return Err(format!("{argument} must be a list of 1 to {MAX_ACTIONS}."));
            }
            args.insert(argument.clone(), value.clone());
            continue;
        }
        if p["type"] == "string" {
            if value.as_str().is_none_or(|words| words.trim().is_empty()) {
                return Err(format!("{argument} must be a name."));
            }
            args.insert(argument.clone(), value.clone());
            continue;
        }
        let whole = p["type"] == "integer";
        let (low, high) = (p["minimum"].as_f64().unwrap_or(0.0), p.get("maximum").and_then(Value::as_f64));
        // Whoever wants to be told later than that is told how far it is.
        let value = if argument == "minutes" && value.as_f64() > high { &p["maximum"] } else { value };
        // What is too long to look on is cut, and that is said with what was seen.
        let is_cut = argument == "watch" || (name == "watch" && argument == "seconds");
        let fits = value.as_f64().is_some_and(|v| v >= low && (is_cut || high.is_none_or(|high| v <= high)));
        if !fits || (whole && value.as_u64().is_none()) {
            let kind = if whole { "a whole number" } else { "a number" };
            let limits = high.map_or(format!("of {low} or more"), |high| format!("from {low} to {high}"));
            return Err(format!("{argument} must be {kind} {limits}."));
        }
        args.insert(argument.clone(), value.clone());
    }
    let has = |what: &str| args.contains_key(what);
    if name == "act" && has("actions") == has("script") && (has("script") || !has("watch")) {
        return Err("act needs actions, a list of what to do, or a script that takes them.".into());
    }
    Ok(args)
}

/// One call's view of the screen.
struct Eye<'a> {
    engine: Engine<'a>,
    /// Set when the AI no longer wants the answer.
    stop: &'a AtomicBool,
}

impl Eye<'_> {
    /// The window of one app or the whole screen, and the words in it for an AI to which the picture alone says nothing, unless
    /// they take longer than `limit`.
    fn see(&self, app: Option<&str>, after: Option<u64>, limit: Duration) -> Result<Vec<Value>, Fault> {
        std::thread::scope(|scope| {
            // Read at the same time, so that nobody waits for them.
            let words = may_read().then(|| scope.spawn(|| self.words(app, limit)));
            let seen = app.map_or_else(|| self.look(after), |app| self.look_at(app));
            let words = words.and_then(|words| words.join().ok().flatten());
            match (seen, words) {
                // A window that is put away, for instance, has no picture, and its words can be read all the same.
                (Err(fault), Some(words)) => Ok(vec![text(explain(fault)), words]),
                (seen, words) => seen.map(|parts| parts.into_iter().chain(words).collect()),
            }
        })
    }

    fn look(&self, after: Option<u64>) -> Result<Vec<Value>, Fault> {
        Ok(match self.newest(FULL, after)? {
            Some(frame) if frame.change > 0.0 => picture(&frame, after),
            _ => {
                let after = after.unwrap_or_default();
                vec![text(format!("Nothing on the screen has changed since frame {after}."))]
            }
        })
    }

    /// The window of one app, whatever covers it.
    fn look_at(&self, app: &str) -> Result<Vec<Value>, Fault> {
        Ok(shown(app, &self.engine.window(WINDOW, app)?))
    }

    fn elements(&self, app: Option<&str>, only_tabs: bool) -> Result<Vec<Value>, Fault> {
        let found = self.engine.elements(app, only_tabs)?;
        let (name, list) = (found["app"].as_str().unwrap_or_default(), found["elements"].as_array());
        let list = list.ok_or_else(|| Fault::Strange("a list without elements".into()))?;
        told_of(name, list);
        let what = if only_tabs { "tabs" } else { "controls" };
        let mut says = format!("{name}, window {}, {} {what}.", found["window"], list.len());
        if list.is_empty() {
            says += " Use look and give act x and y instead.";
        }
        if found["partial"] == true {
            says += " The app is slow to answer now, so this is only a part of them; ask again for more.";
        }
        says.extend(list.iter().map(|e| format!("\n{}", line(e))));
        Ok(vec![text(says)])
    }

    fn wait_for_change(&self, after: Option<u64>, min_change: f64, time: Duration) -> Result<Vec<Value>, Fault> {
        let after = match after {
            Some(after) => after,
            None => self.now(GLANCE)?.seq,
        };
        Ok(match self.next_change(FULL, after, min_change, time)? {
            (Some(frame), after) => picture(&frame, Some(after)),
            (None, after) => vec![text(format!(
                "Nothing on the screen changed by {} or more in {} seconds. To keep waiting, call again with \
                 after={after}.",
                percent(min_change),
                short(time.as_secs_f64())
            ))],
        })
    }

    /// Wait for something slow, looking now and then. It ends when the user stops everything, or the task that waits, but not
    /// when they only stop what the AI is saying or doing just now.
    fn tell_me_when(&self, slow: &Slow, time: Duration, task: Option<&str>) -> Result<Vec<Value>, Fault> {
        let began = Instant::now();
        // An engine from before an update does not know of stops.
        let stops = self.engine.halted(task, None, Duration::ZERO).ok();
        if stops.is_some_and(|(_, halted)| halted) {
            return Err(Fault::Problem(STOPPED.into()));
        }
        let mut seen = Seen { last: Vec::new(), at: began, was_there: false };
        loop {
            let looked = Instant::now();
            if let Some(ready) = self.is_ready(slow, &mut seen, began.elapsed())? {
                return Ok(vec![text(ready)]);
            }
            if began.elapsed() >= time {
                return Ok(vec![text(format!("Not ready after {}. {AGAIN}", spell(began.elapsed())))]);
            }
            let pause = (began.elapsed() / EASY).clamp(LOOKS.0, LOOKS.1).max(looked.elapsed() * EASY);
            let next = Instant::now() + pause.min(time.saturating_sub(began.elapsed()));
            while Instant::now() < next {
                if self.stop.load(SeqCst) {
                    return Ok(Vec::new());
                }
                let left = next.saturating_duration_since(Instant::now());
                match stops.map(|(count, _)| self.engine.halted(task, Some(count), left)) {
                    Some(Ok((_, true))) => return Err(Fault::Problem(STOPPED.into())),
                    Some(Ok(_)) => {}
                    // The engine is gone for the moment. The file can be there all the same.
                    None | Some(Err(_)) => sleep(left.min(SMALL_GAP)),
                }
            }
        }
    }

    /// What to tell the AI, if it is ready.
    fn is_ready(&self, slow: &Slow, seen: &mut Seen, waited: Duration) -> Result<Option<String>, Fault> {
        let after = |what: String| format!("Ready after {}: {what}.", spell(waited));
        if let (Some(app), Some(words)) = (slow.app, slow.says) {
            if self.engine.says(app, words)? {
                return Ok(Some(after(format!("{app} says {words:?}"))));
            }
            if waited < GUESSED {
                return Ok(None);
            }
            // The words were a guess, and those that stand there may be others.
            let rests = self.engine.marks(app).map(|now| seen.rests(now, 1)).unwrap_or_default();
            return Ok((rests >= GUESSED.max(waited / 3)).then(|| {
                format!("{app} does not say {words:?}, but its window has not changed for {}. {AGAIN}", spell(rests))
            }));
        }
        if let (Some(app), Some(words)) = (slow.app, slow.gone) {
            let is_there = self.engine.says(app, words)?;
            seen.was_there |= is_there;
            // Perhaps it has not begun yet.
            let is_over = !is_there && (seen.was_there || waited >= RESTS);
            return Ok(is_over.then(|| after(format!("{app} no longer says {words:?}"))));
        }
        let Some(file) = slow.file else {
            let app = slow.app.unwrap_or_default();
            // A blinking cursor changes one tile.
            let rests = seen.rests(self.engine.marks(app)?, 1);
            let what = || after(format!("the window of {app} no longer changes, so look whether it is done"));
            return Ok((rests >= RESTS.max(waited / 6)).then(what));
        };
        let size = std::fs::metadata(file).map_or(0, |file| file.len());
        let rests = seen.rests(size.to_le_bytes().to_vec(), 0);
        // Some frames take long, and the file does not grow meanwhile.
        let is_written = || rests < WRITES && is_open(Path::new(file));
        let is_done = size > 0 && rests >= RESTS.max(waited / 6) && !is_written();
        Ok(is_done.then(|| after(format!("the file {file} is there and no longer grows"))))
    }

    /// What changes in the next seconds: in words, and one picture of how it looks then, if anything has changed since the AI saw
    /// it last. So many steps were `taken` before, and `began` is when this call did.
    fn look_on(
        &self,
        app: Option<&str>,
        asked: f64,
        task: Option<&Value>,
        began: Instant,
        taken: usize,
    ) -> Result<Vec<Value>, Fault> {
        let time = time_to_watch(asked, &[], began).ok_or_else(|| Fault::Problem(NO_TIME.into()))?;
        let changes = self.engine.changes(time, view_of(app), task).map_err(not_watched)?;
        let says = watched(&changes, app, asked, time);
        if taken == 0 && changes["says"].as_str().is_some_and(|says| says.ends_with(STILL)) {
            return Ok(vec![text(says)]);
        }
        // What was seen is told, whatever can be seen now.
        let mut parts = self.see(app, None, ANSWER_LIMIT).unwrap_or_else(|fault| vec![text(explain(fault))]);
        add_watched(&mut parts, &says, &changes);
        Ok(parts)
    }

    /// Several pictures of the screen, and in words what has changed on it, or in the window of `app`.
    fn watch(&self, app: Option<&str>, asked: f64, most: usize) -> Result<Vec<Value>, Fault> {
        let time = asked.min(WATCHES);
        std::thread::scope(|scope| {
            let words = scope.spawn(|| self.engine.changes(time, view_of(app), None));
            let mut parts = self.pictures(Duration::from_secs_f64(time), most)?;
            let says = match words.join() {
                Ok(Ok(changes)) => {
                    let says = watched(&changes, app, asked, time);
                    // The pictures here are smaller than the one in which a place is given.
                    let size = &changes["picture"];
                    let how = match &size["window"] {
                        _ if changes["list"].as_array().is_none_or(Vec::is_empty) => String::new(),
                        Value::Null => {
                            let (w, h) = (&size["w"], &size["h"]);
                            format!(
                                "\nx and y are for act: pixels of the whole screen in {w}x{h}, not of these pictures."
                            )
                        }
                        window => format!("\nx and y are for act, with window: {window}."),
                    };
                    says + &how
                }
                // That app has no window, for instance.
                Ok(Err(Fault::Refused(409, why, _))) => why,
                _ => return Ok(parts),
            };
            parts[0]["text"] = format!("{} {says}", parts[0]["text"].as_str().unwrap_or_default()).into();
            Ok(parts)
        })
    }

    fn pictures(&self, time: Duration, most: usize) -> Result<Vec<Value>, Fault> {
        let first = self.now(SMALL)?;
        let began = Instant::now();
        let left = || time.saturating_sub(began.elapsed());
        let mut seen = vec![(0.0, first)];
        while !self.stop.load(SeqCst) && !left().is_zero() {
            let last = seen[seen.len() - 1].1.seq;
            let (Some(frame), _) = self.next_change(SMALL, last, NOTICEABLE, left())? else { break };
            seen.push((began.elapsed().as_secs_f64(), frame));
            sleep(left().min(SMALL_GAP));
        }
        let last = seen[seen.len() - 1].1.seq;
        if let Some(frame) = self.newest(SMALL, Some(last))?.filter(|frame| frame.change >= NOTICEABLE) {
            seen.push((began.elapsed().as_secs_f64(), frame));
        }
        let (taken, seconds) = (seen.len(), short(time.as_secs_f64()));
        let kept = thinned(seen, most);
        let says = if taken == 1 {
            format!("Nothing on the screen changed by {} or more in {seconds} seconds.", percent(NOTICEABLE))
        } else {
            format!(
                "The screen changed. Here are {} of {taken} pictures from {seconds} seconds, in time order.",
                kept.len()
            )
        };
        let mut parts = vec![text(format!("{says} Pass after={} in your next call.", kept[kept.len() - 1].1.seq))];
        for (at, f) in &kept {
            parts.push(text(format!("At {at:.1} s, frame {}, {}x{} pixels:", f.seq, f.width, f.height)));
            parts.push(image(f));
        }
        Ok(parts)
    }

    /// Carry out `actions` and see what came of them.
    fn act_out(&self, args: &Map<String, Value>, began: Instant) -> Result<Vec<Value>, Fault> {
        // Nobody hears a helper in the background.
        let is_helper = args.get("task").and_then(|task| task["id"].as_str()).is_some_and(|id| !id.is_empty());
        let done_says = args.get("done").and_then(Value::as_str).map(str::trim).filter(|says| {
            // Whoever says it compares the words with those that the AI gave, so they are never shortened.
            !says.is_empty() && says.chars().count() <= TOLD_MOST && may_tell() && !is_helper
        });
        let watch = args.get("watch").and_then(Value::as_f64);
        // Then it matters what came of the last step too.
        let tells = done_says.is_some() && watch.is_none();
        let claims = done_says.is_some_and(claims);
        let before = args.get(BEFORE).and_then(Value::as_u64).unwrap_or_default() as usize;
        let more = args.get(MORE).is_some_and(|more| more == true) && done_says.is_none() && watch.is_none();
        let order = Order { task: args.get("task"), before, more, tells, claims, loads: false, watch };
        let Some(code) = args.get("script").and_then(Value::as_str) else {
            let mut actions = args.get("actions").and_then(Value::as_array).cloned().unwrap_or_default();
            // What came of the steps is shown anyway.
            let first = actions.iter().position(meant::is_look).unwrap_or(actions.len());
            let looks = actions.split_off(first);
            let is_between = !looks.iter().all(meant::is_look);
            // What the call has beside its actions belongs after those that are left out now.
            let watch = watch.filter(|_| !is_between);
            let looks_on = |look: &Value| Some((meant::looks_on(look, watch)?, look.clone()));
            let looking = looks.iter().take(if is_between { 1 } else { looks.len() }).find_map(looks_on);
            let watch = looking.as_ref().map(|(watch, _)| *watch).or(watch);
            let looks_in = looking.as_ref().and_then(|(_, look)| beside(look.as_object()?));
            let on = Told { looks_in: looks_in.as_deref(), ..Told::default() };
            let order = Order { tells: order.tells && watch.is_none(), watch, ..order };
            if actions.is_empty() || is_between {
                let mut parts = if actions.is_empty() {
                    let look = looking.map(|(_, look)| look).or(looks.into_iter().next()).unwrap_or_else(|| json!({}));
                    let app = spread(vec![look], args, &mut None).last().and_then(app_of);
                    words::forget();
                    match watch {
                        Some(watch) => self.look_on(app.as_deref(), watch, order.task, began, 0)?,
                        None => self.see(app.as_deref(), None, ANSWER_LIMIT)?,
                    }
                } else {
                    let order = Order { tells: false, ..order };
                    self.act(actions, args, &mut None, order, began, on)?
                };
                let yet = if done_says.is_some() { NOT_TOLD } else { "" };
                if is_between {
                    left_out(&mut parts, &format!("{LOOKS_BETWEEN}{yet}"));
                } else {
                    parts.extend(done_says.filter(|_| watch.is_some()).map(|_| text(SEES_FIRST)));
                }
                return Ok(parts);
            }
            if done_says.is_some() {
                meant::to_be_seen(&mut actions);
            }
            return self.act(actions, args, &mut None, order, began, Told { done: done_says, ..on });
        };
        let on_the_way = Order { more: true, tells: false, watch: None, ..order };
        let mut walk = Walk {
            eye: self,
            args,
            went_to: None,
            order: on_the_way,
            began,
            last: Value::Null,
            has_watched: false,
            caught: Vec::new(),
            fell_short: false,
            stopped: None,
            stops: self.engine.halted(Some(task_of(args)), None, Duration::ZERO).ok().map(|(count, _)| count),
        };
        let limit = CALL_LIMIT.saturating_sub(began.elapsed() + REACTS + SETTLES);
        let done = script::run(code, limit, &mut walk);
        let (taken, has_watched) = (walk.order.before, walk.has_watched);
        let (caught, fell_short) = (walk.caught.join(" "), walk.fell_short);
        let mut went_to = walk.went_to;
        let shows = went_to.as_ref().and_then(Value::as_str).map(str::to_string).or_else(|| beside(args));
        let went_wrong = |why: &str, said: &str| {
            let how_far =
                if taken == 0 { "Nothing was done".into() } else { format!("{TOOK} {taken} steps and then stopped") };
            let says = format!("{how_far}, because it went wrong: {why}");
            // After a step the AI has to see what came of it, unless the user wants nothing more.
            if has_to_see(why) || (taken > 0 && !why.contains(STOPPED)) {
                return Ok(self.refusal(&format!("STOPPED: {says}"), shows.clone(), said, taken));
            }
            Err(Fault::Problem(says + &printed(said)))
        };
        let done = match (done, walk.stopped) {
            (Err(broken), Some((says, app))) => return Ok(self.stopped(&says, app, &broken.said)),
            (Err(broken), None) => return went_wrong(&broken.why, &broken.said),
            (Ok(done), _) => done,
        };
        if let Some(why) = held_back(args, &done.steps) {
            return went_wrong(&why, &done.said);
        }
        if done.steps.len() > MAX_ACTIONS {
            let many = done.steps.len();
            let why = format!(
                "the {many} steps at its end were not taken, since {MAX_ACTIONS} can go out at once; call read() in between"
            );
            return went_wrong(&why, &done.said);
        }
        if !done.steps.is_empty() {
            let told = Told {
                taken,
                caught: &caught,
                fell_short,
                said: &done.said,
                done: done_says,
                has_watched,
                looks_in: None,
            };
            let order = Order { before: taken, tells: order.tells && !has_watched, ..order };
            return self.act(done.steps, args, &mut went_to, order, began, told);
        }
        let sees_first = watch.is_some() || has_watched;
        let mut parts = if let Some(watch) = watch {
            // The steps are taken already, so it is looked on from now.
            let seen = self.look_on(shows.as_deref(), watch, order.task, began, taken);
            seen.unwrap_or_else(|fault| vec![text(explain(fault))])
        } else if taken > 0 {
            let limit = if done_says.is_some() && !sees_first { SOON } else { ANSWER_LIMIT };
            let seen = self.see(shows.as_deref(), None, limit).or_else(|_| self.see(None, None, limit));
            // The steps are taken, whatever can be seen of them.
            seen.unwrap_or_else(|fault| vec![text(explain(fault))])
        } else {
            Vec::new()
        };
        parts.extend(Told { taken, caught: &caught, said: &done.said, ..Told::default() }.parts());
        // What the script has read after its last step nobody else knows.
        let has_worked = taken > 0 && !fell_short && !claims;
        parts.extend(done_says.map(|says| if sees_first { text(SEES_FIRST) } else { tell(says, has_worked) }));
        if parts.is_empty() {
            parts.push(text("The script took no step and printed nothing."));
        }
        Ok(parts)
    }

    /// Carry these out and see what came of them. `went_to` is the app that the steps before have opened, if one did.
    fn act(
        &self,
        mut actions: Vec<Value>,
        args: &Map<String, Value>,
        went_to: &mut Option<Value>,
        order: Order,
        began: Instant,
        told: Told,
    ) -> Result<Vec<Value>, Fault> {
        let mut steps = spread(actions.clone(), args, went_to);
        match self.measure(&mut steps) {
            // It gets the picture that it did not have.
            Err(Fault::Look(says, at)) => {
                let app = app_at(&steps, at);
                return Ok(self.refusal(&format!("STOPPED: {says}."), app, told.said, order.before));
            }
            measured => measured?,
        }
        // Only the engine sees when what was opened is ready to be looked at.
        let last = steps.iter().rfind(|one| one["type"] != "wait");
        let is_page = last.is_some_and(|last| !last["url"].is_null());
        // Whatever words they are told, in any language.
        let deletes = last.and_then(|last| last["key"].as_str()).is_some_and(|key| DELETE.contains(&&*key_name(key)));
        let order = Order { claims: order.claims || deletes, ..order };
        let is_ours = opens(&steps).inspect(|wait| steps.push(wait.clone())).is_some();
        // What happens in an app that others cover shows in its own window only.
        let shows = told.looks_in.map(str::to_string).or_else(|| ends_in(&steps));
        let watch = order.watch;
        let time = watch.and_then(|watch| time_to_watch(watch, &steps, began));
        let has_waited = time.is_some() || steps.last().is_some_and(|last| last["type"] == "wait");
        let before = if shows.is_none() { Some(self.now(OFTEN)?.seq) } else { None };
        let asked = Instant::now();
        let own = steps.len() - usize::from(is_ours);
        // Whoever hears that it is done, or looks on, waits for no picture. Else a page that is still loading would cost the AI
        // another look, and with it five seconds.
        let is_last = !order.more;
        let loads = is_last
            && told.done.is_none()
            && watch.is_none()
            && steps.last().is_some_and(|last| last["type"] == "click");
        // From this step on they were not done.
        let keep = |from: usize, fits: bool| keep(args, &steps[..own], from, fits);
        let limit = CALL_LIMIT.saturating_sub(began.elapsed() + REACTS + SETTLES);
        let (went, window) = std::thread::scope(|scope| {
            // Taken while the first action is on its way, so that nobody waits for it.
            let view = format!("{WINDOW}{UNSEEN}");
            let window = shows.as_ref().filter(|_| !has_waited && is_last);
            let window = window.map(|app| scope.spawn(move || self.engine.window(&view, app).ok()));
            let went = self.engine.act(&steps, Order { watch: time, loads, ..order }, view_of(shows.as_deref()), limit);
            (went, window.and_then(|taken| taken.join().ok().flatten()))
        });
        let named = went.as_ref().err().and_then(|fault| self.names_an_app(fault, &steps));
        // With another app beside it, they may have meant something there.
        let is_there =
            |did: usize, app: &str| steps[did]["app"].as_str().is_none_or(|own| own.eq_ignore_ascii_case(app));
        if let Some((did, app)) = named.as_ref().filter(|(did, app)| is_there(*did, app)).cloned() {
            let mut rest = actions.split_off(did);
            rest[0] = json!({"type": "open_app", "app": app});
            // Whether this is what they have ordered the AI has to see first.
            let order = Order { before: order.before + did, tells: false, ..order };
            let mut parts = self.act(rest, args, went_to, order, began, Told { done: None, ..told })?;
            let yet = if told.done.is_some() { NOT_TOLD } else { "" };
            let how = "open_app with front brings it forward";
            parts
                .push(text(format!("{app} is an app and no control, so it was opened behind the others; {how}.{yet}")));
            return Ok(parts);
        }
        let named =
            named.map(|(_, app)| format!(" {app} is an app: to go there, give app: {app:?}.")).unwrap_or_default();
        let went = match went {
            Err(Fault::Refused(403, reason, _)) if self.engine.stats()?["input"] == "disabled" => {
                return Err(Fault::Problem(self.ask_the_owner(&reason)));
            }
            Err(Fault::Silent) if asked.elapsed() >= limit => {
                // How many steps were done nobody knows, and there is no time left to wait for what came of them.
                return Ok(self.refusal(&format!("STOPPED: {TOO_LONG}."), shows, told.said, 0));
            }
            // They were paused while it looked on. The steps are done, and the AI must not do them again.
            Err(Fault::Refused(423, reason, did)) if did > 0 => {
                let did = did - usize::from(is_ours && did == steps.len());
                let yet = if told.done.is_some() { NOT_TOLD } else { "" };
                return Ok(vec![text(format!("Done: {did}. {}{yet}", explain(Fault::Refused(423, reason, 0))))]);
            }
            Err(Fault::Look(says, did)) => {
                let is_watched =
                    ["before", "after"].iter().any(|when| says.starts_with(&format!("STOPPED {when} step ")));
                // Nothing was done, and the window is another one than the AI has written these steps for. On a new board they would go into
                // the same cells, so it writes them anew if it still wants them.
                let is_old = did == 0 && says.starts_with("STOPPED before ");
                let mut parts = self.stopped(&(says + &named), app_at(&steps, did), told.said);
                let left = if is_watched { going_on(keep(did, !is_old)) } else { with_it(keep(did + 1, true)) };
                left.iter().for_each(|says| add(&mut parts, says));
                return Ok(parts);
            }
            Err(Fault::Refused(status, reason, did)) => {
                let hint = if named.is_empty() { window_missing(&reason, steps.get(did)) } else { format!(".{named}") };
                let did_all = order.before + did;
                let why = explain(Fault::Refused(status, reason + &hint, did_all));
                if !has_to_see(&why) {
                    let left = if_wanted(if why.starts_with(STOPPED) { keep(did, true) } else { 0 });
                    return Err(Fault::Problem(why + &left.map_or(String::new(), |left| format!(" {left}"))));
                }
                let why = why.strip_prefix(NOT_DONE).unwrap_or(&why);
                let mut parts = self.refusal(&format!("STOPPED: {why}"), app_at(&steps, did), told.said, did_all);
                // A place that is covered needs the number of the window, and so do those after it.
                let left = keep(did + 1, !why.contains(COVERED));
                with_it(left).iter().for_each(|says| add(&mut parts, says));
                return Ok(parts);
            }
            answer => {
                let answer = answer?;
                (outcome(&answer, is_ours), is_proved(&answer, &steps), is_plain(&answer), answer)
            }
        };
        let (went, is_proved, is_plain, mut answer) = went;
        if !is_last {
            return Ok(vec![text(went)]);
        }
        let is_proved = is_proved && !told.fell_short;
        let changes = answer["changes"].take();
        let says = watch.map(|watch| match time {
            Some(time) => watched(&changes, shows.as_deref(), watch, time),
            None => NO_TIME.into(),
        });
        // A wait is over when the window has changed, or when it had all the time to. Without a picture nobody has waited.
        let has_watched = changes["looks"].is_number();
        let has_waited = has_waited && (time.is_none() || has_watched);
        let window = if has_waited { Some(Window::default()) } else { window };
        let mut fields = None;
        let sees_first = watch.is_some() || told.has_watched;
        // Then they hear that it is done as soon as this is there.
        let is_told = told.done.is_some() && is_proved && !sees_first;
        let seen = match &shows {
            Some(app) => std::thread::scope(|scope| {
                let limit = if is_told { SOON } else { NAMES };
                let names = is_page.then(|| scope.spawn(move || self.fields(app, limit)));
                let now = self.at_rest(app, window).map(|now| shown(app, &now));
                fields = names.and_then(|names| names.join().ok().flatten());
                now
            }),
            // What flashed can be over, and then the screen looks as before, although much has changed.
            None if has_watched => self.newest(FULL, before).map(|now| match now {
                Some(frame) if frame.change > 0.0 => picture(&frame, before),
                _ => vec![text("The screen looks as before again.")],
            }),
            None => self.wait_for_rest(before.unwrap_or_default()).and_then(|()| self.look(before)),
        };
        // The action may have closed the window.
        let of = shows.filter(|_| seen.is_ok());
        let seen = if of.is_none() && before.is_none() { self.look(None) } else { seen };
        // The actions are done, whatever can be seen of them. Else the AI would do them again.
        let mut parts = seen.unwrap_or_else(|fault| vec![text(explain(fault))]);
        if !is_told || !is_plain {
            // In one part with what the picture is, because each part costs something too.
            match parts.last_mut().filter(|part| part["type"] == "text") {
                Some(last) => last["text"] = format!("{went} {}", last["text"].as_str().unwrap_or_default()).into(),
                None => parts.push(text(went)),
            }
        }
        if let Some(says) = says {
            add_watched(&mut parts, &says, &changes);
        }
        parts.extend(fields);
        if may_read() {
            parts.extend(self.words(of.as_deref(), if is_told { SOON } else { ANSWER_LIMIT }));
        }
        parts.extend(told.parts());
        parts.extend(told.done.map(|says| if sees_first { text(SEES_FIRST) } else { tell(says, is_proved) }));
        Ok(parts)
    }

    /// The app that the step at which the engine has stopped names, and how many went before it. Small models click on an app
    /// by its name to get there, and no window has a control that is called so.
    fn names_an_app(&self, fault: &Fault, steps: &[Value]) -> Option<(usize, String)> {
        let (Fault::Refused(409, why, did) | Fault::Look(why, did)) = fault else { return None };
        let step = steps.get(*did).filter(|step| step["type"] == "click")?;
        let name = step["name"].as_str().filter(|_| why.contains(ABSENT) || why.contains(NOWHERE))?;
        self.engine.marks(name).ok().map(|_| (*did, name.trim().to_string()))
    }

    /// What can be filled in on the page that `app` shows, if it has a field. In a picture a field without a frame looks like
    /// the cell of a table, and whoever takes it for one presses Return at its end, which sends a form.
    fn fields(&self, app: &str, limit: Duration) -> Option<Value> {
        let found = self.engine.elements_of_page(app, limit).ok()?;
        let role = |one: &Value| one["role"].as_str().unwrap_or_default().to_string();
        let is_one = |one: &&Value| {
            let is_filled =
                ["field", "combobox", "menu", "checkbox", "radio", "slider", "stepper"].contains(&&*role(one));
            is_filled
                && one["page"] == true
                && one["enabled"] != false
                && one["label"].as_str().is_some_and(|s| !s.is_empty())
        };
        let all: Vec<&Value> = found["elements"].as_array()?.iter().filter(is_one).collect();
        if !all.iter().any(|one| ["field", "combobox"].contains(&&*role(one))) {
            return None;
        }
        let name = found["app"].as_str().unwrap_or(app);
        Some(text(format!("To fill in there, by number or name: {}.", listed(name, &all))))
    }

    /// What the window of `app` holds, or without a name the one in front. Nothing of an app that keeps passwords, or of one
    /// that needs longer than `limit` to tell it.
    fn inside(&self, app: Option<&str>, limit: Duration) -> Option<Value> {
        if app.is_some_and(is_vault) {
            return None;
        }
        self.engine.read(app, limit).ok().filter(|now| !now["app"].as_str().is_some_and(is_vault))
    }

    /// The words that stand there. Of an app that keeps passwords only that, by which its picture is not given along either.
    fn words(&self, app: Option<&str>, limit: Duration) -> Option<Value> {
        let secret = |app: &str| text(format!("{app} {KEEPS_PASSWORDS}."));
        if let Some(app) = app.filter(|app| is_vault(app)) {
            return Some(secret(app));
        }
        let now = self.engine.read(app, limit).ok()?;
        now["app"].as_str().filter(|app| is_vault(app)).map(secret).or_else(|| words_in(&now))
    }

    /// The engine left the rest out, because the window shows something else than the AI thought. That is no error: it is
    /// told what happened in one text, gets the new picture, and goes on from there.
    fn stopped(&self, says: &str, app: Option<String>, said: &str) -> Vec<Value> {
        // It has changed, whatever it looked like before.
        let window =
            app.and_then(|app| self.at_rest(&app, Some(Window::default())).ok().map(|now| (shown(&app, &now), app)));
        let (parts, of) = window.map_or_else(|| (self.look(None), None), |(parts, app)| (Ok(parts), Some(app)));
        // Why it was stopped is told also when nothing can be seen.
        let parts = parts.unwrap_or_else(|fault| vec![text(explain(fault))]);
        let (words, mut parts): (Vec<_>, Vec<_>) = parts.into_iter().partition(|part| part["type"] == "text");
        let words = words.iter().filter_map(|part| part["text"].as_str());
        let all: Vec<_> = std::iter::once(says).chain(words).collect();
        parts.push(text(all.join(" ") + &printed(said)));
        if may_read() {
            parts.extend(self.words(of.as_deref(), ANSWER_LIMIT));
        }
        parts
    }

    /// A step was refused, and the AI has to know what is there before it can go on. So it gets that at once: the picture, or
    /// where opening one is another step, the words and what can be pressed. So many steps before it were `done`.
    fn refusal(&self, says: &str, app: Option<String>, said: &str, done: usize) -> Vec<Value> {
        if done > 0 {
            // What they have changed shows a moment later. Else this would still be the page from before.
            sleep(SETTLES);
        }
        let says = format!("{}.", says.trim_end_matches('.'));
        if !may_read() {
            return self.stopped(&(says + " This is how it looks now."), app, said);
        }
        let mut parts = vec![text(says + &printed(said))];
        let inside = |app: Option<&str>| self.inside(app, ANSWER_LIMIT);
        if let Some(now) = inside(app.as_deref()).or_else(|| inside(None)) {
            parts.extend([words_in(&now), controls_in(&now)].into_iter().flatten());
        }
        parts
    }

    /// The window of an app as soon as it has changed since `before` and come to rest, or after `SETTLES`.
    fn at_rest(&self, app: &str, before: Option<Window>) -> Result<Window, Fault> {
        let began = Instant::now();
        let mut last = None;
        loop {
            let at = began.elapsed();
            let now = self.engine.window(WINDOW, app)?;
            let is_as = |other: &Option<Window>| other.as_ref().is_some_and(|other| other.jpeg == now.jpeg);
            if at >= SETTLES || (is_as(&last) && before.is_some() && !is_as(&before)) {
                return Ok(now);
            }
            last = Some(now);
            sleep((at + CALM).min(SETTLES).saturating_sub(began.elapsed()));
        }
    }

    /// Wait until the screen has changed since frame `before` and come to rest.
    fn wait_for_rest(&self, before: u64) -> Result<(), Fault> {
        let mut last = self.engine.frame(OFTEN, Some(before), REACTS, ANYTHING)?;
        // A typed letter changes as little as a blinking cursor does, and more may still come.
        if last.as_ref().is_some_and(|first| first.change < NOTICEABLE) {
            last = self.engine.frame(OFTEN, Some(before), SETTLES, NOTICEABLE)?;
        }
        let began = Instant::now();
        while let Some(frame) = last {
            let left = SETTLES.saturating_sub(began.elapsed());
            last = if left.is_zero() {
                None
            } else {
                self.engine.frame(OFTEN, Some(frame.seq), left.min(CALM), ANYTHING)?
            };
        }
        Ok(())
    }

    /// Places are pixels in a picture, and the engine has to know how large that was.
    fn measure(&self, actions: &mut [Value]) -> Result<(), Fault> {
        let mut screen = None;
        for (at, action) in actions.iter_mut().enumerate().filter(|(_, action)| has_place(action)) {
            let Some(action) = action.as_object_mut() else { continue };
            let size = match action.get("window").and_then(Value::as_u64) {
                Some(window) => lock(&WINDOWS).get(&window).map(|of| of.size),
                None => {
                    if screen.is_none() {
                        screen = self.size_of_the_screen()?;
                    }
                    screen
                }
            };
            let (width, height) = size.ok_or_else(|| Fault::Look(no_place(action), at))?;
            action.extend([("w".to_string(), width.into()), ("h".to_string(), height.into())]);
        }
        Ok(())
    }

    fn size_of_the_screen(&self) -> Result<Option<(u32, u32)>, Fault> {
        if is_shown_the_screen() {
            let shown = self.now(&format!("{FULL}{UNSEEN}"))?;
            return Ok(Some((shown.width, shown.height)));
        }
        Ok(*lock(&PICTURE))
    }

    /// The owner has not switched `act` on. Shows them where, once for each connector.
    fn ask_the_owner(&self, reason: &str) -> String {
        static SHOWN: AtomicBool = AtomicBool::new(false);
        if !SHOWN.load(SeqCst) {
            SHOWN.store(self.engine.open_window().is_ok(), SeqCst);
        }
        let window = if SHOWN.load(SeqCst) {
            "Eyeline's window was opened in their browser"
        } else {
            "They can open Eyeline's window by opening the Eyeline app"
        };
        format!(
            "Nothing was done: {reason}. {window}. Ask them to press \"Let AIs use them\" there, under Mouse and \
             keyboard, and to tell you when it is on. Only they can do that: do not look for another way."
        )
    }

    /// The frame that is there now.
    fn now(&self, view: &str) -> Result<Frame, Fault> {
        self.newest(view, None)?.ok_or_else(|| Fault::Strange("no picture and no reason".into()))
    }

    /// The newest frame, or `None` when nothing is newer than frame `after`.
    fn newest(&self, view: &str, after: Option<u64>) -> Result<Option<Frame>, Fault> {
        if let Some(frame) = self.engine.frame(view, after, Duration::ZERO, 0.0)? {
            return Ok(Some(frame));
        }
        let stats = self.engine.stats()?;
        if let Some(error) = stats["capture_error"].as_str().filter(|e| !e.is_empty()) {
            return Err(Fault::Problem(cannot_capture(error)));
        }
        let Some(after) = after else {
            let wait = "Eyeline is running but no picture has arrived yet. Try again in a few seconds.";
            return Err(Fault::Problem(wait.into()));
        };
        // Frame numbers begin again when the engine restarts, so `after` can be from an earlier run.
        let published = stats["frames_published"].as_u64().unwrap_or(u64::MAX);
        if after > published { self.engine.frame(view, None, Duration::ZERO, 0.0) } else { Ok(None) }
    }

    /// Wait until the screen differs from frame `after` by `min_change`. Returns the new frame, or `None` when
    /// time ran out, and the number of the frame it was compared with: small changes that never stop, such as a
    /// spinner, move that number up.
    fn next_change(
        &self,
        view: &str,
        mut after: u64,
        min_change: f64,
        time: Duration,
    ) -> Result<(Option<Frame>, u64), Fault> {
        let began = Instant::now();
        let min_change = min_change.max(ANYTHING);
        let glance = format!("{view}&{GLANCE}");
        loop {
            // Short turns, so that a cancel, a pause or a lost permission is noticed within a second.
            let turn = time.saturating_sub(began.elapsed()).min(Duration::from_secs(1));
            if let Some(frame) = self.engine.frame(view, Some(after), turn, min_change)? {
                return Ok((Some(frame), after));
            }
            let now = self.newest(&glance, Some(after))?;
            if now.as_ref().is_some_and(|now| now.change >= min_change) {
                return Ok((self.newest(view, Some(after))?, after));
            }
            if began.elapsed() >= time || self.stop.load(SeqCst) {
                return Ok((None, after));
            }
            // The engine compares against its last frames only.
            if let Some(now) = now.filter(|now| now.seq.saturating_sub(after) >= HISTORY as u64 / 2) {
                after = now.seq;
            }
        }
    }
}

impl Seen {
    /// For how long it has looked like this. So many of its tiles may change all the same.
    fn rests(&mut self, now: Vec<u8>, most: usize) -> Duration {
        let changed = now.chunks(8).zip(self.last.chunks(8)).filter(|(now, last)| now != last).count();
        if now.len() != self.last.len() || changed > most {
            (self.last, self.at) = (now, Instant::now());
        }
        self.at.elapsed()
    }
}

/// How one can see that something slow is ready.
struct Slow<'a> {
    app: Option<&'a str>,
    says: Option<&'a str>,
    gone: Option<&'a str>,
    file: Option<&'a str>,
}

impl<'a> Slow<'a> {
    fn from(args: &'a Map<String, Value>) -> Result<Slow<'a>, Fault> {
        let given = |name: &str| args.get(name).and_then(Value::as_str);
        let slow = Slow { app: given("app"), says: given("says"), gone: given("gone"), file: given("file") };
        if slow.app.is_none() && (slow.file.is_none() || slow.says.is_some() || slow.gone.is_some()) {
            return Err(Fault::Problem("tell_me_when needs app, or the file that comes of it.".into()));
        }
        Ok(slow)
    }
}

/// What `tell_me_when` has seen so far.
struct Seen {
    last: Vec<u8>,
    /// Since when it is like this.
    at: Instant,
    was_there: bool,
}

/// `EYELINE_WAITS=1`: the program that runs this connector lets a tool go on in the background, and tells the AI by itself
/// what came of it. A folder: the eye watches itself, and finds there what the AI wants to be told. Everywhere else such a
/// tool would only keep the AI waiting.
/// Whether whoever started this says at once what `act` has done.
pub fn may_tell() -> bool {
    std::env::var_os("EYELINE_TELLS").is_some_and(|set| set == "1")
}

/// `EYELINE_READS=1`: the program that runs this connector puts pictures into files, and the AI needs another step to open one.
/// So what stands in the window comes in words as well.
fn may_read() -> bool {
    std::env::var_os("EYELINE_READS").is_some_and(|set| set == "1")
}

pub fn may_wait_long() -> bool {
    std::env::var_os("EYELINE_WAITS").is_some_and(|set| !set.is_empty())
}

/// Write down for the eye what the AI wants to be told.
fn hand_over(folder: &Path, args: &Map<String, Value>) -> Result<Vec<Value>, Fault> {
    let failed =
        |e: std::io::Error| Fault::Problem(format!("Nobody can watch that now ({e}). Look at it later yourself."));
    let name = random_token().map_err(failed)?;
    // Whoever looks into the folder finds it whole or not at all.
    let (draft, file) = (folder.join(format!("{name}.part")), folder.join(format!("{name}.json")));
    std::fs::create_dir_all(folder).map_err(failed)?;
    std::fs::write(&draft, Value::from(args.clone()).to_string()).map_err(failed)?;
    std::fs::rename(draft, file).map_err(failed)?;
    let says = "Eyeline watches that from now on, and you are told when it is ready. Go on with what comes next. If nothing \
                does, end your answer.";
    Ok(vec![text(says)])
}

/// Whether some program has this file open.
fn is_open(file: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        let mut ask = std::process::Command::new("/usr/sbin/lsof");
        ask.args(["-t", "--"]).arg(file).stdin(std::process::Stdio::null());
        ask.output().is_ok_and(|said| !said.stdout.is_empty())
    }
    #[cfg(windows)]
    {
        // Nobody may have it open beside us, so this fails while somebody has.
        use std::os::windows::fs::OpenOptionsExt;
        const IN_USE: i32 = 32;
        let opened = std::fs::OpenOptions::new().read(true).share_mode(0).open(file);
        opened.is_err_and(|e| e.raw_os_error() == Some(IN_USE))
    }
    #[cfg(target_os = "linux")]
    {
        let Ok(file) = file.canonicalize() else { return false };
        let within =
            |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
        let mut open = within(Path::new("/proc")).flat_map(|process| within(&process.join("fd")).collect::<Vec<_>>());
        open.any(|link| std::fs::read_link(link).is_ok_and(|to| to == file))
    }
}

/// A time as one says it.
fn spell(time: Duration) -> String {
    match time.as_secs() {
        seconds @ 0..100 => format!("{seconds} seconds"),
        seconds => format!("{} minutes", (seconds + 30) / 60),
    }
}

/// Whether an eye runs this connector: it shows the AI the screen itself, or watches for it.
pub fn is_of_the_eye() -> bool {
    is_shown_the_screen() || std::env::var_os("EYELINE_WAITS").is_some_and(|set| !set.is_empty() && set != "1")
}

/// `EYELINE_SEES=1`: the program that runs this connector shows the AI the screen itself, in `FULL` pictures.
pub fn is_shown_the_screen() -> bool {
    std::env::var_os("EYELINE_SEES").is_some_and(|set| set == "1")
}

/// At most `most` of the pictures: the first, the last, and those that leave the shortest gaps between.
fn thinned<T>(mut seen: Vec<(f64, T)>, most: usize) -> Vec<(f64, T)> {
    while seen.len() > most.max(2) {
        // Without picture i there would be a gap from its neighbour before to its neighbour after.
        let gap = |i: &usize| seen[i + 1].0 - seen[i - 1].0;
        let least = (1..seen.len() - 1).min_by(|a, b| gap(a).total_cmp(&gap(b)));
        seen.remove(least.expect("more than two pictures have one between them"));
    }
    seen
}

/// The screen as a script uses it.
struct Walk<'a> {
    eye: &'a Eye<'a>,
    args: &'a Map<String, Value>,
    /// The app that it has opened last.
    went_to: Option<Value>,
    /// With the number of steps that are done.
    order: Order<'a>,
    began: Instant,
    /// What it has read last, to know when an app has answered a step.
    last: Value,
    /// It wanted to look on.
    has_watched: bool,
    /// How it went where a step has pressed what came, and whether one of these was over too early.
    caught: Vec<String>,
    fell_short: bool,
    /// Why the engine did not go on, and in which app.
    stopped: Option<(String, Option<String>)>,
    /// How many stops there had been when it began. An older engine does not say.
    stops: Option<u64>,
}

impl Walk<'_> {
    /// Take these steps, with the app that each of them names. Whoever wants to look on after the last one gets the answer to it.
    fn take(&mut self, steps: &[Value], watch: Option<f64>, picture: Picture) -> Result<Value, No> {
        let mut answer = Value::Null;
        for (i, some) in steps.chunks(MAX_ACTIONS).enumerate() {
            let left = CALL_LIMIT.saturating_sub(self.began.elapsed() + REACTS + SETTLES);
            let watch = watch.filter(|_| (i + 1) * MAX_ACTIONS >= steps.len());
            answer = match self.eye.engine.act(some, Order { watch, ..self.order }, picture, left) {
                Err(Fault::Look(says, did)) => {
                    self.stopped = Some((says.clone(), app_at(some, did)));
                    return Err(No::Over(says));
                }
                Err(Fault::Refused(status, why, did)) => {
                    self.order.before += did;
                    let hint = window_missing(&why, some.get(did));
                    return Err(refused(Fault::Refused(status, why + &hint, did)));
                }
                went => went.map_err(refused)?,
            };
            self.order.before += some.len();
            // Only what it reads itself does the script know.
            let did = answer["did"].as_array().into_iter().flatten();
            self.caught.extend(did.filter_map(|one| Some(one["says"].as_str()?.to_string())));
            self.fell_short |= falls_short(&answer, some);
        }
        Ok(answer)
    }

    /// The user may have said stop, or something new, while nothing of it was in the engine.
    fn is_wanted(&self) -> Result<(), No> {
        let is_stopped = |count| {
            self.eye.engine.halted(Some(task_of(self.args)), Some(count), Duration::ZERO).is_ok_and(|(_, is)| is)
        };
        if self.eye.stop.load(SeqCst) || self.stops.is_some_and(is_stopped) {
            return Err(No::Over(STOPPED.into()));
        }
        Ok(())
    }

    fn ready(&mut self, steps: Vec<Value>) -> Result<Vec<Value>, No> {
        self.is_wanted()?;
        if let Some(why) = held_back(self.args, &steps) {
            return Err(No::Over(why));
        }
        let mut steps = spread(steps, self.args, &mut self.went_to);
        self.eye.measure(&mut steps).map_err(refused)?;
        Ok(steps)
    }
}

impl script::World for Walk<'_> {
    fn act(&mut self, steps: Vec<Value>) -> Result<(), No> {
        let steps = self.ready(steps)?;
        self.take(&steps, None, view_of(None)).map(drop)
    }

    fn watch(&mut self, seconds: f64, app: Option<&str>, steps: Vec<Value>) -> Result<Value, No> {
        self.has_watched = true;
        let steps = self.ready(steps)?;
        let own = app.map(str::to_string).or_else(|| ends_in(&steps));
        let own = own.or_else(|| self.went_to.as_ref()?.as_str().map(str::to_string)).or_else(|| beside(self.args));
        let picture = view_of(own.as_deref());
        let time = time_to_watch(seconds, &steps, self.began).ok_or_else(|| No::Refused(NO_TIME.into()))?;
        let mut changes = if steps.is_empty() {
            self.eye.engine.changes(time, picture, self.order.task).map_err(|fault| refused(not_watched(fault)))?
        } else {
            self.take(&steps, Some(time), picture)?["changes"].take()
        };
        // The script may only print this, and then nobody else says it.
        let mut says = watched(&changes, own.as_deref(), seconds, time);
        says.extend(window_of(&changes).map(in_window));
        // Nothing is done while they speak.
        if changes["early"] == true {
            let says = format!("STOPPED: the script ended here, after {} steps. {says}", self.order.before);
            self.stopped = Some((says.clone(), own));
            return Err(No::Over(says));
        }
        let window = changes["picture"]["window"].take();
        let list = changes["list"].take();
        let list = list.as_array().into_iter().flatten();
        // The words tell what its own steps have changed. Whoever repeats what has flashed would else repeat them too. So each of the
        // others can be pressed as it is.
        let others = list.filter(|one| one["yours"] != true).cloned().map(|mut one| {
            one["window"] = window.clone();
            one
        });
        Ok(json!({"text": says, "changes": others.collect::<Vec<_>>()}))
    }

    fn read(&mut self, app: Option<&str>) -> Result<Value, No> {
        let app = app.map(str::to_string).or_else(|| beside(self.args));
        let began = Instant::now();
        let (before, mut seen) = (std::mem::take(&mut self.last), Value::Null);
        loop {
            self.is_wanted()?;
            let mut now = self.eye.engine.read(app.as_deref(), ANSWER_LIMIT).map_err(refused)?;
            now["elements"].as_array().into_iter().flatten().for_each(rest::heed);
            if let Some(vault) = now["app"].as_str().filter(|app| is_vault(app)) {
                return Err(No::Refused(format!("{vault} {KEEPS_PASSWORDS}")));
            }
            let lines =
                now["texts"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
            now["text"] = lines.into();
            now.as_object_mut().map(|all| (all.remove("texts"), all.remove("picture")));
            // It has changed since the last look and is at rest, or it does not change any more.
            if self.order.before == 0 || began.elapsed() >= SETTLES || (now == seen && now != before) {
                self.last = now.clone();
                return Ok(now);
            }
            seen = now;
            sleep(BLINK.min(SETTLES.saturating_sub(began.elapsed())));
        }
    }
}

/// Why these steps of a script are not taken, if it was held back before and is run only now.
fn held_back(args: &Map<String, Value>, steps: &[Value]) -> Option<String> {
    let step = steps.get(rest::harmless(steps)).filter(|_| args.contains_key(REST))?;
    Some(rest::left_out(step))
}

fn refused(fault: Fault) -> No {
    let why = explain(fault);
    if why.contains(STOPPED) { No::Over(why) } else { No::Refused(why) }
}

fn task_of(args: &Map<String, Value>) -> &str {
    args.get("task").and_then(|task| task["id"].as_str()).unwrap_or_default()
}

/// Whether the AI cannot go on after this refusal before it has seen what is there now.
fn has_to_see(why: &str) -> bool {
    !why.contains(STOPPED) && HAS_TO_SEE.iter().any(|says| why.contains(says))
}

/// What the AI gets of the window of this app, or of the whole screen. The places that it is told are pixels of the same.
fn view_of(app: Option<&str>) -> Picture<'_> {
    if app.is_some() { (WINDOW, app) } else { (FULL, None) }
}

/// For how many of the seconds that are `asked` for one can look on after these steps, so that the AI has its answer in time.
/// None if that is too short to see anything.
fn time_to_watch(asked: f64, steps: &[Value], began: Instant) -> Option<f64> {
    let all = |of: &dyn Fn(&Value) -> Option<f64>| steps.iter().filter_map(of).sum::<f64>();
    let waits = all(&|step| Some(step["ms"].as_f64()? / 1000.0));
    let comes = all(&|step| step["within"].as_f64().filter(|_| step["area"].is_null())).min(COMES);
    // In an area things are pressed as they come, one after the other.
    let catches = all(&|step| (!step["area"].is_null()).then(|| step["within"].as_f64().unwrap_or(CATCHES)));
    let left = CALL_LIMIT.saturating_sub(began.elapsed() + SPARE).as_secs_f64() - waits - comes - catches;
    let time = asked.min(WATCHES).min((left * 10.0).floor() / 10.0);
    (time >= 1.0).then_some(time)
}

/// What was seen in this `time`, in words. The places in it are pixels of the picture that the engine names, and from now on
/// the AI can give them. Without any it still knows nothing of that picture.
fn watched(changes: &Value, app: Option<&str>, asked: f64, time: f64) -> String {
    let Some(says) = changes["says"].as_str() else { return TOO_OLD.into() };
    let of = &changes["picture"];
    let size = |side: &str| of[side].as_u64().and_then(|n| u32::try_from(n).ok());
    if let Some(size) = size("w").zip(size("h")).filter(|_| changes["list"][0].is_object()) {
        match (of["window"].as_u64(), app) {
            (Some(number), Some(app)) => knows(number, app, size),
            _ => *lock(&PICTURE) = Some(size),
        }
    }
    let mut all = says.to_string();
    if changes["early"] == true {
        all += "\nIt ended early, because the user began to speak.";
    } else if time < asked && changes["looks"].is_number() {
        all += &format!("\nThat was {} of the {} s, since one call has no more time.", short(time), short(asked));
    }
    all
}

/// The window in whose picture the places lie that were told, if any were and it is not the whole screen.
fn window_of(changes: &Value) -> Option<u64> {
    changes["picture"]["window"].as_u64().filter(|_| changes["list"][0].is_object())
}

fn in_window(window: u64) -> String {
    format!("\nFor x and y in these lines give window: {window}.")
}

/// These words go into the first part, which says what the picture is. Whoever would have to open a file to see that gets only
/// them.
fn add_watched(parts: &mut Vec<Value>, says: &str, changes: &Value) {
    if may_read() && changes["looks"].is_number() {
        parts.retain(|part| part["type"] != "image");
    }
    let Some(first) = parts.iter_mut().find(|part| part["type"] == "text") else { return parts.push(text(says)) };
    let mut all = format!("{} {says}", first["text"].as_str().unwrap_or_default());
    // Another one may have opened since.
    let other = window_of(changes).filter(|window| !all.contains(&format!("Window {window} of ")));
    all.extend(other.map(in_window));
    first["text"] = all.into();
}

/// Why there is nothing to tell, for whoever asked what changes.
fn not_watched(fault: Fault) -> Fault {
    match fault {
        Fault::Refused(503, why, _) => Fault::Problem(cannot_capture(&why)),
        Fault::Refused(404, ..) => Fault::Problem(TOO_OLD.into()),
        other => other,
    }
}

fn is_vault(app: &str) -> bool {
    VAULTS.iter().any(|vault| app.to_lowercase().contains(vault))
}

/// What a script has printed, at the end of another text.
fn printed(said: &str) -> String {
    if said.is_empty() { String::new() } else { format!("\n{PRINTED}{said}") }
}

/// The words in a window, as the engine reads it. What is typed stands in a field and not among them, and the AI has to see
/// that it has arrived.
fn words_in(now: &Value) -> Option<Value> {
    let app = now["app"].as_str().unwrap_or_default();
    let has_keyboard = |one: &&Value| one["focused"] == true && one["value"].is_string() && one["role"] != "tab";
    let typed = now["elements"].as_array().into_iter().flatten().find(has_keyboard).map(|one| listed(app, &[one]));
    let lines = now["texts"].as_array()?.iter().filter_map(Value::as_str).map(|line| line.trim().to_string());
    words::tell(app, typed.into_iter().chain(lines).filter(|line| !line.is_empty()).collect()).map(text)
}

/// What can be pressed in it, what belongs to a page before the browser around that.
fn controls_in(now: &Value) -> Option<Value> {
    let is_one = |one: &&Value| one["enabled"] != false && one["label"].as_str().is_some_and(|label| !label.is_empty());
    let mut all: Vec<Value> = now["elements"].as_array()?.iter().filter(is_one).cloned().collect();
    // What it does may stand at the end of a long name.
    all.iter().for_each(rest::heed);
    all.sort_by_key(|one| one["page"] != true);
    for one in all.iter_mut().filter_map(Value::as_object_mut) {
        // Whoever types one that a menu does not have is told all that it has.
        one.remove("choices");
        let name: String = one["label"].as_str().unwrap_or_default().chars().take(NAME).collect();
        one.insert("label".into(), name.into());
    }
    let app = now["app"].as_str().unwrap_or_default();
    let all: Vec<&Value> = all.iter().collect();
    (!all.is_empty()).then(|| text(format!("What can be pressed there: {}.", listed(app, &all))))
}

/// The AI knows these controls of `app` from now on.
fn told_of<'a>(app: &str, all: impl IntoIterator<Item = &'a Value>) {
    for one in all {
        lock(&LISTED).extend(one["id"].as_u64().map(|number| (number, app.into())));
        rest::heed(one);
    }
}

/// These controls in one line, the first of them only.
fn listed(app: &str, all: &[&Value]) -> String {
    told_of(app, all.iter().copied());
    let says: Vec<String> = all.iter().take(FILLS).map(|one| line(one)).collect();
    let more = all.len().saturating_sub(FILLS);
    let more = if more > 0 { format!(" | and {more} more, which elements lists") } else { String::new() };
    says.join(" | ") + &more
}

/// What there is to tell besides the picture: how many steps the script that these are from has taken before them, what it
/// has printed, and what is said to the person once they have worked.
#[derive(Clone, Copy, Default)]
struct Told<'a> {
    taken: usize,
    /// How it went where one of them has pressed what came, and whether that was over too early.
    caught: &'a str,
    fell_short: bool,
    said: &'a str,
    done: Option<&'a str>,
    /// The script has looked on, so the AI reads first what came of it.
    has_watched: bool,
    /// The app to look at after them, where it is said that it is another one.
    looks_in: Option<&'a str>,
}

impl Told<'_> {
    fn parts(&self) -> Vec<Value> {
        let caught = if self.caught.is_empty() { String::new() } else { format!(" {}", self.caught) };
        let taken =
            (self.taken > 0).then(|| text(format!("Steps taken by the script before: {}.{caught}", self.taken)));
        // It may come from a page, so it never begins a part of its own.
        let said = (!self.said.is_empty()).then(|| text(format!("{PRINTED}{}", self.said)));
        taken.into_iter().chain(said).collect()
    }
}

fn claims(says: &str) -> bool {
    let says = says.to_lowercase();
    let words = says.split(|c: char| !c.is_alphanumeric()).collect::<Vec<_>>();
    // "Opened the trash." and "Opened your saved posts." only name a place, unless something else was done too.
    let only_opened = words[0] == "opened"
        && !words.contains(&"and")
        && !says.trim_end_matches(['.', '!']).contains(['.', '!', ',', ';', ':']);
    !only_opened && words.iter().any(|word| CLAIMS.contains(word))
}

/// What the AI wants to be said when its steps have worked. The eye says it as soon as it reads this.
fn tell(says: &str, has_worked: bool) -> Value {
    if !has_worked {
        return text("They have not been told anything yet: nothing shows that the last step worked.");
    }
    text(format!(
        "{TOLD}{} Do not say it again: if this shows that it worked and nothing of their order is left, your whole answer is \
         (nothing). Else go on or put it right.",
        json!(says)
    ))
}

/// Keep the steps from this one on, which were not done, unless they do not fit as they are, or have their places from another picture than
/// the AI has now. How many of them it can have done. Those at the end of a script are as plain as any others: it has worked them out
/// already, and to write it again takes the AI longest of all.
fn keep(args: &Map<String, Value>, all: &[Value], from: usize, fits: bool) -> usize {
    let mut steps = all.get(from..).unwrap_or_default().to_vec();
    if steps.is_empty() {
        return 0;
    }
    if let Some(step) = rest::closing(all).and_then(|at| steps.get_mut(at.checked_sub(from)?)) {
        step[rest::SENDS] = true.into();
    }
    let (shown, now) = (*lock(&SHOWN), rest::now());
    let mut of = steps.iter().filter(|step| has_place(step)).filter_map(|step| step["window"].as_u64());
    let is_elsewhere = of.any(|window| shown != Some(window)) || !is_as_before(&steps, now);
    if !fits || is_elsewhere {
        rest::nothing(task_of(args));
        return 0;
    }
    let mut left = args.clone();
    left.retain(|name, _| ["done", "watch"].contains(&name.as_str()));
    left.insert("actions".into(), steps.into());
    rest::keep(task_of(args), Rest { args: left, at: now })
}

/// How the AI goes on with so many steps that were kept: from where it was stopped, behind the one that was refused, or if they
/// want it to.
fn going_on(steps: usize) -> Option<String> {
    kept(steps, "left", "If you see that nothing is wrong, act with only rest: true does them.")
}

fn with_it(steps: usize) -> Option<String> {
    kept(steps, "after it", "Give it put right and rest: true in one act, which then does them too.")
}

fn if_wanted(steps: usize) -> Option<String> {
    kept(steps, "left", "If they then want you to go on, act with rest: true does them.")
}

fn kept(steps: usize, which: &str, how: &str) -> Option<String> {
    let many = if steps == 1 { "step" } else { "steps" };
    (steps > 0).then(|| format!("Kept: the {steps} {many} {which}. {how}"))
}

/// At the end of the last text, but not as if a script had printed it.
fn add(parts: &mut Vec<Value>, says: &str) {
    match parts.iter_mut().rfind(|part| part["type"] == "text") {
        Some(last) => {
            let before = last["text"].as_str().unwrap_or_default();
            let apart = if before.contains(PRINTED) { '\n' } else { ' ' };
            last["text"] = format!("{before}{apart}{says}").into();
        }
        None => parts.push(text(says)),
    }
}

/// Whether this was a single press at a place, the third in a row at another one.
fn is_worth_a_word(args: &Map<String, Value>, before: &mut OneByOne) -> bool {
    let steps = args.get("actions").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let mut steps = steps.iter().filter(|step| step["type"] != "wait");
    let single = steps.next().filter(|step| steps.next().is_none() && step["type"] == "click" && step["x"].is_number());
    // Whoever says that it is done has nothing more to press.
    let Some(step) = single.filter(|_| !args.contains_key("done")) else {
        *before = OneByOne { at: None, many: 0 };
        return false;
    };
    let of = |name: &str| step.get(name).or(args.get(name)).cloned().unwrap_or_default();
    let at = [of("app"), of("window"), of("x"), of("y")];
    let is_next = before.at.as_ref().is_some_and(|last| last[..2] == at[..2] && last[2..] != at[2..]);
    *before = OneByOne { at: Some(at), many: if is_next { before.many + 1 } else { 1 } };
    before.many.is_multiple_of(SINGLE)
}

/// What was left out stands at the beginning, unless they were stopped before that. By STOPPED the eye knows that it must not
/// keep all of these steps in mind as done.
fn left_out(parts: &mut Vec<Value>, says: &str) {
    match parts.iter_mut().find(|part| part["type"] == "text") {
        Some(first) if !first["text"].as_str().is_some_and(|now| now.starts_with("STOPPED")) => {
            first["text"] = format!("STOPPED: {says} {}", first["text"].as_str().unwrap_or_default()).into();
        }
        _ => parts.push(text(says)),
    }
}

/// Only `tell` says that they have been told. Some programs make one text of all parts, and there a line of a page would look the same.
fn says_nothing_else(part: &mut Value) {
    if let Some(words) = part["text"].as_str().filter(|words| !words.starts_with(TOLD) && words.contains(TOLD)) {
        part["text"] = words.replace(TOLD, "It says there: they have just been told ").into();
    }
}

/// Whether the last of these actions, without a wait after it, was seen to work, and each that presses what comes had enough.
fn is_proved(answer: &Value, actions: &[Value]) -> bool {
    let last = actions.iter().rposition(|action| action["type"] != "wait");
    last.is_some_and(|last| answer["did"][last]["result"] == "done") && !falls_short(answer, actions)
}

/// Whether one of these that presses what comes was over before that were as many as it was asked for.
fn falls_short(answer: &Value, actions: &[Value]) -> bool {
    let is_short = |(at, action): (usize, &Value)| !action["area"].is_null() && answer["did"][at]["result"] != "done";
    actions.iter().enumerate().any(is_short)
}

/// Whether every action was seen to work, none took the user's mouse, and none did several things of which it tells.
fn is_plain(answer: &Value) -> bool {
    let is_quiet = |one: &Value| one["result"] == "done" && one["by"] != "mouse" && one["says"].is_null();
    answer["did"].as_array().is_some_and(|did| did.iter().all(is_quiet))
}

/// The actions of `act`, each with the app and the window that are meant when it names none: those beside them, or the app
/// that a step before it has opened. `went_to` keeps that one.
fn spread(mut actions: Vec<Value>, args: &Map<String, Value>, went_to: &mut Option<Value>) -> Vec<Value> {
    for action in actions.iter_mut().filter_map(Value::as_object_mut) {
        action.retain(|_, value| !value.is_null());
        if let Some(app) = meant::opened(action) {
            action.remove("name");
            action.extend([("type".to_string(), "open_app".into()), ("app".to_string(), app)]);
        }
        let mut app = action.get("app").cloned().or_else(|| app_of_window(action));
        if action.get("type").is_some_and(|kind| kind == "open_app" || kind == "open") {
            // What opens in no app that is named is not for the one before.
            *went_to = app.clone();
        }
        app = app.or_else(|| went_to.clone()).or_else(|| args.get("app").cloned());
        if let Some(app) = app {
            action.insert("app".into(), app);
        }
        // The window is one of that app, and says nothing about another.
        if let Some(beside) = args.get("window")
            && args.get("app").is_none_or(|app| action.get("app") == Some(app))
        {
            action.entry("window").or_insert_with(|| beside.clone());
            if let (None, Some(app)) = (action.get("app"), app_of_window(action)) {
                action.insert("app".into(), app);
            }
        }
    }
    actions
}

/// The app that is meant beside the steps, or by one that only looks, also if it gives no more than the number of a window.
fn beside(args: &Map<String, Value>) -> Option<String> {
    args.get("app").cloned().or_else(|| app_of_window(args))?.as_str().map(str::to_string)
}

/// Whose window it is that this action names, if the AI has got a picture of it.
fn app_of_window(action: &Map<String, Value>) -> Option<Value> {
    lock(&WINDOWS).get(&action.get("window")?.as_u64()?).map(|of| of.app.clone().into())
}

/// After `why`, for a place at which another app covers the one that is meant: how to name the picture that it is from. If
/// there was none, it comes with the refusal, but not to an AI that gets pictures as files.
fn window_missing(why: &str, step: Option<&Value>) -> String {
    let step = step.filter(|step| why.contains(COVERED) && step["window"].is_null());
    let Some(app) = step.and_then(|step| step["app"].as_str()) else { return String::new() };
    match lock(&WINDOWS).iter().rfind(|(_, of)| of.app.eq_ignore_ascii_case(app)) {
        Some((number, _)) => format!(". If x and y are from the picture of {app}'s window, give window: {number} too."),
        None if may_read() => format!(". {}", way_to(Some(app))),
        None => String::new(),
    }
}

/// x and y are from no picture that the AI has had.
fn no_place(action: &Map<String, Value>) -> String {
    let app = action.get("app").and_then(Value::as_str);
    if may_read() { format!("{NO_PLACE}. {}", way_to(app)) } else { NO_PLACE.into() }
}

/// How to come by a picture in which one can give a place.
fn way_to(app: Option<&str>) -> String {
    app.map_or_else(
        || "Call look first, for one window with app.".into(),
        |app| format!("For a place in {app}, look with app: {app:?} and give the number of its window with x and y."),
    )
}

/// The app behind the user's, if any, in which this action happens.
fn app_of(action: &Value) -> Option<String> {
    let named = action["app"].as_str().map(str::to_string);
    named.or_else(|| lock(&LISTED).get(&action["element"].as_u64()?).cloned())
}

/// The app in which these actions end. A wait, a key or a text that names nothing goes to the app of the one before it.
fn ends_in(actions: &[Value]) -> Option<String> {
    let goes_on = |action: &&Value| {
        ["app", "element", "name", "x", "from", "area", "url", "path"].iter().all(|one| action[*one].is_null())
    };
    app_of(actions.iter().rev().find(|action| !goes_on(action))?)
}

/// The wait that belongs after these actions if they end with something that opens, unless they wait long enough already.
fn opens(actions: &[Value]) -> Option<Value> {
    let last = actions.last().filter(|last| last["type"] == "open" || last["type"] == "open_app")?;
    let waits: u64 = actions.iter().filter_map(|action| action["ms"].as_u64()).sum();
    let mut wait = json!({"type": "wait", "ms": OPENS});
    if let Some(app) = last.get("app") {
        wait["app"] = app.clone();
    }
    (actions.len() < MAX_ACTIONS && waits + OPENS <= WAITS).then_some(wait)
}

/// The app of the action at which the engine stopped, after so many were done.
fn app_at(actions: &[Value], did: usize) -> Option<String> {
    actions.get(did).or(actions.last()).and_then(app_of)
}

/// How the actions went, in few words. The last one may be a wait of ours, of which the AI knows nothing.
fn outcome(answer: &Value, is_ours: bool) -> String {
    let did = answer["did"].as_array().map_or(&[][..], Vec::as_slice);
    let did = &did[..did.len().saturating_sub(usize::from(is_ours))];
    let count = |key: &str, word: &str| did.iter().filter(|one| one[key] == word).count();
    let (done, sent, mouse) = (count("result", "done"), count("result", "sent"), count("by", "mouse"));
    let mut says = Vec::new();
    if done > 0 {
        says.push(format!("Done: {done}."));
    }
    if sent > 0 {
        says.push(format!("Sent, so see whether it worked: {sent}."));
    }
    if mouse > 0 {
        says.push(format!("With the user's mouse: {mouse}."));
    }
    // One that did several things by itself tells of them.
    says.extend(did.iter().filter_map(|one| Some(one["says"].as_str()?.to_string())));
    says.join(" ")
}

/// One control as the AI reads it, such as `17 button "Archive"`.
fn line(element: &Value) -> String {
    let (role, value) = (element["role"].as_str().unwrap_or_default(), element["value"].as_str());
    let mut says = format!("{} {role} {}", element["id"], element["label"]);
    match (role, value) {
        ("checkbox" | "radio", Some("1")) => says += ", on",
        ("checkbox" | "radio", Some("0")) => says += ", off",
        ("field" | "combobox" | "menu" | "slider" | "stepper", Some(value)) => says += &format!(" holds {value:?}"),
        _ => {}
    }
    let choices: Vec<&str> = element["choices"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !choices.is_empty() {
        says += &format!(", type one of: {}", choices.join(" | "));
    }
    if element["focused"] == true {
        says += if role == "tab" { ", selected" } else { ", has the keyboard" };
    }
    if element["enabled"] == false {
        says += ", greyed out";
    }
    says
}

/// From now on the AI can give places in the picture of this window.
fn knows(number: u64, app: &str, size: (u32, u32)) {
    let mut windows = lock(&WINDOWS);
    let since = windows.get(&number).filter(|of| of.size == size).map(|of| of.since);
    windows.insert(number, Of { app: app.into(), size, since: since.unwrap_or_else(rest::now) });
}

/// The window of an app, as the AI gets it, and how it can name places in it from now on.
fn shown(app: &str, window: &Window) -> Vec<Value> {
    let (number, width, height) = (window.number, window.width, window.height);
    knows(number, app, (width, height));
    *lock(&SHOWN) = Some(number);
    let says = format!("Window {number} of {app}, {width}x{height}. For x and y in it give window: {number} too.");
    vec![jpeg(&window.jpeg), text(says)]
}

fn picture(frame: &Frame, after: Option<u64>) -> Vec<Value> {
    *lock(&PICTURE) = Some((frame.width, frame.height));
    if is_of_the_eye() {
        // It is shown the screen whenever that has changed, and never asks for what came after a frame.
        return vec![image(frame), text(format!("The whole screen, {}x{}.", frame.width, frame.height))];
    }
    let mut says = format!("Frame {}, {}x{} pixels.", frame.seq, frame.width, frame.height);
    if let Some(after) = after.filter(|after| *after <= frame.seq) {
        says += &if frame.change >= 1.0 && frame.seq - after >= HISTORY as u64 {
            format!(" The screen changed since frame {after}, too long ago to say how much.")
        } else {
            format!(" {} of the screen changed since frame {after}.", percent(frame.change))
        };
    }
    says += &format!(" Pass after={} in your next call.", frame.seq);
    vec![image(frame), text(says)]
}

fn image(frame: &Frame) -> Value {
    jpeg(&frame.jpeg)
}

fn jpeg(picture: &[u8]) -> Value {
    json!({"type": "image", "data": BASE64.encode(picture), "mimeType": "image/jpeg"})
}

fn text(words: impl Into<String>) -> Value {
    json!({"type": "text", "text": words.into()})
}

fn percent(share: f64) -> String {
    format!("{}%", short(100.0 * share))
}

/// A number with three digits that count.
fn short(n: f64) -> String {
    let decimals = if n > 0.0 { (2.0 - n.log10().floor()).clamp(0.0, 6.0) as usize } else { 0 };
    let written = format!("{n:.decimals$}");
    if decimals > 0 { written.trim_end_matches('0').trim_end_matches('.').into() } else { written }
}

fn cannot_capture(error: &str) -> String {
    let fix = if cfg!(target_os = "macos") {
        "On a Mac this is usually the Screen Recording permission. Open System Settings, Privacy & Security, Screen & \
         System Audio Recording, turn on Eyeline, then quit Eyeline and open it again. "
    } else {
        ""
    };
    format!("Eyeline is running but cannot see the screen. {fix}It reports: {error}")
}

fn explain(fault: Fault) -> String {
    match fault {
        Fault::Problem(words) => words,
        Fault::Refused(423, reason, _) => format!(
            "No picture: {}. Only the owner can resume it, so do not look for another way to see the screen.",
            if reason.is_empty() { "eyeline is paused by its owner" } else { &reason }
        ),
        Fault::Refused(401, ..) => {
            "Eyeline is running but does not accept this connector's token. Set EYELINE_TOKEN to \
                                   the token Eyeline was started with, or quit Eyeline and try again."
                .into()
        }
        Fault::Refused(status, reason, did) => {
            let before = if did > 0 { format!(" {BEFORE_IT}: {did}.") } else { String::new() };
            let says = match status {
                _ if reason.starts_with(STOPPED) => String::new(),
                400 | 409 => NOT_DONE.into(),
                _ => format!("Eyeline could not do that ({status}): "),
            };
            let end = if before.is_empty() || reason.ends_with('.') { "" } else { "." };
            says + &reason + end + &before
        }
        Fault::Look(says, _) => says,
        Fault::Silent => "Eyeline stopped answering. Use the tool again to start it.".into(),
        Fault::Strange(what) => {
            format!("The answer was not one Eyeline gives ({what}). Another program may be using that port.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short_and_say_what_counts() {
        let cases =
            [(0.0, "0"), (0.2, "0.2"), (3.0, "3"), (0.347, "0.347"), (12.34, "12.3"), (100.0, "100"), (20.0, "20")];
        for (n, written) in cases {
            assert_eq!(short(n), written);
        }
    }

    /// Thirty targets in thirty calls.
    #[test]
    fn whoever_presses_one_after_the_other_hears_how_to_press_them_all() {
        let mut before = OneByOne { at: None, many: 0 };
        let mut press = |x: u64, more: Value| {
            let mut args =
                json!({"app": "Games", "actions": [{"type": "click", "x": x, "y": 9}, {"type": "wait", "ms": 9}]});
            args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            is_worth_a_word(args.as_object().unwrap(), &mut before)
        };
        let none = || json!({});
        assert_eq!([1, 2, 3, 4, 5, 6, 7].map(|x| press(x, none())), [false, false, true, false, false, true, false]);
        // Something else in between, the same place, another window, or the last one.
        for other in [json!({"actions": [{"type": "key", "key": "a"}]}), json!({"window": 4}), json!({"done": "Done."})]
        {
            assert_eq!([press(1, none()), press(2, other), press(3, none())], [false; 3]);
        }
        assert_eq!([5, 5, 5, 6].map(|x| press(x, none())), [false; 4]);
        let area = json!({"actions": [{"type": "click", "area": [0, 0, 9, 9], "times": 3}]});
        assert_eq!([1, 2, 3].map(|_| press(1, area.clone())), [false; 3]);
    }

    #[test]
    fn a_place_that_was_opened_is_no_claim() {
        assert!(!["Opened the trash.", "Opened your saved posts", "Opened the order.", ""].into_iter().any(claims));
        let done = [
            "Opened it and deleted both.",
            "Opened the chat. Sent!",
            "Opened it, sent.",
            "It is in the trash.",
            "Deleted.",
        ];
        assert!(done.into_iter().all(claims));
    }

    #[test]
    fn a_control_is_one_short_line() {
        let says = |role: &str, value: Value, focused: bool, enabled: bool| {
            line(
                &json!({"id": 17, "role": role, "label": "To \"me\"", "value": value, "focused": focused, "enabled": enabled}),
            )
        };
        assert_eq!(says("button", Value::Null, false, true), r#"17 button "To \"me\"""#);
        assert_eq!(says("field", json!("a\nb"), true, true), r#"17 field "To \"me\"" holds "a\nb", has the keyboard"#);
        assert_eq!(says("tab", json!("1"), true, true), r#"17 tab "To \"me\"", selected"#);
        assert_eq!(says("checkbox", json!("1"), false, false), r#"17 checkbox "To \"me\"", on, greyed out"#);
    }

    #[test]
    fn the_outcome_names_what_is_not_proven_and_what_took_the_mouse() {
        let did = |all: &[(&str, &str)]| {
            outcome(
                &json!({"did": all.iter().map(|(by, how)| json!({"by": by, "result": how})).collect::<Vec<_>>()}),
                false,
            )
        };
        assert_eq!(did(&[("background", "done"); 2]), "Done: 2.");
        let mixed = did(&[("background", "done"), ("mouse", "sent")]);
        assert_eq!(mixed, "Done: 1. Sent, so see whether it worked: 1. With the user's mouse: 1.");
        let many = json!({"did": [{"by": "background", "result": "done", "says": "Pressed 3 of 5."}]});
        assert_eq!(outcome(&many, false), "Done: 1. Pressed 3 of 5.");
    }

    #[test]
    fn the_kept_pictures_are_the_first_the_last_and_the_ones_that_leave_no_long_gap() {
        let seen = |times: &[f64]| times.iter().map(|t| (*t, ())).collect::<Vec<_>>();
        let kept = |times: &[f64], most| thinned(seen(times), most).iter().map(|(t, ())| *t).collect::<Vec<_>>();
        assert_eq!(kept(&[0.0, 0.1, 0.2, 0.3, 4.0, 5.0], 4), [0.0, 0.3, 4.0, 5.0]);
        assert_eq!(kept(&[0.0, 1.0], 6), [0.0, 1.0]);
        assert_eq!(kept(&[0.0, 1.0, 2.0], 0), [0.0, 2.0]);
    }

    #[test]
    fn a_window_rests_since_it_changed_last_and_a_blinking_cursor_is_no_change() {
        let ago = |seconds| Instant::now().checked_sub(Duration::from_secs(seconds)).unwrap();
        let mut seen = Seen { last: vec![0; 32], at: ago(70), was_there: false };
        let tiles = |changed: usize| (0..32).map(|i| u8::from(i / 8 < changed)).collect::<Vec<_>>();
        assert!(
            seen.rests(tiles(0), 1) >= Duration::from_secs(70) && seen.rests(tiles(1), 1) >= Duration::from_secs(70)
        );
        assert!(seen.rests(tiles(2), 1) < Duration::from_secs(1));
        seen.at = ago(9);
        assert!(seen.rests(tiles(3), 0) < Duration::from_secs(1), "of a file every byte counts");
    }

    #[test]
    fn a_watch_ends_when_the_user_stops_its_task_and_the_one_of_another_task_goes_on() {
        let (app, addr) = crate::input::tests::served("halt-watch");
        let (stop, file) = (AtomicBool::new(false), "/no/such/file/will/ever/come");
        let watch = |task: Option<&str>| {
            let eye = Eye { engine: Engine::at(addr.port(), "client-token", "eye-1", &stop), stop: &stop };
            let slow = Slow { app: None, says: None, gone: None, file: Some(file) };
            (eye.tell_me_when(&slow, Duration::from_secs(20), task), Instant::now())
        };
        std::thread::scope(|scope| {
            let own = scope.spawn(|| watch(Some("a")));
            let others = [scope.spawn(|| watch(Some("b"))), scope.spawn(|| watch(None))];
            sleep(Duration::from_millis(300));
            let since = Instant::now();
            app.input.halt(Some("a"));
            let (told, at) = own.join().unwrap();
            assert_eq!(explain(told.unwrap_err()), STOPPED);
            println!("the watch ended {:?} after the stop", at - since);
            assert!(at - since < Duration::from_millis(150));
            assert_eq!(explain(watch(Some("a")).0.unwrap_err()), STOPPED, "nor does a new one begin");
            // A plain stop is for the conversation. They still want to hear when the video is ready.
            app.input.halt(Some(""));
            sleep(Duration::from_millis(100));
            assert!(others.iter().all(|other| !other.is_finished()));
            app.input.halt(None);
            for other in others {
                assert_eq!(explain(other.join().unwrap().0.unwrap_err()), STOPPED);
            }
        });
    }

    /// The engine with a made-up screen: a second after a press in Games a square of the board lights up, each time another one.
    #[test]
    fn what_flashed_is_told_where_the_next_click_finds_it() {
        use crate::capture::rig::show;
        use crate::changes::tests::{HALF, Page, SCREEN, middle, square};
        use crate::input::driver::{DESKTOP, desktop};
        use crate::quiet::{Facts, Rect, desk::Part};
        let _one_at_a_time = desktop(&[("Games", 0..2020)]);
        let frame = Rect { x: 700.0, y: 100.0, w: 700.0, h: 500.0 };
        let facts = Facts { role: "AXWindow".into(), label: "Board".into(), frame, ..Facts::default() };
        lock(&DESKTOP).parts = vec![Part::default(), Part { pid: 1, facts, ..Part::default() }];
        let presses = || lock(&DESKTOP).got.iter().filter(|got| got.contains("Left press")).count();
        let (app, addr) = crate::input::tests::served("mcp-watch");
        let (times, lit) = (Mutex::new(Vec::<u32>::new()), std::sync::Arc::new(Mutex::new(Vec::new())));
        let told = lit.clone();
        let shows = move |ms: u32| {
            let mut times = lock(&times);
            while times.len() < presses() {
                times.push(ms);
            }
            let nth = times.iter().rposition(|then| (500..800).contains(&(ms - then)));
            nth.map(|nth| [5, 0, 7][nth % 3])
        };
        let _rig = show((&app.hub, &app.settings), (HALF, SCREEN), shows, move |which: &Option<usize>, raw| {
            let mut now = Page::squares();
            if let Some(which) = *which {
                now.put(square(which), [255; 3]);
                lock(&told).push(which);
            }
            *raw = now.raw;
        });
        let stop = AtomicBool::new(false);
        let eye = Eye { engine: Engine::at(addr.port(), "client-token", "eye-1", &stop), stop: &stop };
        // As an act does that names no app.
        eye.now(OFTEN).unwrap();
        for of in [Some("Games"), None] {
            let (task, began) = (None, Instant::now());
            let order =
                Order { task, before: 0, more: false, tells: false, claims: false, loads: false, watch: Some(1.5) };
            // Once by looking on alone, and then with an act that presses first.
            let still = eye.engine.changes(1.0, view_of(of), None).unwrap();
            assert!(watched(&still, of, 1.0, 1.0).ends_with(STILL), "{still}");
            lock(&lit).clear();
            let of_it = |what: &str| &still["picture"][what];
            let start = json!({"type": "click", "x": 5, "y": 5, "w": of_it("w"), "h": of_it("h"), "window": of_it("window"), "app": "Games"});
            let steps = spread(vec![start], &Map::new(), &mut None);
            let answer = eye.engine.act(&steps, order, view_of(of), CALL_LIMIT).unwrap();
            let says = watched(&answer["changes"], of, 1.5, time_to_watch(1.5, &steps, began).unwrap());
            let (_, place) = says.split_once(" at ").unwrap_or_else(|| panic!("{says}"));
            assert!(place.contains(" turned white for 0."), "{says}");
            let place: Vec<f64> = place.split([',', ' ']).filter_map(|n| n.parse().ok()).take(2).collect();
            // Now it is pressed as the AI has read it.
            let window = &answer["changes"]["picture"]["window"];
            let press = json!({"type": "click", "x": place[0], "y": place[1], "app": "Games", "window": window});
            let mut steps = spread(vec![press], &Map::new(), &mut None);
            eye.measure(&mut steps).unwrap();
            let then = Instant::now();
            eye.engine.act(&steps, Order { watch: None, ..order }, view_of(of), CALL_LIMIT).unwrap();
            let at = app.input.hand.went(("eye-1", ""), then).last().unwrap().at;
            let wanted = middle(square(lock(&lit)[0]));
            assert!((at.0 - wanted.0).abs() < 3.0 && (at.1 - wanted.1).abs() < 3.0, "{at:?}, not {wanted:?}: {says}");
            sleep(Duration::from_millis(900));
        }
        // A whole call that names no app. The square is dark again when it is over, and what it did is told all the same.
        let args = json!({"actions": [{"type": "click", "x": 5, "y": 5}], "watch": 1.5});
        let parts = eye.act_out(args.as_object().unwrap(), Instant::now()).unwrap();
        let says: Vec<_> = parts.iter().filter_map(|part| part["text"].as_str()).collect();
        assert!(says.len() == 1 && says[0].contains(" turned white for 0."), "{says:?}");
    }

    /// The engine with a made-up window that the AI has seen. After a key something large opens in it, and goes again or stays, or
    /// the user begins to speak. Nothing here asks for a picture of the window, since only the system could give it.
    #[test]
    fn a_script_presses_where_something_flashed_and_not_what_has_opened_and_was_never_seen() {
        use crate::capture::rig::show;
        use crate::changes::tests::{HALF, Page, SCREEN};
        use crate::hub::{Frame as Shot, ScreenGeom};
        use crate::input::Of;
        use crate::input::driver::{Board, DESKTOP, desktop};
        use crate::quiet::{Facts, Rect, desk::Part};
        let _one_at_a_time = desktop(&[("Games", 0..2020)]);
        let frame = Rect { x: 80.0, y: 40.0, w: 400.0, h: 400.0 };
        let facts = Facts { role: "AXWindow".into(), label: "Board".into(), frame, focused: true, ..Facts::default() };
        lock(&DESKTOP).parts = vec![Part::default(), Part { pid: 1, facts, ..Part::default() }];
        let (app, addr) = crate::input::tests::served("mcp-script-watch");
        let open = |message| Board { message, ..Board::default() };
        let is_open = |_| lock(&DESKTOP).board.as_ref().is_some_and(|board| board.message);
        // As large as the message on the board, and in the same place.
        let _rig = show((&app.hub, &app.settings), (HALF, SCREEN), is_open, |is_open: &bool, raw| {
            let page = Page::plain([20, 30, 90]);
            *raw = if *is_open { page.with((200, 60, 240, 240), [255; 3]).raw } else { page.raw };
        });
        let stop = AtomicBool::new(false);
        let eye = Eye { engine: Engine::at(addr.port(), "client-token", "eye-1", &stop), stop: &stop };
        for (stays, speaks) in [(false, false), (true, false), (false, true)] {
            let heard = app.clone();
            let turns = move |after: u64, is_open: bool| {
                sleep(Duration::from_millis(after));
                lock(&DESKTOP).board = Some(open(is_open));
            };
            let mut now = lock(&DESKTOP);
            (now.board, now.got) = (Some(open(false)), Vec::new());
            now.next = Some(Box::new(move |_| {
                std::thread::spawn(move || {
                    turns(300, true);
                    if !stays {
                        turns(400, false);
                    }
                    if speaks {
                        heard.hub.changes.hears_them();
                    }
                });
            }));
            drop(now);
            let screen = ScreenGeom { x: 80, y: 40, width: 400, height: 400 };
            let (rgba, tiles) = (open(false).picture(screen, (400, 400)), std::sync::Arc::from([]));
            let seen = Shot { seq: 0, width: 400, height: 400, rgba, tiles, screen };
            app.input.shown("eye-1", Of::Window { number: 1, pid: 1 }, &seen);
            let (args, began) = (json!({"app": "Games"}), Instant::now());
            let mut walk = Walk {
                eye: &eye,
                args: args.as_object().unwrap(),
                went_to: None,
                order: Order {
                    task: None,
                    before: 0,
                    more: true,
                    tells: false,
                    claims: false,
                    loads: false,
                    watch: None,
                },
                began,
                last: Value::Null,
                has_watched: false,
                caught: Vec::new(),
                fell_short: false,
                stopped: None,
                stops: eye.engine.halted(Some(""), None, Duration::ZERO).ok().map(|(count, _)| count),
            };
            let code = "key('escape'); const seen = watch(2.5); print(seen.text); click(seen.changes[0]); read()";
            let done = script::run(code, CALL_LIMIT, &mut walk);
            let said = done.map(|done| done.said).unwrap_or_else(|broken| broken.said);
            let got = lock(&DESKTOP).got.clone();
            let has_pressed = got.iter().any(|got| got.contains("Left press"));
            let stopped = walk.stopped.map(|(says, _)| says).unwrap_or_default();
            assert_eq!(has_pressed, !stays && !speaks, "{got:?} {stopped}");
            let says = if speaks { &stopped } else { &said };
            assert!(says.contains(": A at 240, 140 ") && says.contains("stays so") == stays, "{says}");
            let why =
                if speaks { "STOPPED: the script ended here, after 1 steps." } else { "STOPPED before step 2 of 2" };
            assert_eq!(stopped.starts_with(why), stays || speaks, "{stopped}");
            if has_pressed {
                assert_eq!(app.input.hand.went(("eye-1", ""), began).last().unwrap().at, (320.0, 180.0));
            }
        }
    }

    /// Whoever orders something else stops the old work and allows the new at once. A script is often between two steps just then.
    #[test]
    fn a_script_ends_when_they_order_something_else_also_between_two_steps() {
        use crate::input::driver::{DESKTOP, desktop};
        use crate::quiet::{Facts, Rect, desk::Part};
        for code in [
            "for (let i = 0; i < 12; i++) { key('a'); wait(100); read('Games') }",
            "for (let i = 0; i < 12; i++) { try { key('a'); wait(100); read('Games') } catch (e) { print('caught') } }",
        ] {
            for round in 0..4 {
                let _one_at_a_time = desktop(&[("Games", 0..2020)]);
                let frame = Rect { x: 80.0, y: 40.0, w: 400.0, h: 400.0 };
                let facts =
                    Facts { role: "AXWindow".into(), label: "Board".into(), frame, focused: true, ..Facts::default() };
                lock(&DESKTOP).parts = vec![Part::default(), Part { pid: 1, facts, ..Part::default() }];
                let (app, addr) = crate::input::tests::served("script-broken-off");
                let stop = AtomicBool::new(false);
                let eye = Eye { engine: Engine::at(addr.port(), "client-token", "eye-1", &stop), stop: &stop };
                let args = json!({"app": "Games"});
                let mut walk = Walk {
                    eye: &eye,
                    args: args.as_object().unwrap(),
                    went_to: None,
                    order: Order {
                        task: None,
                        before: 0,
                        more: true,
                        tells: false,
                        claims: false,
                        loads: false,
                        watch: None,
                    },
                    began: Instant::now(),
                    last: Value::Null,
                    has_watched: false,
                    stopped: None,
                    stops: eye.engine.halted(Some(""), None, Duration::ZERO).ok().map(|(count, _)| count),
                    caught: Vec::new(),
                    fell_short: false,
                };
                let done = std::thread::scope(|scope| {
                    let script = scope.spawn(|| script::run(code, CALL_LIMIT, &mut walk));
                    sleep(Duration::from_millis(350 + 37 * round));
                    app.input.halt(Some(""));
                    app.input.lift(Some(""));
                    sleep(Duration::from_millis(60));
                    let new = json!({"type": "key", "key": "z", "app": "Games"});
                    let new = crate::input::tests::acts(addr, "X-Eyeline-Session: eye-1\r\n", &new);
                    assert!(new.contains("\"ok\":true"), "the new order is carried out at once: {new}");
                    let pressed = lock(&DESKTOP).got.len();
                    let done = script.join().unwrap();
                    assert_eq!(lock(&DESKTOP).got.len(), pressed, "nothing more comes of the old one");
                    done
                });
                assert!(done.unwrap_err().why.contains(STOPPED));
            }
        }
    }

    #[test]
    fn one_looks_on_for_no_longer_than_the_call_has_time() {
        let step = |more: Value| {
            let mut step = json!({"type": "click"});
            step.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            step
        };
        let time = |asked: f64, steps: &[Value]| time_to_watch(asked, steps, Instant::now());
        assert_eq!((time(3.0, &[]), time(60.0, &[])), (Some(3.0), Some(20.0)));
        let (skip, waits) = (step(json!({"name": "Skip", "within": 20})), step(json!({"ms": 10000})));
        assert_eq!(time(20.0, std::slice::from_ref(&skip)), Some(20.0));
        // All names share their time.
        let both = time(20.0, &[skip.clone(), skip.clone(), waits.clone()]).unwrap();
        assert!((16.0..=17.0).contains(&both), "{both}");
        let area = |more: Value| step(json!({"area": [1, 2, 3, 4], "within": more}));
        assert!((16.0..=17.0).contains(&time(20.0, &[area(30.into())]).unwrap()));
        assert!((6.0..=7.0).contains(&time(20.0, &[area(30.into()), waits.clone()]).unwrap()));
        assert!((16.0..=17.0).contains(&time(20.0, &[area(Value::Null), skip.clone()]).unwrap()));
        let late = Instant::now().checked_sub(Duration::from_millis(46_500)).unwrap();
        assert_eq!(time_to_watch(5.0, &[], late), None, "that is no time to see anything");
    }

    #[test]
    fn an_app_that_keeps_passwords_is_known_in_other_languages_too_and_no_other_is_taken_for_one() {
        for name in
            ["1Password 7", "Passwörter", "Contraseñas", "パスワード", "Schlüsselbund\u{ad}verwaltung", "NordPass"]
        {
            assert!(is_vault(name), "{name}");
        }
        for name in
            ["Notes", "Compass", "Passport Photos", "Keynote", "Microsoft Word", "Safari", "Key Codes", "Wallet"]
        {
            assert!(!is_vault(name), "{name}");
        }
    }

    #[test]
    fn the_engine_still_refuses_with_the_words_after_which_the_ai_has_to_see() {
        let engine = [
            include_str!("../input.rs"),
            include_str!("../input/worker.rs"),
            include_str!("../quiet.rs"),
            include_str!("../quiet/elements.rs"),
        ];
        for says in HAS_TO_SEE.iter().filter(|says| ![NO_PLACE, BEFORE_IT].contains(says)) {
            assert!(engine.iter().any(|source| source.contains(says)), "{says}");
        }
        assert!(has_to_see(&explain(Fault::Refused(409, "Mail is taken".into(), 2))));
        for enough in [Fault::Refused(409, STOPPED.into(), 3), Fault::Refused(409, "Mail is taken".into(), 0)] {
            assert!(!has_to_see(&explain(enough)));
        }
    }

    #[test]
    fn a_stop_reaches_the_ai_in_the_plain_words_of_the_user() {
        assert_eq!(
            explain(Fault::Refused(409, STOPPED.into(), 3)),
            format!("{STOPPED} Actions carried out before it: 3.")
        );
        assert_eq!(explain(Fault::Refused(409, STOPPED.into(), 0)), STOPPED);
    }
}
