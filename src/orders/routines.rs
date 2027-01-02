//! What the AI has done for a sentence, kept so that the same words work without it the next time. Of what somebody typed
//! nothing is kept but the place where it stood in the sentence.

use super::record::{Record, Seen};
use super::sites::encoded;
use super::steps::OPENS;
use super::words::{self, Word, has};
use crate::hub::lock;
use crate::input::{Button, Do, Modifier, Place, Which};
use crate::token::write_private_file;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MOST: usize = 300;
/// The most steps that are done again without anybody watching.
const LONGEST: usize = 12;
/// So long somebody can say that it was wrong.
const CORRECTABLE: Duration = Duration::from_secs(60);
/// The longest name that stays the same from day to day, in letters and in words.
const NAME: (usize, usize) = (40, 5);
/// A hint for the AI is no longer than this.
const HINT: usize = 500;
const WAITS: u64 = 3000;
/// What `/act` calls the time in seconds that the thing with this name may take to come.
const WITHIN: &str = "within";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Routine {
    /// "search spotify for {1}", in small words and without articles.
    pub pattern: String,
    /// Actions for `/act`, with the same {1}, or {1:url} where it stands in an address.
    pub steps: Vec<Value>,
    /// Nothing is left for the AI after it.
    pub whole: bool,
    /// How often it was right.
    pub right: u32,
    /// The app that has to be in front, if the steps depend on that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub front: Option<String>,
    /// When it was used or learnt last, in seconds since 1970.
    #[serde(default)]
    pub used: u64,
}

/// A routine for the words at hand.
pub struct Fit {
    pub steps: Vec<Value>,
    pub whole: bool,
    pub said: String,
    pattern: String,
}

#[derive(Default)]
struct Kept {
    all: Vec<Routine>,
    /// The patterns that were learnt or used a moment ago.
    fresh: Vec<(String, Instant)>,
}

/// Without a file they are known until the program ends.
#[derive(Default)]
pub struct Routines {
    kept: Mutex<Kept>,
    file: Option<PathBuf>,
}

impl Routines {
    pub fn read(file: PathBuf) -> Routines {
        let all = match std::fs::read(&file) {
            Err(_) => Vec::new(),
            Ok(text) => serde_json::from_slice(&text).unwrap_or_else(|_| {
                // It may still be of use to somebody.
                let _ = std::fs::rename(&file, file.with_extension("json.broken"));
                Vec::new()
            }),
        };
        Routines { kept: Mutex::new(Kept { all, fresh: Vec::new() }), file: Some(file) }
    }

    /// What was known to work for exactly these words, whatever stands in the blanks.
    pub fn known(&self, text: &str, said: &[Word], front: Option<&str>) -> Option<Fit> {
        let said = bare(said);
        let kept = lock(&self.kept);
        let fits = kept.all.iter().filter(|routine| routine.is_sure() && routine.is_here(front));
        let mut fits = fits.filter_map(|routine| Some((routine, routine.fills(text, &said)?)));
        let (routine, blanks) = fits.next()?;
        // Two that do different things: nobody knows which one is meant.
        if fits.next().is_some() {
            return None;
        }
        let steps = routine.steps.iter().map(|step| filled(step, &blanks)).collect();
        let said = words::said(text, &said).to_string();
        Some(Fit { steps, whole: routine.whole, said, pattern: routine.pattern.clone() })
    }

    /// One of them in other words: "go to the reef tracker" for "open reef tracker page". It only opens something, and that has the same
    /// name in both, word for word: "the reef tracker" is not what was learnt as "the reef tracker archive", nor the other way round.
    pub fn alike(&self, text: &str, said: &[Word], front: Option<&str>) -> Option<Fit> {
        let said = bare(said);
        let own = opened(&said)?;
        let kept = lock(&self.kept);
        let opens = |step: &Value| ["open", "open_app", "wait"].iter().any(|kind| step["type"] == *kind);
        let is_it = |one: &&Routine| {
            let is_simple = one.whole && !one.pattern.contains('{') && one.steps.iter().all(opens);
            is_simple && one.is_here(front) && opened(&words::split(&one.pattern)).as_ref() == Some(&own)
        };
        let fits: Vec<&Routine> = kept.all.iter().filter(is_it).collect();
        let routine = *fits.first()?;
        // Once something else was opened for it: nobody knows which one is meant.
        if !fits.iter().all(|one| one.is_sure() && one.steps == routine.steps) {
            return None;
        }
        let said = words::said(text, &said).to_string();
        Some(Fit { steps: routine.steps.clone(), whole: true, said, pattern: routine.pattern.clone() })
    }

    /// Whether these words are one of them, or the beginning of one.
    pub fn could_be(&self, said: &[Word], front: Option<&str>) -> bool {
        let said = bare(said);
        !said.is_empty()
            && lock(&self.kept).all.iter().any(|one| one.is_sure() && one.is_here(front) && one.begins(&said))
    }

    pub fn used(&self, fit: &Fit) {
        let mut kept = lock(&self.kept);
        if let Some(routine) = kept.all.iter_mut().find(|routine| routine.pattern == fit.pattern) {
            routine.used = now();
        }
        kept.watch(&fit.pattern);
        self.save(&kept);
    }

    /// One line for the AI about something much alike that has worked before.
    pub fn hint(&self, said: &[Word]) -> Option<String> {
        let said = bare(said);
        let said: Vec<&str> = said.iter().map(|word| word.plain.as_str()).collect();
        let kept = lock(&self.kept);
        let alike = |routine: &&Routine| {
            let own: Vec<&str> = routine.pattern.split(' ').filter(|word| !is_blank(word)).collect();
            let there = own.iter().filter(|word| said.contains(word)).count();
            (routine.whole && own.first() == said.first() && own.len() > 1 && there * 3 >= own.len() * 2)
                .then_some(there)
        };
        let best =
            kept.all.iter().filter_map(|routine| Some((alike(&routine)?, routine))).max_by_key(|(there, _)| *there);
        let routine = best?.1;
        let steps = json!({"actions": routine.steps}).to_string().replace(":url}", "}");
        let hint = format!(
            "(This worked before for \"{}\": act {steps}. Do the same in one act with what they want now, if it fits.)",
            routine.pattern
        );
        (hint.chars().count() <= HINT).then_some(hint)
    }

    /// The AI has carried out this sentence, and said this at the end.
    pub fn learn(&self, text: &str, reply: &str, record: &Record) -> bool {
        let Some((seen, front)) = record.take(text) else { return false };
        let Some(new) = routine(text, reply, &seen, front) else { return false };
        let mut kept = lock(&self.kept);
        let at = kept.all.iter().position(|old| old.pattern == new.pattern);
        let new = match at.map(|at| kept.all.remove(at)) {
            Some(old) if are_same(&old.steps, &new.steps) => {
                let steps = old.steps.iter().zip(new.steps).map(|(old, new)| with_longer(old, new)).collect();
                Routine { steps, right: old.right + 1, whole: old.whole && new.whole, ..new }
            }
            // One of the two was not what they wanted.
            Some(_) => Routine { right: 0, ..new },
            None => new,
        };
        kept.watch(&new.pattern);
        kept.all.push(new);
        if kept.all.len() > MOST {
            kept.all.sort_by_key(|routine| routine.used);
            let over = kept.all.len() - MOST;
            kept.all.drain(..over);
        }
        self.save(&kept);
        true
    }

    /// What was just used or learnt was not what they wanted.
    pub fn wrong(&self) {
        let mut kept = lock(&self.kept);
        let fresh = std::mem::take(&mut kept.fresh);
        let is_wrong = |routine: &Routine| {
            fresh.iter().any(|(pattern, when)| *pattern == routine.pattern && when.elapsed() < CORRECTABLE)
        };
        let before = kept.all.len();
        kept.all.retain(|routine| !is_wrong(routine));
        if kept.all.len() != before {
            self.save(&kept);
        }
    }

    pub fn forget_all(&self) {
        let mut kept = lock(&self.kept);
        *kept = Kept::default();
        self.save(&kept);
        // The jobs that the eye's AI has carried out, see `app/mind/src/skills.rs`.
        if let Some(folder) = self.file.as_deref().and_then(Path::parent) {
            let _ = std::fs::remove_dir_all(folder.join("memory/skills"));
        }
    }

    /// What cannot be written is known until the program ends. The eyes tell by the file whether something is learnt, so
    /// there is none for nothing.
    fn save(&self, kept: &Kept) {
        let Some(file) = &self.file else { return };
        if kept.all.is_empty() {
            let _ = std::fs::remove_file(file);
        } else if let Ok(text) = serde_json::to_string(&kept.all) {
            let _ = write_private_file(file, &text);
        }
    }
}

impl Kept {
    fn watch(&mut self, pattern: &str) {
        self.fresh.retain(|(_, when)| when.elapsed() < CORRECTABLE);
        self.fresh.push((pattern.to_string(), Instant::now()));
    }
}

impl Routine {
    /// What only opens something harms nobody, so it is enough that it was right once.
    fn is_sure(&self) -> bool {
        self.right >= if self.steps.iter().all(only_opens) { 1 } else { 2 }
    }

    fn is_here(&self, front: Option<&str>) -> bool {
        self.front.as_deref().is_none_or(|own| front.is_some_and(|front| front.eq_ignore_ascii_case(own)))
    }

    /// It begins with these words. From its first blank on anything can be said.
    fn begins(&self, said: &[Word]) -> bool {
        let own: Vec<&str> = self.pattern.split(' ').take_while(|word| !is_blank(word)).collect();
        let has_blank = self.pattern.contains('{');
        said.iter().zip(&own).all(|(word, own)| word.plain == *own) && (said.len() <= own.len() || has_blank)
    }

    /// The words for each blank, if this is the pattern of what was said.
    fn fills(&self, text: &str, said: &[Word]) -> Option<Vec<String>> {
        let own: Vec<&str> = self.pattern.split(' ').collect();
        let (mut at, mut blanks) = (0, Vec::new());
        for (i, word) in own.iter().enumerate() {
            if !is_blank(word) {
                if said.get(at)?.plain != *word {
                    return None;
                }
                at += 1;
                continue;
            }
            let end = match own.get(i + 1) {
                None => said.len(),
                Some(next) => at + said[at..].iter().position(|word| word.plain == **next)?,
            };
            blanks.push(fits_blank(text, said.get(at..end)?)?);
            at = end;
        }
        (at == said.len()).then_some(blanks)
    }
}

/// The words for a blank as they were said. None if they mean something that only the picture or the talk can tell, or if
/// something else is said in them.
fn fits_blank(text: &str, words: &[Word]) -> Option<String> {
    let first = words.first()?;
    let asks = has(words::ASKS, &first.plain);
    let is_bad = |word: &Word| {
        let word = word.plain.as_str();
        has(words::REFERS, word) || has(words::TAKES_BACK, word) || (!asks && has(words::TURNS, word))
    };
    let goes_on = words.iter().enumerate().any(|(i, word)| {
        let is_after = i > 0 && (words[i - 1].ends || has(words::LINKS, &words[i - 1].plain));
        is_after && has(words::VERBS, &word.plain)
    });
    let is_vague = has(words::VAGUE, &first.plain) || has(words::DANGLES, &words[words.len() - 1].plain);
    let is_good = words.len() <= 12 && !is_vague && !goes_on && !words.iter().any(is_bad);
    is_good.then(|| {
        // The article of a title belongs to it: "The Knife".
        let before = text[..first.from].split_whitespace().next_back();
        let article = before.filter(|word| ["The", "A", "An"].contains(word));
        let said = words::said(text, words);
        article.map_or(said.to_string(), |article| format!("{article} {said}"))
    })
}

fn is_blank(word: &str) -> bool {
    word.starts_with('{')
}

fn blank(i: usize) -> String {
    format!("{{{}}}", i + 1)
}

/// A step with the words of today in its blanks.
fn filled(step: &Value, blanks: &[String]) -> Value {
    match step {
        Value::String(text) => {
            let fill = |text: String, (i, words): (usize, &String)| {
                let in_address = format!("{{{}:url}}", i + 1);
                text.replace(&blank(i), words).replace(&in_address, &encoded(words))
            };
            blanks.iter().enumerate().fold(text.clone(), fill).into()
        }
        Value::Object(all) => all.iter().map(|(key, value)| (key.clone(), filled(value, blanks))).collect(),
        other => other.clone(),
    }
}

/// What these steps have done, for the AI.
pub fn told(steps: &[Value]) -> String {
    let text = |step: &Value, key: &str| step[key].as_str().unwrap_or_default().trim().to_string();
    let one = |step: &Value| {
        let what = match text(step, "type").as_str() {
            "open_app" => format!("opened {}", text(step, "app")),
            "open" => format!("opened {}", ["path", "url", "name"].map(|key| text(step, key)).concat()),
            "click" => format!("clicked {:?}", text(step, "name")),
            "type" => format!("typed {:?}", text(step, "text")),
            "key" => {
                let held = step["modifiers"].as_array().into_iter().flatten().filter_map(Value::as_str);
                format!("pressed {}", held.chain([text(step, "key").as_str()]).collect::<Vec<_>>().join("+"))
            }
            _ => return None,
        };
        Some(what)
    };
    steps.iter().filter_map(one).collect::<Vec<_>>().join(", ")
}

/// The words that count: no politeness, no articles.
fn bare(said: &[Word]) -> Vec<Word> {
    let (start, _) = words::lead_in(said);
    let mut said = &said[start..];
    while let Some(n) = (1..=said.len().min(4)).find(|n| words::tail(&said[said.len() - n..]) == *n) {
        said = &said[..said.len() - n];
    }
    said.iter().filter(|word| !has(words::ARTICLES, &word.plain) && !has(FILLERS, &word.plain)).cloned().collect()
}

/// What can be done again from what was done for this sentence.
fn routine(text: &str, reply: &str, seen: &[Seen], front: Option<String>) -> Option<Routine> {
    let all = words::split(text);
    let said = bare(&all);
    let (_, is_polite) = words::lead_in(&all);
    let is_question = said.first().is_some_and(|word| has(words::ASKS, &word.plain))
        || (text.trim_end().ends_with('?') && !is_polite);
    let told = words::plain(reply);
    // "Nothing tomorrow" is an answer like any other.
    if said.is_empty() || said.len() > 20 || (!is_question && told.iter().any(|word| has(FAILED, word))) {
        return None;
    }
    // Twice the same thing: the first time it did not work.
    let same = |two: &[Seen]| two[0].app == two[1].app && format!("{:?}", two[0].step) == format!("{:?}", two[1].step);
    if seen.windows(2).any(|two| same(two) && !matches!(two[0].step.what, Do::Wait(_))) {
        return None;
    }
    let mut made =
        Making { said: &said, blanks: Vec::new(), steps: Vec::new(), leads_to_text: false, can_enter: false };
    // Of what was done to answer a question only the opening of its app is the same every time.
    let opens_app = |one: &Seen| matches!(one.step.what, Do::OpenApp { .. } | Do::Wait(_));
    let count = seen.iter().take_while(|one| (!is_question || opens_app(one)) && made.add(one)).count();
    let Making { blanks, mut steps, .. } = made;
    while steps.last().is_some_and(|step: &Value| step["type"] == "wait") {
        steps.pop();
    }
    if steps.is_empty() || steps.len() > LONGEST {
        return None;
    }
    let mut pattern: Vec<String> = said.iter().map(|word| word.plain.clone()).collect();
    let mut order: Vec<usize> = (0..blanks.len()).collect();
    order.sort_by_key(|i: &usize| std::cmp::Reverse(blanks[*i].0));
    for i in order {
        let (from, to) = blanks[i];
        pattern.splice(from..to, [blank(i)]);
    }
    let constant: Vec<&str> = pattern.iter().map(String::as_str).filter(|word| !is_blank(word)).collect();
    let is_moment = |word: &&str| has(words::REFERS, word) || has(words::MOMENT, word) || has(words::TURNS, word);
    let has_verb = constant.iter().any(|word| has(words::VERBS, word));
    let is_told_apart = !pattern.windows(2).any(|two| is_blank(&two[0]) && is_blank(&two[1]));
    let is_fit = is_told_apart && !is_risky(&constant.join(" "));
    let is_good = is_question || (has_verb && !constant.iter().any(is_moment));
    if !is_fit || !is_good {
        return None;
    }
    let whole = count == seen.len() && !is_question && told.len() <= 5 && !reply.contains('?');
    // "Search for cats" is about the app in front, unless the sentence names one or it begins with opening something.
    let begins = steps[0]["type"].as_str().unwrap_or_default();
    let names_app =
        words::plain(steps[0]["app"].as_str().unwrap_or_default()).iter().any(|word| constant.contains(&word.as_str()));
    let is_free = begins.starts_with("open") && (blanks.is_empty() || names_app);
    let front = if is_free { None } else { Some(front?) };
    Some(Routine { pattern: pattern.join(" "), steps, whole, right: 1, front, used: now() })
}

/// The steps of a routine while it is made.
struct Making<'a> {
    said: &'a [Word],
    /// Which of these words each blank takes.
    blanks: Vec<(usize, usize)>,
    steps: Vec<Value>,
    /// The step before puts the keyboard into a field.
    leads_to_text: bool,
    /// Something was typed where Return searches or opens an address.
    can_enter: bool,
}

impl Making<'_> {
    /// Add one step. False if the routine ends before it.
    fn add(&mut self, seen: &Seen) -> bool {
        let is_safe = |name: &str| !VAULTS.iter().any(|vault| name.to_lowercase().contains(vault));
        if !seen.is_quiet || seen.is_secret || !is_safe(&seen.app) || self.steps.len() > LONGEST {
            return false;
        }
        let Some(step) = self.step(seen) else { return false };
        self.leads_to_text = matches!(&seen.step.what, Do::Key(key) if ["f", "l", "t", "n", "k"].contains(&key.to_lowercase().as_str()))
            || matches!(&seen.step.what, Do::Click { .. }) && seen.on.as_ref().is_some_and(|on| on.role == "field")
            || (self.leads_to_text && matches!(seen.step.what, Do::Wait(_)));
        self.can_enter = match &seen.step.what {
            Do::Type { text, .. } => seen.is_search && !text.ends_with(['\n', '\r']),
            Do::Wait(_) => self.can_enter,
            _ => false,
        };
        self.steps.push(step);
        true
    }

    fn step(&mut self, seen: &Seen) -> Option<Value> {
        let mut made = self.untimed(seen)?;
        // What had to come first may take its time again.
        if let Some(within) = seen.step.within() {
            made[WITHIN] = within.as_secs_f64().into();
        }
        Some(made)
    }

    fn untimed(&mut self, seen: &Seen) -> Option<Value> {
        let (step, app) = (&seen.step, seen.app.as_str());
        let held = &step.modifiers;
        match &step.what {
            Do::Wait(time) => Some(json!({"type": "wait", "ms": (time.as_millis() as u64).min(WAITS)})),
            Do::OpenApp { front } => {
                Some(json!({"type": "open_app", "app": step.app.as_deref().unwrap_or(app), "front": front}))
            }
            Do::Open { which, front } => {
                let mut opens = json!({"type": "open", "front": front});
                match which {
                    Which::At(path) => opens["path"] = json!(path),
                    // Another name could be the name of anything.
                    Which::Called(name) => opens["name"] = name.as_str().into(),
                    Which::Page(url) => opens["url"] = self.address(url)?.into(),
                }
                if let Some(app) = &step.app {
                    opens["app"] = app.as_str().into();
                }
                Some(opens)
            }
            Do::Key(key) => {
                let key = key.to_lowercase();
                let is_return = ["enter", "return"].contains(&key.as_str()) && held.is_empty();
                let is_good = if is_return { self.can_enter } else { is_shortcut(&key, held) };
                is_good.then(|| json!({"type": "key", "key": key, "modifiers": held, "app": app}))
            }
            Do::Click { button: Button::Left, count: 1, .. } if held.is_empty() => {
                let on = seen.on.as_ref()?;
                let is_other_each_time = ["link", "row"].contains(&on.role);
                let name = if is_other_each_time { self.blank_for(&on.label)? } else { stable(&on.label)? };
                (is_other_each_time || has(CLICKED, on.role))
                    .then(|| json!({"type": "click", "name": name, "role": on.role, "app": app}))
            }
            Do::Type { into, text } => {
                let bare = text.trim_end_matches(['\n', '\r']);
                let ends = &text[bare.len()..];
                if bare.trim().is_empty() || (!ends.is_empty() && !seen.is_search) || !held.is_empty() {
                    return None;
                }
                let mut types = json!({"type": "type", "app": app});
                match into {
                    None | Some(Place::Middle | Place::Area { .. }) if self.leads_to_text => {}
                    None | Some(Place::Middle | Place::Area { .. }) => return None,
                    Some(_) => {
                        let on = seen.on.as_ref()?;
                        (types["name"], types["role"]) = (stable(&on.label)?.into(), on.role.into());
                    }
                }
                let blank =
                    self.blank_for(bare).or_else(|| Some(bare.to_string()).filter(|text| is_plain_address(text)));
                types["text"] = format!("{}{}", blank?, if ends.is_empty() { "" } else { "\n" }).into();
                Some(types)
            }
            _ => None,
        }
    }

    /// The blank for a text that stands in the sentence once.
    fn blank_for(&mut self, text: &str) -> Option<String> {
        let wanted: Vec<String> = words::plain(text).into_iter().filter(|word| !is_left_out(word)).collect();
        if wanted.is_empty() {
            return None;
        }
        let is_it = |from: &usize| {
            let own = &self.said[*from..];
            own.len() >= wanted.len() && own.iter().zip(&wanted).all(|(own, word)| own.plain == *word)
        };
        let mut places = (0..self.said.len()).filter(is_it);
        let from = places.next()?;
        let place = (from, from + wanted.len());
        if places.next().is_some() {
            return None;
        }
        if let Some(i) = self.blanks.iter().position(|known| *known == place) {
            return Some(blank(i));
        }
        if self.blanks.iter().any(|(from, to)| place.0 < *to && *from < place.1) {
            return None;
        }
        self.blanks.push(place);
        Some(blank(self.blanks.len() - 1))
    }

    /// An address without anything that somebody typed, or with a blank for it.
    fn address(&mut self, url: &str) -> Option<String> {
        if is_plain_address(url) {
            return Some(url.to_string());
        }
        // What was searched for stands behind the sign: "https://example.com/search?q=cats".
        let (start, searched) = url.rsplit_once('=')?;
        let name = start.rsplit(['?', '&']).next()?;
        let is_plain = is_plain_address(start.split('?').next()?) && start.matches('=').count() == 0;
        let words = decoded(searched)?;
        (is_plain && name.len() <= 20 && !words.trim().is_empty())
            .then(|| self.blank_for(&words))?
            .map(|blank| format!("{start}={}", blank.replace('}', ":url}")))
    }
}

fn is_left_out(word: &str) -> bool {
    has(words::ARTICLES, word) || has(FILLERS, word)
}

fn decoded(text: &str) -> Option<String> {
    let (mut bytes, mut out) = (text.bytes(), Vec::new());
    while let Some(byte) = bytes.next() {
        out.push(match byte {
            b'+' => b' ',
            b'%' => {
                let pair = [bytes.next()?, bytes.next()?];
                u8::from_str_radix(std::str::from_utf8(&pair).ok()?, 16).ok()?
            }
            other => other,
        });
    }
    String::from_utf8(out).ok()
}

/// A host and a path, without a query and without a long number, which could be anything about somebody.
fn is_plain_address(text: &str) -> bool {
    let rest = ["https://", "http://"].into_iter().find_map(|scheme| text.strip_prefix(scheme)).unwrap_or(text);
    let host = rest.split('/').next().unwrap_or_default();
    let mut digits = 0;
    let is_short = !rest.chars().any(|c| {
        digits = if c.is_ascii_digit() { digits + 1 } else { 0 };
        digits > 6
    });
    let is_host = host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c));
    let is_path = rest.chars().all(|c| c.is_ascii_alphanumeric() || "/.-_~".contains(c));
    // A long word without a meaning can be a key to something.
    let is_said = rest.split(['/', '.']).all(|part| part.len() <= 30);
    is_host && is_path && is_short && is_said && rest.len() <= 120
}

/// A name that a control has every day.
fn stable(label: &str) -> Option<String> {
    let label = label.trim();
    let all = words::plain(label);
    let is_short = !all.is_empty() && label.chars().count() <= NAME.0 && all.len() <= NAME.1;
    // "Inbox (3)" is another one tomorrow.
    let has_number = label.chars().any(|c| c.is_ascii_digit());
    let is_secret = all.iter().any(|word| has(SECRETS, word));
    (is_short && !has_number && !is_secret && !is_risky(label)).then(|| label.to_string())
}

/// The same steps, whatever time what they name got to come.
fn are_same(some: &[Value], others: &[Value]) -> bool {
    let untimed = |step: &Value| {
        let mut step = step.clone();
        step.as_object_mut().map(|step| step.remove(WITHIN));
        step
    };
    some.iter().map(untimed).eq(others.iter().map(untimed))
}

/// The longer of their two times.
fn with_longer(old: &Value, mut new: Value) -> Value {
    if old[WITHIN].as_f64() > new[WITHIN].as_f64() {
        new[WITHIN] = old[WITHIN].clone();
    }
    new
}

/// It opens something, or types where that only searches.
fn only_opens(step: &Value) -> bool {
    match step["type"].as_str().unwrap_or_default() {
        "open" | "open_app" | "wait" => true,
        "key" => {
            let holds = step["modifiers"].as_array().is_some_and(|held| !held.is_empty());
            let key = step["key"].as_str().unwrap_or_default();
            if holds { ["t", "n", "l", "f"].contains(&key) } else { ["enter", "return"].contains(&key) }
        }
        // Only a search field and the field for addresses take a Return in a routine.
        "type" => step["text"].as_str().is_some_and(|text| text.ends_with('\n')),
        _ => false,
    }
}

/// Only those that type, send, delete and close nothing.
pub fn is_shortcut(key: &str, held: &[Modifier]) -> bool {
    let has_command = held.iter().any(|one| matches!(one, Modifier::Meta | Modifier::Ctrl));
    !held.contains(&Modifier::Alt) && has(if has_command { WITH_COMMAND } else { ALONE }, key)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// The same words as in `app/core/src/risky.rs`: it sends, buys, deletes, prints, records, ends or agrees to something.
pub fn is_risky(text: &str) -> bool {
    let said = words::plain(text);
    let all = format!(" {} ", said.join(" "));
    said.iter().any(|word| has(RISKY, word) || GLUED.iter().any(|verb| word.starts_with(verb)))
        || PHRASES.iter().any(|phrase| all.contains(&format!(" {phrase} ")))
}

/// What is to be opened, without the words that only say so: "reefhub" of "i need to open reefhub page in browser".
fn opened(words: &[Word]) -> Option<Vec<String>> {
    const PAGES: &[&str] = &["page", "site", "website", "webpage"];
    let words = &words[words::begins(words, &["i need|needed|want to"]).unwrap_or(0)..];
    // Whoever says "run the test" wants more than to see it.
    let verb = words::begins(words, OPENS).filter(|_| !has(&["run", "start", "get"], &words[0].plain))?;
    let mut own: Vec<String> = words[verb..].iter().map(|word| word.plain.clone()).collect();
    let ends = |own: &[String], all: &[&str]| own.last().is_some_and(|word| has(all, word));
    if ends(&own, &["browser", "web", "internet"]) {
        own.pop();
        while ends(&own, &["in", "on"]) {
            own.pop();
        }
    }
    while ends(&own, PAGES) {
        own.pop();
    }
    (!own.is_empty()).then_some(own)
}

const FILLERS: &[&str] = &["please", "just", "now", "um", "uh", "eyeline", "claude", "codex"];
/// The answer says that it did not work.
#[rustfmt::skip]
const FAILED: &[&str] = &[
    "not", "no", "cant", "cannot", "couldnt", "didnt", "doesnt", "dont", "isnt", "wasnt", "wont", "sorry", "unable", "failed", "error",
    "wrong", "missing", "nothing", "unfortunately", "however", "but", "instead", "stopped", "refused",
];
const CLICKED: &[&str] = &["button", "tab", "menu", "menuitem", "checkbox", "radio", "field"];
const SECRETS: &[&str] =
    &["password", "passcode", "passwort", "pin", "code", "card", "cvc", "cvv", "secret", "iban", "ssn", "token"];
/// The same as in `src/mcp/tools.rs`.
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
#[rustfmt::skip]
const WITH_COMMAND: &[&str] = &[
    "f", "l", "n", "t", "o", "r", "b", "i", "u", "p", "k", "j", "g", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "=", "+",
    "-", "[", "]", ",", "up", "down", "left", "right", "home", "end", "pageup", "pagedown",
];
const ALONE: &[&str] = &["playpause", "up", "down", "left", "right", "home", "end", "pageup", "pagedown", "f5", "f11"];
#[rustfmt::skip]
const RISKY: &[&str] = &[
    "send", "sends", "sending", "post", "publish", "submit", "tweet", "share", "invite", "reply", "deploy", "merge", "upload", "call",
    "buy", "pay", "purchase", "checkout", "order", "subscribe", "unsubscribe", "transfer", "withdraw", "donate", "book",
    "delete", "remove", "erase", "trash", "bin", "discard", "clear", "reset", "format", "revoke", "deactivate", "overwrite", "replace",
    "uninstall", "eject", "close", "quit", "exit", "end", "leave", "stop", "abort", "cancel", "terminate", "kill", "interrupt",
    "restart", "logout", "signout", "block", "unfriend", "unfollow", "ban", "sign", "confirm", "approve", "authorize", "accept",
    "agree", "allow", "grant", "install", "update", "ok", "okay", "yes", "continue", "proceed", "done", "finish", "apply", "print",
    "record", "enter", "return",
];
#[rustfmt::skip]
const PHRASES: &[&str] = &[
    "log out", "log off", "log in", "shut down", "check out", "dont save", "do not save", "hang up", "turn off", "switch off", "erase all",
    "start recording", "begin recording", "new recording", "resume recording",
];
const GLUED: &[&str] = &["send", "delete", "purchase", "checkout", "unsubscribe"];

#[cfg(test)]
mod tests;
