//! Orders that need no AI. The eye asks what a sentence means before it asks an AI, and gets steps for `/act` only if there is
//! no doubt. Each turn of an AI takes seconds, a wrong step takes trust, so whatever is not certain is left to the AI.

mod builtin;
pub mod record;
mod routines;
mod sites;
#[cfg(test)]
mod tests;
mod words;

use crate::apps::App;
use crate::files::{self, Found};
use crate::input::desktop;
use crate::quiet;
use builtin::{Leads, Order, Reader, Try};
use record::Record;
use routines::Routines;
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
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
}

impl Orders {
    /// With what was learnt before. Without a file nothing is kept for the next start.
    pub fn open(file: Option<PathBuf>) -> Orders {
        Orders { asked: AtomicU64::new(0), routines: file.map(Routines::read).unwrap_or_default() }
    }

    pub fn learn(&self, carried: &Carried, record: &Record) -> Value {
        json!({"learnt": self.routines.learn(&carried.text, &carried.reply, record)})
    }

    pub fn wrong(&self, wrong: &Wrong) -> Value {
        if wrong.all {
            self.routines.forget_all()
        } else {
            self.routines.wrong()
        }
        json!({"ok": true})
    }

    /// What these words ask for, if that is certain. From now on the AI works for them.
    pub fn look_up(&self, asked: &Asked, record: &Record) -> Value {
        let world = Desk { asked: asked.front.as_deref(), front: OnceCell::new(), until: Instant::now() + PATIENCE };
        let reading = read(&asked.text, asked.is_over, &world, &self.routines);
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
                told
            }
        }
    }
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
}

/// How long the window gets to be ready before somebody goes on in it.
const READY: u64 = 2000;

fn read(text: &str, is_over: bool, world: &dyn World, routines: &Routines) -> Reading {
    let words = words::split(text);
    let front = || world.front().map(|front| front.name.as_str());
    // All of it, word for word as the AI has carried it out before.
    if is_over && let Some(fit) = routines.known(text, &words, front()) {
        routines.used(&fit);
        let rest = if fit.whole { text.len() } else { 0 };
        let done = routines::told(&fit.steps);
        let mut letters = fit.said.chars();
        let doing = letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
        return Reading::Known(Known { steps: fit.steps, doing, done, rest, hint: None });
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

/// What everybody means by the same words.
fn built_in(text: &str, words: &[words::Word], is_over: bool, world: &dyn World) -> Reading {
    const UNKNOWN: Reading = Reading::Unknown(None);
    let (mut at, is_polite) = words::lead_in(words);
    let Some(first) = words.get(at) else { return UNKNOWN };
    let asks = has(words::ASKS, &first.plain) && words::begins(&words[at..], &["do a"]).is_none();
    // The recogniser also sets a question mark behind a question that is to be looked up.
    let is_look_up = ["google", "search", "look"].contains(&first.plain.as_str());
    let first_end = words.iter().find(|word| word.ends_sentence).map_or("", |word| &text[word.from..word.to]);
    let is_question = first_end.trim_end_matches(['"', '”', '’', ')']).ends_with('?') && !is_polite && !is_look_up;
    if asks || is_question {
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
