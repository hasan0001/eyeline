//! Orders that need no AI. The eye asks what a sentence means before it asks an AI, and gets steps for `/act` only if there is
//! no doubt. Each turn of an AI takes seconds, a wrong step takes trust, so whatever is not certain is left to the AI.

mod builtin;
mod early;
mod named;
pub mod record;
mod routines;
mod sites;
mod small;
mod steps;
#[cfg(test)]
mod tests;
mod words;

use crate::apps::App;
use crate::files::{self, Found};
use crate::hub::lock;
use crate::input::desktop;
use crate::quiet::{self, elements::Window};
use builtin::{Leads, Order, Reader, Try};
use early::{Left, Pressed};
use record::Record;
use routines::Routines;
pub use routines::{is_risky, is_shortcut};
use serde::Deserialize;
use serde_json::{Value, json};
use small::Kept;
use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use steps::First;
use words::has;

/// So long the look for files may take, for one sentence.
const PATIENCE: Duration = Duration::from_millis(300);

/// The app in front.
pub struct Front {
    pub name: String,
    pub is_browser: bool,
    /// It shows an empty new tab, whose address field has the keyboard.
    pub is_new_tab: bool,
}

/// What the meaning of a sentence depends on.
pub trait World {
    fn front(&self) -> Option<&Front>;
    fn is_app(&self, name: &str) -> bool;
    fn is_running(&self, name: &str) -> bool;
    fn files(&self, name: &str) -> Found;
    fn is_folder(&self, path: &Path) -> bool;
    /// The folder of the person, which has the ones for downloads, documents and so on.
    fn home(&self) -> Option<PathBuf>;
}

/// What the eye asks.
#[derive(Deserialize)]
pub struct Asked {
    text: String,
    front: Option<String>,
    #[serde(default)]
    is_over: bool,
    /// It takes an answer that needs a look at the screen.
    #[serde(default)]
    presses: bool,
    /// They are still speaking. Only a step that is clear by now is wanted, because they have begun to say the next one.
    #[serde(default)]
    flows: bool,
}

/// The AI has carried out a sentence, and nobody has objected.
#[derive(Deserialize)]
pub struct Carried {
    text: String,
    #[serde(default)]
    reply: String,
}

/// It was not what they wanted: what was used or learnt a moment ago, or all that is learnt.
#[derive(Deserialize)]
pub struct Wrong {
    #[serde(default)]
    all: bool,
}

#[derive(Default)]
pub struct Orders {
    asked: AtomicU64,
    routines: Routines,
    small: Kept,
    /// What was pressed before they had finished, as long as they have not.
    early: Mutex<Option<Pressed>>,
}

impl Orders {
    /// With what was learnt before. Without a file nothing is kept for the next start.
    pub fn open(file: Option<PathBuf>) -> Orders {
        Orders { routines: file.map(Routines::read).unwrap_or_default(), ..Orders::default() }
    }

    pub fn learn(&self, carried: &Carried, record: &Record) -> Value {
        json!({"learnt": self.routines.learn(&carried.text, &carried.reply, record)})
    }

    pub fn wrong(&self, wrong: &Wrong) -> Value {
        *lock(&self.early) = None;
        if wrong.all {
            self.routines.forget_all()
        } else {
            self.routines.wrong()
        }
        json!({"ok": true})
    }

    /// What these words ask for, if that is certain. From now on the AI works for them. `look` lists what can be used in the app in
    /// front, which takes a moment.
    pub fn look_up(&self, asked: &Asked, record: &Record, mut look: impl FnMut() -> Option<Window>) -> Value {
        let world = Desk { asked: asked.front.as_deref(), front: OnceCell::new(), until: Instant::now() + PATIENCE };
        let reading = self.reads(asked, &world, &mut look);
        // Nothing is asked of the AI yet, so what is recorded for the sentence before goes on.
        if asked.flows && matches!(reading, Reading::More) {
            return json!({"more": true});
        }
        // What the AI does after a part was done without it is no answer to the whole sentence.
        let is_whole = matches!(reading, Reading::Unknown(_));
        let front = world.front().map(|front| front.name.clone());
        record.begin(is_whole.then(|| asked.text.clone()), front);
        match reading {
            Reading::Unknown(None) => json!({}),
            Reading::Unknown(Some(hint)) => json!({"hint": hint}),
            Reading::More => json!({"more": true}),
            Reading::Known(known) => {
                let id = self.asked.fetch_add(1, Relaxed) + 1;
                let rest = &asked.text[known.rest..];
                let mut told =
                    json!({"id": id, "steps": known.steps, "doing": known.doing, "done": known.done, "rest": rest});
                if let Some(hint) = known.hint {
                    told["hint"] = hint.into();
                }
                // The eye asks for the next step when these are done.
                if known.again || asked.flows || asked.presses && asked.is_over && steps::goes_on(rest, &self.small) {
                    told["again"] = true.into();
                }
                told
            }
        }
    }

    /// The same, before anybody hears of it. What was pressed in a pause changes only when that is done: in the end the sentence means
    /// what it would have meant without that.
    fn reads(&self, asked: &Asked, world: &dyn World, look: &mut dyn FnMut() -> Option<Window>) -> Reading {
        let text = asked.text.as_str();
        let early = lock(&self.early).take();
        let Some(mut early) = early else { return self.reads_new(text, asked, world, look) };
        let reading = match early.left(text, asked.is_over) {
            Left::Another => return self.reads_new(text, asked, world, look),
            Left::Nothing if asked.is_over => Reading::Known(nothing(text.len())),
            Left::Nothing => Reading::More,
            Left::Order(from) => match self.reads_new(&text[from..], asked, world, look) {
                Reading::Known(known) => Reading::Known(Known { rest: known.rest + from, ..known }),
                // The eye knows some orders by itself, such as "scroll down".
                Reading::Unknown(_) => Reading::Known(Known { again: true, ..nothing(from) }),
                Reading::More => Reading::More,
            },
            // "Open the members" was "open the numbers", or it goes on with "of the choir".
            Left::Name => match self.reads_new(&format!("{}{text}", early.before), asked, world, look) {
                Reading::Known(_) if !asked.is_over && !asked.flows => Reading::More,
                Reading::Known(known) => {
                    let rest = known.rest.saturating_sub(early.before.len());
                    let is_same = known.done == clicked(&early.name);
                    Reading::Known(if is_same { nothing(rest) } else { Known { rest, ..known } })
                }
                reading => reading,
            },
        };
        if matches!(reading, Reading::More) {
            *lock(&self.early) = Some(early);
        }
        reading
    }

    /// Without a look at what was pressed before.
    fn reads_new(
        &self,
        text: &str,
        asked: &Asked,
        world: &dyn World,
        look: &mut dyn FnMut() -> Option<Window>,
    ) -> Reading {
        if asked.flows {
            return steps::clear(text, world, look, &self.small).map_or(Reading::More, Reading::Known);
        }
        let mut reading = understood(text, asked.is_over, asked.presses, world, look, &self.routines, &self.small);
        if let Reading::Known(known) = &mut reading
            && let Some((name, from)) = known.early.take()
        {
            *lock(&self.early) = Some(Pressed::new(name, text, from));
            (known.rest, known.again) = (from, true);
        }
        reading
    }
}

/// Nothing is left to do up to this byte, and no AI has to hear it. The eye takes an answer without a step for none.
fn nothing(rest: usize) -> Known {
    let steps = vec![json!({"type": "wait", "ms": 1})];
    Known { steps, doing: "Done".into(), done: "nothing more".into(), rest, ..Known::default() }
}

fn clicked(name: &str) -> String {
    format!("clicked “{name}”")
}

/// What becomes of a sentence.
enum Reading {
    /// It is for the AI, with something that it may want to know.
    Unknown(Option<String>),
    /// The next words may make an order of it.
    More,
    Known(Known),
}

#[derive(Default)]
struct Known {
    steps: Vec<Value>,
    doing: String,
    done: String,
    /// From this byte on the text is for the AI.
    rest: usize,
    hint: Option<String>,
    /// The eye is to ask about the rest too.
    again: bool,
    /// What is pressed before they have finished: its name, and the byte where they say that.
    early: Option<(String, usize)>,
}

/// By what everybody means with the same words, or with a look at the screen. Of several steps only the first.
fn understood(
    text: &str,
    is_over: bool,
    presses: bool,
    world: &dyn World,
    look: &mut dyn FnMut() -> Option<Window>,
    routines: &Routines,
    small: &Kept,
) -> Reading {
    let hint = match read(text, is_over, world, routines) {
        Reading::Unknown(hint) if presses => hint,
        reading => return reading,
    };
    let first = if is_over { steps::first(text, world, look, small) } else { First::Whole };
    match first {
        First::Done(known) => Reading::Known(Known { hint, ..known }),
        First::Unknown => Reading::Unknown(hint),
        First::Whole => match press(text, is_over, &mut *look, small) {
            Some(reading) => reading,
            None => match routines.alike(text, &words::split(text), front_name(world)) {
                Some(_) if !is_over => Reading::More,
                Some(fit) => Reading::Known(again(text, fit, routines)),
                // What the eye hears in a pause is final for it, and only the end of the sentence is cut into steps. But nothing that
                // comes changes the first of them, so when that takes an AI, it may begin.
                None if !is_over
                    && steps::are_several(text, small)
                    && !matches!(steps::first(text, world, look, small), First::Unknown) =>
                {
                    Reading::More
                }
                None => Reading::Unknown(hint),
            },
        },
    }
}

/// How long the window gets to be ready before somebody goes on in it.
const READY: u64 = 2000;

fn read(text: &str, is_over: bool, world: &dyn World, routines: &Routines) -> Reading {
    let words = words::split(text);
    let front = || front_name(world);
    // All of it, word for word as the AI has carried it out before.
    if is_over && let Some(fit) = routines.known(text, &words, front()) {
        return Reading::Known(again(text, fit, routines));
    }
    match built_in(text, &words::fluent(words.clone()), is_over, world) {
        // The AI is not to begin with what may be done without it in a moment.
        Reading::Unknown(_) if !is_over && routines.could_be(&words, front()) => Reading::More,
        Reading::Unknown(None) if is_over => Reading::Unknown(routines.hint(&words)),
        Reading::Known(known) if is_over && known.hint.is_none() && known.rest < text.len() => {
            Reading::Known(Known { hint: routines.hint(&words::split(&text[known.rest..])), ..known })
        }
        reading => reading,
    }
}

fn front_name(world: &dyn World) -> Option<&str> {
    world.front().map(|front| front.name.as_str())
}

/// What the AI has done for these words before.
fn again(text: &str, fit: routines::Fit, routines: &Routines) -> Known {
    routines.used(&fit);
    let rest = if fit.whole { text.len() } else { 0 };
    let done = routines::told(&fit.steps);
    let mut letters = fit.said.chars();
    let doing = letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
    Known { steps: fit.steps, doing, done, rest, ..Known::default() }
}

/// The control on the screen that the sentence means, if there is one.
fn press(text: &str, is_over: bool, look: impl FnOnce() -> Option<Window>, small: &Kept) -> Option<Reading> {
    let (window, at, sure) = meant(text, look, small)?;
    // They have not finished, and "open the settings" can become "open the settings of the printer".
    let early = if is_over { None } else { early::clear(text, &window, at, sure, small) };
    if !is_over && early.is_none() {
        return Some(Reading::More);
    }
    let (name, id) = (named::shown(&window.elements[at].label), window.elements[at].id);
    let (doing, done) = (format!("Clicking {name}"), clicked(&name));
    let steps = vec![json!({"type": "click", "element": id})];
    let early = early.map(|from| (name, from));
    Some(Reading::Known(Known { steps, doing, done, rest: text.len(), early, ..Known::default() }))
}

/// It is named, and a tiny model does not find that odd, or that is sure by itself what is meant. And how sure it is, if it was asked.
fn meant(text: &str, look: impl FnOnce() -> Option<Window>, small: &Kept) -> Option<(Window, usize, Option<f32>)> {
    let words = words::fluent(words::split(text));
    if !can_be_press(text, &words) {
        return None;
    }
    let window = look()?;
    let named = named::fit(&words, &window.app, &window.elements);
    let (at, sure) = small.fit(without_lead_in(text), &words, &window, named)?;
    Some((window, at, sure))
}

/// The tiny model has learnt from orders alone. "Yo, Eyeline, I needed to open the test" sounds to it like something of the past, and a tab
/// can have the name Eyeline in its title too.
fn without_lead_in(text: &str) -> &str {
    let words = words::fluent(words::split(text));
    words.get(words::lead_in(&words).0).map_or(text, |first| &text[first.from..])
}

/// Before anybody looks at the screen.
fn can_be_press(text: &str, words: &[words::Word]) -> bool {
    let is_refused = words.iter().any(|word| has(REFUSES, &word.plain));
    !asks(text, words) && !is_refused && (1..=MOST_WORDS).contains(&words.len())
}

/// The longest sentence that can be about one press.
const MOST_WORDS: usize = 24;
/// Somebody says what is not to be done, and no press does that.
const REFUSES: &[&str] = &["dont", "not", "never", "stop", "wait"];

/// With these an order begins behind a question.
const ORDERS: &[&str] =
    &["open", "show", "go", "switch", "turn", "click", "press", "sort", "play", "put", "select", "take", "bring"];

/// They want to know something. "Can you open it?" is an order.
fn asks(text: &str, words: &[words::Word]) -> bool {
    let (at, is_polite) = words::lead_in(words);
    let Some(first) = words.get(at) else { return false };
    let asks = has(words::ASKS, &first.plain) && words::begins(&words[at..], &["do a"]).is_none();
    // The recogniser also sets a question mark behind a question that is to be looked up.
    let is_look_up = ["google", "search", "look"].contains(&first.plain.as_str());
    let first_end = words.iter().find(|word| word.ends_sentence).map_or("", |word| &text[word.from..word.to]);
    // "How is my battery doing, show that page."
    let is_ordered =
        words.windows(2).any(|two| has(ORDERS, &two[1].plain) && text[two[0].from..two[1].from].contains(','));
    !is_ordered
        && (asks || first_end.trim_end_matches(['"', '”', '’', ')']).ends_with('?') && !is_polite && !is_look_up)
}

/// What everybody means by the same words.
fn built_in(text: &str, words: &[words::Word], is_over: bool, world: &dyn World) -> Reading {
    const UNKNOWN: Reading = Reading::Unknown(None);
    let mut at = words::lead_in(words).0;
    if at >= words.len() || asks(text, words) {
        return UNKNOWN;
    }
    let mut reader = Reader { text, words, is_over, world, app: None, site: None };
    match place(&mut reader, at) {
        Some(next) if next == words.len() => return if is_over { UNKNOWN } else { Reading::More },
        Some(next) => at = next + words::lead_in(&words[next..]).0,
        None => {}
    }
    let (mut orders, mut leads): (Vec<Order>, Leads) = (Vec::new(), Leads::Nowhere);
    let (mut rest, mut hint) = (text.len(), None);
    while at < words.len() {
        // "Open YouTube and Gmail."
        let is_list = matches!(leads, Leads::Site(_)) && has(words::LINKS, &words[at - 1].plain);
        let order = match reader.order(at, leads, true) {
            Try::No(told) if is_list => match reader.one_more(at) {
                Try::No(_) => Try::No(told),
                more => more,
            },
            order => order,
        };
        let order = match order {
            Try::One(order) => order,
            Try::More => return Reading::More,
            Try::No(told) => {
                // What follows is an order of its own, or it changes what came before.
                let is_order = has(words::VERBS, &words[at].plain) || has(words::ASKS, &words[at].plain);
                if orders.is_empty() || !is_order {
                    return if orders.is_empty() { Reading::Unknown(told) } else { UNKNOWN };
                }
                (rest, hint) = (words[at].from, told);
                break;
            }
        };
        let mut end = order.end;
        let polite = words::tail(&words[end..]);
        // "Open YouTube, thanks."
        if !words[end - 1].ends || end + polite == words.len() {
            end += polite;
        }
        let is_last = end == words.len();
        if order.is_whole && !is_last {
            return UNKNOWN;
        }
        if is_last && order.is_open && !is_over {
            return Reading::More;
        }
        let next = end + words::links(&words[end..]);
        if !is_last && next == end && !words[end - 1].ends {
            // Something hangs on it that nobody has read: "a new tab with my notes".
            return UNKNOWN;
        }
        if !is_last && next == words.len() && !is_over {
            return Reading::More;
        }
        // A page opens in a tab of its own, and so does what a search on the page before it finds.
        let is_page = order.steps.iter().any(|step| step.get("url").is_some());
        let has_it = match leads {
            Leads::NewTab => is_page,
            Leads::Site(site) => order.searches == Some(site.shown),
            Leads::Nowhere => false,
        };
        if has_it {
            orders.pop();
        }
        leads = order.leads;
        orders.push(order);
        at = next + words::lead_in(&words[next..]).0;
        if words.get(at).is_some_and(|word| has(words::TURNS, &word.plain)) {
            return UNKNOWN;
        }
    }
    if orders.is_empty() {
        return UNKNOWN;
    }
    let mut known = Known { rest, hint, ..Known::default() };
    known.doing = orders.last().map(|order| order.doing.clone()).unwrap_or_default();
    known.done = orders.iter().map(|order| order.done.as_str()).collect::<Vec<_>>().join(" and ");
    let count = orders.len();
    for (i, order) in orders.into_iter().enumerate() {
        known.steps.extend(order.steps);
        if i + 1 < count || rest < text.len() {
            known.steps.push(json!({"type": "wait", "ms": READY}));
        }
    }
    Reading::Known(known)
}

/// "In Helium, ..." or "On YouTube, ..." at the beginning holds for all that follows. Gives the word after it.
fn place(reader: &mut Reader, at: usize) -> Option<usize> {
    let words = reader.words;
    if !words.get(at).is_some_and(|word| has(&["in", "on", "with", "using"], &word.plain)) {
        return None;
    }
    let from = at + 1 + words::articles(&words[at + 1..]);
    let rest = words.get(from..)?;
    if rest.is_empty() {
        return Some(words.len());
    }
    if let Some((app, more)) = builtin::browser(rest, reader.world) {
        reader.app = Some(app);
        return Some(from + more);
    }
    let (site, more) = sites::named(rest)?;
    reader.site = Some(site);
    Some(from + more)
}

/// The world as it is.
struct Desk<'a> {
    asked: Option<&'a str>,
    front: OnceCell<Option<Front>>,
    until: Instant,
}

impl World for Desk<'_> {
    fn front(&self) -> Option<&Front> {
        let look = || {
            let named = self.asked.and_then(|name| desktop::running(name).ok().flatten());
            named.or_else(desktop::front).map(front)
        };
        self.front.get_or_init(look).as_ref()
    }

    fn is_app(&self, name: &str) -> bool {
        !name.trim().is_empty() && (self.is_running(name) || desktop::is_installed(name))
    }

    fn is_running(&self, name: &str) -> bool {
        matches!(desktop::running(name), Ok(Some(_)))
    }

    fn files(&self, name: &str) -> Found {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() { Found::default() } else { files::find(name, left) }
    }

    fn is_folder(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn home(&self) -> Option<PathBuf> {
        std::env::home_dir().filter(|home| home.is_absolute())
    }
}

fn front(app: App) -> Front {
    let is_browser = builtin::is_browser(&app.name);
    let is_empty = |field: quiet::Facts| field.is_address() && field.value.unwrap_or_default().trim().is_empty();
    let is_new_tab = is_browser && quiet::focused(&app).is_some_and(is_empty);
    Front { name: app.name, is_browser, is_new_tab }
}
