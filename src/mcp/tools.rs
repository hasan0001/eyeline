//! What an AI can ask for: `look`, `elements`, `wait_for_change` and `watch` to see, `act` to use apps, `tell_me_when`
//! where an AI can wait in the background, and `open_bar` where Eyeline's bar is installed. `act` works only while the owner
//! allows it in Eyeline's window, which no tool can do for them. `list` holds what an AI reads about them.

use super::engine::{Engine, Fault, Frame, Order, Window};
use super::meant;
use super::script::{self, No};
use crate::bar;
use crate::hub::{HISTORY, lock};
use crate::input::{MAX_ACTIONS, STOPPED};
use crate::quiet::elements::ABSENT;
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
const WAITS: u64 = 10_000;
/// What has not changed for this long after it did has finished. A button shows at once that it was pressed, and what
/// comes of it a moment later.
const CALM: Duration = Duration::from_millis(100);
/// Between two looks of a script at the words in a window.
const BLINK: Duration = Duration::from_millis(40);

/// What the engine says when nothing says in which app to look for a control, and when another app lies over the one that is
/// meant.
const NOWHERE: &str = "not chosen an app yet";
const COVERED: &str = "at that point";
const LOOKS_BETWEEN: &str = "Nothing was done, because nobody can look between the actions. Give those before it now: the \
                             answer shows what came of them. Then give the others.";
const TOO_LONG: &str = "This took longer than there is time for, so the rest was left out. Look how far it got, then go on from \
                        there.";

/// The size of the last full picture this AI got. The coordinates it gives are pixels in a picture of that size.
static PICTURE: Mutex<Option<(u32, u32)>> = Mutex::new(None);
/// The same for the pictures of single windows, by the number of the window.
static WINDOWS: Mutex<BTreeMap<u64, Of>> = Mutex::new(BTreeMap::new());
struct Of {
    app: String,
    size: (u32, u32),
}

/// The app of every control that this AI was told of.
static LISTED: Mutex<BTreeMap<u64, String>> = Mutex::new(BTreeMap::new());

/// Run `tool`, as `list::find` gives it. Whatever goes wrong is told in words that the AI can pass on.
pub fn call(tool: &Value, given: &Value, client: &str, stop: &AtomicBool) -> Value {
    let began = Instant::now();
    let content = checked(tool, given).map_err(Fault::Problem).and_then(|args| {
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
        let eye = Eye { engine: Engine::reach(client, stop)?, stop };
        let number = |name: &str| args.get(name).and_then(Value::as_f64).unwrap_or_default();
        let seconds = Duration::from_secs_f64(number("seconds")).min(CALL_LIMIT.saturating_sub(began.elapsed()));
        let after = args.get("after").and_then(Value::as_u64);
        let app = args.get("app").and_then(Value::as_str);
        match tool["name"].as_str() {
            Some("look") => app.map_or_else(|| eye.look(after), |app| eye.look_at(app)),
            Some("elements") => eye.elements(app, args.contains_key("only")),
            Some("wait_for_change") => eye.wait_for_change(after, number("min_change"), seconds),
            Some("act") => eye.act_out(&args, began),
            Some("tell_me_when") => {
                let task = args.get("task").and_then(|task| task["id"].as_str());
                eye.tell_me_when(&Slow::from(&args)?, Duration::from_secs_f64(60.0 * number("minutes")), task)
            }
            _ => eye.watch(seconds, number("max_pictures") as usize),
        }
    });
    match content {
        Ok(content) => json!({"content": content}),
        Err(fault) => json!({"content": [text(explain(fault))], "isError": true}),
    }
}

/// The arguments with the defaults filled in, or what is wrong with them.
fn checked(tool: &Value, given: &Value) -> Result<Map<String, Value>, String> {
    let name = tool["name"].as_str().unwrap_or_default();
    let known = tool["inputSchema"]["properties"].as_object().expect("every tool lists its arguments");
    let defaults = known.iter().filter_map(|(name, p)| Some((name.clone(), p.get("default")?.clone())));
    let mut args: Map<String, Value> = defaults.collect();
    let none = Map::new();
    let given =
        if given.is_null() { &none } else { given.as_object().ok_or("The arguments must be a JSON object.")? };
    let given = if name == "act" { &meant::of(given) } else { given };
    for (argument, value) in given {
        // Not for the AI, so no list has it: the program that runs this connector says which task acts.
        if matches!(name, "act" | "tell_me_when") && argument == "task" && value.is_object() {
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
        let fits = value.as_f64().is_some_and(|v| v >= low && high.is_none_or(|high| v <= high));
        if !fits || (whole && value.as_u64().is_none()) {
            let kind = if whole { "a whole number" } else { "a number" };
            let limits = high.map_or(format!("of {low} or more"), |high| format!("from {low} to {high}"));
            return Err(format!("{argument} must be {kind} {limits}."));
        }
        args.insert(argument.clone(), value.clone());
    }
    if name == "act" && args.contains_key("actions") == args.contains_key("script") {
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
        lock(&LISTED).extend(list.iter().filter_map(|e| Some((e["id"].as_u64()?, name.to_string()))));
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

    fn watch(&self, time: Duration, most: usize) -> Result<Vec<Value>, Fault> {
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
        // Then it matters what came of the last step too.
        let order = Order { task: args.get("task"), before: 0, more: false, tells: done_says.is_some() };
        let Some(code) = args.get("script").and_then(Value::as_str) else {
            let mut actions = args["actions"].as_array().expect("checked").clone();
            if let Some(at) = actions.iter().position(meant::is_look) {
                // What came of the steps is shown anyway.
                let looks = actions.split_off(at);
                if !looks.iter().all(meant::is_look) {
                    return Err(Fault::Problem(LOOKS_BETWEEN.into()));
                }
                if actions.is_empty() {
                    let app = spread(looks, args, &mut None).last().and_then(app_of);
                    return app.map_or_else(|| self.look(None), |app| self.look_at(&app));
                }
            }
            if done_says.is_some() {
                meant::to_be_seen(&mut actions);
            }
            return self.act(actions, args, &mut None, order, began, Told { taken: 0, said: "", done: done_says });
        };
        let on_the_way = Order { more: true, tells: false, ..order };
        let mut walk =
            Walk { eye: self, args, went_to: None, order: on_the_way, began, last: Value::Null, stopped: None };
        let limit = CALL_LIMIT.saturating_sub(began.elapsed() + REACTS + SETTLES);
        let done = script::run(code, limit, &mut walk);
        let (taken, app) = (walk.order.before, args.get("app").and_then(Value::as_str));
        let mut went_to = walk.went_to;
        let done = match (done, walk.stopped) {
            (Err(broken), Some((says, app))) => return self.stopped(&says, app, &broken.said),
            (Err(broken), None) => {
                let how_far = if taken == 0 {
                    "Nothing was done".into()
                } else {
                    format!("The script took {taken} steps and then stopped")
                };
                return Err(Fault::Problem(format!("{how_far}, because it went wrong: {}", broken.why)));
            }
            (Ok(done), _) => done,
        };
        if done.steps.len() > MAX_ACTIONS {
            let many = done.steps.len();
            return Err(Fault::Problem(format!(
                "{many} steps at the end of the script were not taken: {MAX_ACTIONS} can go out at once. Call read() in between."
            )));
        }
        if !done.steps.is_empty() {
            let told = Told { taken, said: &done.said, done: done_says };
            return self.act(done.steps, args, &mut went_to, Order { before: taken, ..order }, began, told);
        }
        let mut parts = if taken > 0 {
            app.map_or_else(|| self.look(None), |app| self.look_at(app).or_else(|_| self.look(None)))?
        } else {
            Vec::new()
        };
        parts.extend(Told { taken, said: &done.said, done: None }.parts());
        parts.extend(done_says.map(|says| tell(says, taken > 0)));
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
        self.measure(&mut steps)?;
        // Only the engine sees when what was opened is ready to be looked at.
        let is_page = steps.iter().rfind(|one| one["type"] != "wait").is_some_and(|last| !last["url"].is_null());
        let is_ours = opens(&steps).inspect(|wait| steps.push(wait.clone())).is_some();
        // What happens in an app that others cover shows in its own window only.
        let shows = ends_in(&steps);
        let has_waited = steps.last().is_some_and(|last| last["type"] == "wait");
        let before = if shows.is_none() { Some(self.now(OFTEN)?.seq) } else { None };
        let asked = Instant::now();
        let limit = CALL_LIMIT.saturating_sub(began.elapsed() + REACTS + SETTLES);
        let (went, window) = std::thread::scope(|scope| {
            // Taken while the first action is on its way, so that nobody waits for it.
            let view = format!("{WINDOW}{UNSEEN}");
            let window = shows.as_ref().map(|app| scope.spawn(move || self.engine.window(&view, app).ok()));
            let went = self.engine.act(&steps, order, limit);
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
            let yet = if told.done.is_some() { " They have not been told anything yet." } else { "" };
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
            Err(Fault::Silent) if asked.elapsed() >= limit => return Err(Fault::Problem(TOO_LONG.into())),
            Err(Fault::Look(says, did)) => return self.stopped(&(says + &named), app_at(&steps, did), told.said),
            Err(Fault::Refused(status, reason, did)) => {
                let hint = if reason.contains(COVERED) { window_missing(steps.get(did)) } else { None };
                let hint = if named.is_empty() { hint.unwrap_or_default() } else { format!(".{named}") };
                return Err(Fault::Refused(status, reason + &hint, did));
            }
            answer => {
                let answer = answer?;
                (outcome(&answer, is_ours), is_proved(&answer, &steps), is_plain(&answer))
            }
        };
        let (went, is_proved, is_plain) = went;
        // A wait is over when the window has changed, or when it had all the time to.
        let window = if has_waited { Some(Window::default()) } else { window };
        let mut fields = None;
        // They have heard that it is done, and the AI has nothing to do but look.
        let is_told = told.done.is_some() && is_proved;
        let show = |app: &str, now: &Window| if is_told { seen_in(app, now) } else { shown(app, now) };
        let mut parts = match shows {
            // The action may have closed the window.
            Some(app) => std::thread::scope(|scope| {
                let names = is_page.then(|| scope.spawn(|| self.fields(&app)));
                let now = self.at_rest(&app, window).map(|now| show(&app, &now)).or_else(|_| self.look(None));
                fields = names.and_then(|names| names.join().ok().flatten());
                now
            })?,
            None => {
                self.wait_for_rest(before.unwrap_or_default())?;
                self.look(before)?
            }
        };
        if !is_told || !is_plain {
            // In one part with what the picture is, because each part costs something too.
            match parts.last_mut().filter(|part| part["type"] == "text") {
                Some(last) => last["text"] = format!("{went} {}", last["text"].as_str().unwrap_or_default()).into(),
                None => parts.push(text(went)),
            }
        }
        parts.extend(fields);
        parts.extend(told.parts());
        parts.extend(told.done.map(|says| tell(says, is_proved)));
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
    fn fields(&self, app: &str) -> Option<Value> {
        let found = self.engine.elements_of_page(app, NAMES).ok()?;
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
        lock(&LISTED).extend(all.iter().filter_map(|one| Some((one["id"].as_u64()?, name.to_string()))));
        let says: Vec<String> = all.iter().take(FILLS).map(|one| line(one)).collect();
        let more = all.len().saturating_sub(FILLS);
        let more = if more > 0 { format!(" | and {more} more, which elements lists") } else { String::new() };
        Some(text(format!("To fill in there, by number or name: {}{more}.", says.join(" | "))))
    }

    /// The engine left the rest out, because the window shows something else than the AI thought. That is no error: it is
    /// told what happened in one text, gets the new picture, and goes on from there.
    fn stopped(&self, says: &str, app: Option<String>, said: &str) -> Result<Vec<Value>, Fault> {
        // It has changed, whatever it looked like before.
        let window = app.and_then(|app| self.at_rest(&app, Some(Window::default())).ok().map(|now| shown(&app, &now)));
        let parts = window.map_or_else(|| self.look(None), Ok)?;
        let (words, mut parts): (Vec<_>, Vec<_>) = parts.into_iter().partition(|part| part["type"] == "text");
        let words = words.iter().filter_map(|part| part["text"].as_str());
        let all: Vec<_> = std::iter::once(says).chain(words).collect();
        let printed = if said.is_empty() { String::new() } else { format!("\n{PRINTED}{said}") };
        parts.push(text(all.join(" ") + &printed));
        Ok(parts)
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
        let has_place = |action: &Value| ["x", "y", "from", "to"].iter().any(|place| action.get(place).is_some());
        let look = || Fault::Problem("Call look first: x and y are pixels in the picture it gives you.".into());
        let mut screen = None;
        for action in actions.iter_mut().filter(|action| has_place(action)).filter_map(Value::as_object_mut) {
            let size = match action.get("window").and_then(Value::as_u64) {
                Some(window) => lock(&WINDOWS).get(&window).map(|of| of.size),
                None => {
                    if screen.is_none() {
                        screen = self.size_of_the_screen()?;
                    }
                    screen
                }
            };
            let (width, height) = size.ok_or_else(look)?;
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
    /// Why the engine did not go on, and in which app.
    stopped: Option<(String, Option<String>)>,
}

impl script::World for Walk<'_> {
    fn act(&mut self, steps: Vec<Value>) -> Result<(), No> {
        if self.eye.stop.load(SeqCst) {
            return Err(No::Over(STOPPED.into()));
        }
        let mut steps = spread(steps, self.args, &mut self.went_to);
        self.eye.measure(&mut steps).map_err(refused)?;
        for some in steps.chunks(MAX_ACTIONS) {
            let left = CALL_LIMIT.saturating_sub(self.began.elapsed() + REACTS + SETTLES);
            match self.eye.engine.act(some, self.order, left) {
                Err(Fault::Look(says, did)) => {
                    self.stopped = Some((says.clone(), app_at(some, did)));
                    return Err(No::Over(says));
                }
                went => went.map_err(refused)?,
            };
            self.order.before += some.len();
        }
        Ok(())
    }

    fn read(&mut self, app: Option<&str>) -> Result<Value, No> {
        let app = app.or_else(|| self.args.get("app").and_then(Value::as_str));
        let began = Instant::now();
        let (before, mut seen) = (std::mem::take(&mut self.last), Value::Null);
        loop {
            if self.eye.stop.load(SeqCst) {
                return Err(No::Over(STOPPED.into()));
            }
            let mut now = self.eye.engine.read(app).map_err(refused)?;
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

fn refused(fault: Fault) -> No {
    No::Refused(explain(fault))
}

/// What there is to tell besides the picture: how many steps the script that these are from has taken before them, what it
/// has printed, and what is said to the person once they have worked.
#[derive(Clone, Copy)]
struct Told<'a> {
    taken: usize,
    said: &'a str,
    done: Option<&'a str>,
}

impl Told<'_> {
    fn parts(&self) -> Vec<Value> {
        let taken = (self.taken > 0).then(|| text(format!("Steps taken by the script before: {}.", self.taken)));
        // It may come from a page, so it never begins a part of its own.
        let said = (!self.said.is_empty()).then(|| text(format!("{PRINTED}{}", self.said)));
        taken.into_iter().chain(said).collect()
    }
}

/// What the AI wants to be said when its steps have worked. The eye says it as soon as it reads this.
fn tell(says: &str, has_worked: bool) -> Value {
    if !has_worked {
        return text("They have not been told anything yet: nothing shows that the last step worked.");
    }
    text(format!(
        "{TOLD}{} Do not say it again: if the picture shows that it worked, your whole answer is (nothing). Else put it right.",
        json!(says)
    ))
}

/// Whether the last of these actions, without a wait after it, was seen to work.
fn is_proved(answer: &Value, actions: &[Value]) -> bool {
    let last = actions.iter().rposition(|action| action["type"] != "wait");
    last.is_some_and(|last| answer["did"][last]["result"] == "done")
}

/// Whether every action was seen to work, and none took the user's mouse.
fn is_plain(answer: &Value) -> bool {
    let is_quiet = |one: &Value| one["result"] == "done" && one["by"] != "mouse";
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

/// Whose window it is that this action names, if the AI has got a picture of it.
fn app_of_window(action: &Map<String, Value>) -> Option<Value> {
    lock(&WINDOWS).get(&action.get("window")?.as_u64()?).map(|of| of.app.clone().into())
}

/// For a place at which another app covers the one that is meant: how to name the picture that it is from.
fn window_missing(step: Option<&Value>) -> Option<String> {
    let step = step.filter(|step| step["window"].is_null())?;
    let app = step["app"].as_str()?;
    let windows = lock(&WINDOWS);
    let known = windows.iter().rfind(|(_, of)| of.app.eq_ignore_ascii_case(app));
    Some(match known {
        Some((number, _)) => format!(". If x and y are from the picture of {app}'s window, give window: {number} too."),
        None => {
            format!(". For a place in {app}, look with app: {app:?} and give the number of its window with x and y.")
        }
    })
}

/// The app behind the user's, if any, in which this action happens.
fn app_of(action: &Value) -> Option<String> {
    let named = action["app"].as_str().map(str::to_string);
    named.or_else(|| lock(&LISTED).get(&action["element"].as_u64()?).cloned())
}

/// The app in which these actions end. A wait, a key or a text that names nothing goes to the app of the one before it.
fn ends_in(actions: &[Value]) -> Option<String> {
    let goes_on = |action: &&Value| {
        ["app", "element", "name", "x", "from", "url", "path"].iter().all(|one| action[*one].is_null())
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
        says.push(format!("Sent, so see in the picture whether it worked: {sent}."));
    }
    if mouse > 0 {
        says.push(format!("With the user's mouse: {mouse}."));
    }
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

/// The window of an app, as the AI gets it, and how it can name places in it from now on.
fn shown(app: &str, window: &Window) -> Vec<Value> {
    of_window(app, window, &format!(" For x and y in it give window: {} too.", window.number))
}

/// The same for an AI that has nothing more to do there.
fn seen_in(app: &str, window: &Window) -> Vec<Value> {
    of_window(app, window, "")
}

fn of_window(app: &str, window: &Window, more: &str) -> Vec<Value> {
    let (number, width, height) = (window.number, window.width, window.height);
    lock(&WINDOWS).insert(number, Of { app: app.into(), size: (width, height) });
    vec![jpeg(&window.jpeg), text(format!("Window {number} of {app}, {width}x{height}.{more}"))]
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
            let before = if did > 0 { format!(" Actions carried out before it: {did}.") } else { String::new() };
            let says = match status {
                _ if reason.starts_with(STOPPED) => String::new(),
                400 | 409 => "Not done: ".into(),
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
        assert_eq!(mixed, "Done: 1. Sent, so see in the picture whether it worked: 1. With the user's mouse: 1.");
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

    #[test]
    fn a_stop_reaches_the_ai_in_the_plain_words_of_the_user() {
        assert_eq!(
            explain(Fault::Refused(409, STOPPED.into(), 3)),
            format!("{STOPPED} Actions carried out before it: 3.")
        );
        assert_eq!(explain(Fault::Refused(409, STOPPED.into(), 0)), STOPPED);
    }
}
