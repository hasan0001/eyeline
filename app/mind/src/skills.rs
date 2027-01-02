//! Jobs that went well, kept as skills: what was said, and the steps by their names. Eyeline records them by itself, and no AI is asked for
//! that. When somebody orders the same or something much alike, the AI gets the steps along, and writes them at once without a look.
//!
//! Each one is a Markdown file that the person can read, change and delete. What was typed is not in it: where it stood there is a blank.

use crate::memory::is_private;
use crate::words::{list, text};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The folder beside the notes.
pub(crate) const FOLDER: &str = "skills";
const KIND: &str = "md";
/// More would only be searched in vain.
const MOST: usize = 200;
/// Nobody does a longer one twice in the same way.
const LONGEST: usize = 24;
/// Of a sentence whose typed words cannot be found in it, so many words are kept: what it asks for, and not what it tells.
const BEGINNING: usize = 4;
const WORKED: &str = "Worked: ";
const EACH: &str = "(and the same again for each of the others)";

#[derive(Clone, Debug, PartialEq)]
struct Skill {
    /// "Add {1}, {2}, to the contacts"
    said: String,
    /// As the AI writes them: `> click "Add contact"`.
    steps: Vec<String>,
    /// They were done for several things, one after the other.
    is_each: bool,
    times: u32,
}

#[derive(Default)]
pub(crate) struct Skills {
    folder: PathBuf,
    /// The file that was written last, and what stood in it before. They may say that it was wrong.
    last: Option<(PathBuf, Option<String>)>,
}

impl Skills {
    /// `memory`: the folder with the notes.
    pub fn new(memory: &Path) -> Skills {
        Skills { folder: memory.join(FOLDER), last: None }
    }

    /// The order was carried out. `acts`: all that was done for it, as `act` takes it, with the names of the controls.
    pub fn record(&mut self, said: &str, acts: &[Value], today: &str) -> bool {
        let Some(new) = skill(said, acts) else { return false };
        let all = self.all();
        let old = all.iter().find(|(_, old)| old.is_same(&new));
        let times = old.map_or(0, |(_, old)| old.times) + 1;
        let file = old.map_or_else(|| self.free(&new.said), |(file, _)| file.clone());
        let before = fs::read_to_string(&file).ok();
        // Of one that somebody has given another name that name stays.
        let said = old.filter(|(_, old)| old.steps == new.steps).map_or(new.said.clone(), |(_, old)| old.said.clone());
        let written = Skill { times, said, ..new }.written(today);
        if is_private(&written) || make(&self.folder).and_then(|()| fs::write(&file, written)).is_err() {
            return false;
        }
        if all.len() >= MOST && before.is_none() {
            self.drop_oldest();
        }
        self.last = Some((file, before));
        true
    }

    /// That was not what they wanted.
    pub fn was_wrong(&mut self) {
        match self.last.take() {
            Some((file, Some(before))) => drop(fs::write(file, before)),
            Some((file, None)) => drop(fs::remove_file(file)),
            None => {}
        }
    }

    /// They have said something else since, so it was right.
    pub fn was_right(&mut self) {
        self.last = None;
    }

    /// What goes under an order that is much like one of them.
    pub fn fitting(&self, said: &str) -> Option<String> {
        let all = self.all();
        let fits = all.iter().map(|(_, skill)| (alike(&skill.said, said), skill)).filter(|(fit, _)| *fit >= 0.6);
        let (_, skill) = fits.max_by(|(a, one), (b, other)| a.total_cmp(b).then(one.times.cmp(&other.times)))?;
        let each = if skill.is_each { format!("\n{EACH}") } else { String::new() };
        Some(format!(
            "\n(You have a skill for something like this. For \"{}\" these steps worked:\n{}{each}\nIf it fits, write them now with \
             what the user wants this time, for each one if there are several, all in one answer up to done and without a look. What \
             stands in {{}} is what they said then, and is to be filled in anew.)",
            skill.said,
            skill.steps.join("\n")
        ))
    }

    /// What there is, for an AI that is asked for it. The one that was used last comes first.
    pub fn names(&self) -> Vec<String> {
        self.all().into_iter().map(|(_, skill)| skill.said).collect()
    }

    fn all(&self) -> Vec<(PathBuf, Skill)> {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut files: Vec<_> = files
            .filter(|file| file.path().extension().is_some_and(|kind| kind == KIND))
            .filter_map(|file| {
                Some((file.metadata().ok().filter(fs::Metadata::is_file)?.modified().ok()?, file.path()))
            })
            .collect();
        files.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let read =
            |(_, file): (SystemTime, PathBuf)| Some((file.clone(), Skill::read(&fs::read_to_string(file).ok()?)?));
        files.into_iter().filter_map(read).collect()
    }

    fn free(&self, said: &str) -> PathBuf {
        let plain = |word: &str| word.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        let words: Vec<_> = said.split_whitespace().filter(|word| !word.contains('{')).map(plain).collect();
        let name = words.iter().filter(|word| !word.is_empty()).take(7).cloned().collect::<Vec<_>>().join(" ");
        let name = if name.is_empty() { "Skill".into() } else { name };
        let file = |more: String| self.folder.join(format!("{name}{more}.{KIND}"));
        let numbered = (2..).map(|number| file(format!(" {number}")));
        std::iter::once(file(String::new())).chain(numbered).find(|file| !file.exists()).expect("one of them is free")
    }

    fn drop_oldest(&self) {
        if let Some((file, _)) = self.all().pop() {
            let _ = fs::remove_file(file);
        }
    }
}

impl Skill {
    /// The same job, perhaps for somebody else.
    fn is_same(&self, other: &Skill) -> bool {
        let places = |one: &Skill| -> BTreeSet<String> {
            let of =
                |line: &String| line.strip_prefix("> in ").or_else(|| line.strip_prefix("> open ")).map(String::from);
            one.steps.iter().filter_map(of).collect()
        };
        let is_alike = alike(&self.said, &other.said).min(alike(&other.said, &self.said)) > 0.98;
        self.steps == other.steps || (is_alike && places(self) == places(other))
    }

    fn written(&self, today: &str) -> String {
        let times = if self.times == 1 { "once".into() } else { format!("{} times", self.times) };
        let each = if self.is_each { format!("{EACH}\n") } else { String::new() };
        format!(
            "# {}\n\nEyeline recorded these steps by itself. Change them as you like, or delete the file.\n{WORKED}{times}, last on \
             {today}\n\n{}\n{each}",
            self.said,
            self.steps.join("\n")
        )
    }

    /// None: there are no steps in it.
    fn read(written: &str) -> Option<Skill> {
        let said = written.lines().find_map(|line| line.strip_prefix("# "))?.trim().to_owned();
        let steps: Vec<_> =
            written.lines().map(str::trim).filter(|line| line.starts_with('>')).map(String::from).collect();
        let worked = written.lines().find_map(|line| line.strip_prefix(WORKED)).unwrap_or_default();
        let times = worked.split(' ').next().and_then(|count| count.parse().ok()).unwrap_or(1);
        (!said.is_empty() && !steps.is_empty()).then(|| Skill { said, steps, is_each: written.contains(EACH), times })
    }
}

/// Nobody else on this computer may read them.
fn make(folder: &Path) -> std::io::Result<()> {
    let mut maker = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut maker, 0o700);
    maker.recursive(true).create(folder)
}

/// What can be done again from what was done for this sentence. None when a step cannot be named, or when it is nothing to keep.
fn skill(said: &str, acts: &[Value]) -> Option<Skill> {
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let said = said.trim_end_matches(['.', '!', ' ']);
    if said.is_empty()
        || said.ends_with('?')
        || acts.iter().any(|act| act["script"].is_string() || !act["rest"].is_null())
    {
        return None;
    }
    let actions: Vec<&Value> = acts.iter().flat_map(|act| list(&act["actions"])).collect();
    let steps: Vec<&Value> = actions.into_iter().filter(|step| step["type"] != "wait").collect();
    if steps.iter().any(|step| is_secret(text(&step["name"]))) {
        return None;
    }
    // For several things the steps are the same, with other words in them.
    let count = steps.len();
    let period = (1..=count / 2).find(|size| {
        count.is_multiple_of(*size) && steps.iter().enumerate().all(|(i, step)| shape(step) == shape(steps[i % size]))
    });
    let is_typed = |steps: &[&Value]| steps.iter().any(|step| step["type"] == "type");
    let period = period.filter(|size| is_typed(&steps[..*size]));
    let steps = &steps[..period.unwrap_or(count)];
    if steps.len() > LONGEST || (steps.len() < 2 && period.is_none()) {
        return None;
    }
    let (mut pattern, mut blanks, mut is_whole) = (said.to_owned(), 0, true);
    let (mut lines, mut app) = (Vec::new(), "");
    for step in steps {
        let its = text(&step["app"]);
        if !its.is_empty() && its != app && step["type"] != "open_app" {
            lines.push(format!("> in {its}"));
        }
        app = if its.is_empty() { app } else { its };
        if step["type"] == "type" {
            let typed = text(&step["text"]);
            let words = typed.trim().trim_end_matches(['.', '!']);
            let blank = match found(&pattern, words) {
                Some((from, to)) => {
                    blanks += 1;
                    let blank = format!("{{{blanks}}}");
                    pattern.replace_range(from..to, &blank);
                    blank
                }
                None => {
                    is_whole = false;
                    "{what they want there}".into()
                }
            };
            let enter = if typed.ends_with('\n') { "\\n" } else { "" };
            lines.push(format!("> type \"{}\" {blank}{enter}", named(step)?));
        } else {
            lines.push(line(step)?);
        }
    }
    if period.is_some() || !is_whole {
        // What stands in the rest of it may be what was typed in other words.
        pattern = beginning(&pattern);
    }
    Some(Skill { said: pattern, steps: lines, is_each: period.is_some(), times: 1 })
}

fn named(step: &Value) -> Option<&str> {
    Some(text(&step["name"])).filter(|name| !name.is_empty() && !name.contains('"'))
}

fn line(step: &Value) -> Option<String> {
    let app = text(&step["app"]);
    Some(match text(&step["type"]) {
        "click" if step["count"] == 2 => format!("> click double \"{}\"", named(step)?),
        "click" if step["button"] == "right" => format!("> click right \"{}\"", named(step)?),
        "click" => format!("> click \"{}\"", named(step)?),
        "key" => {
            let held = list(&step["modifiers"]).iter().map(text).map(|name| if name == "meta" { "cmd" } else { name });
            format!("> key {}", held.chain([text(&step["key"])]).collect::<Vec<_>>().join("+"))
        }
        "scroll" => match (step["dy"].as_i64(), step["dx"].as_i64()) {
            (Some(far), _) if far < 0 => format!("> scroll up {}", -far),
            (Some(far), _) => format!("> scroll down {far}"),
            (_, Some(far)) if far < 0 => format!("> scroll left {}", -far),
            (_, far) => format!("> scroll right {}", far?),
        },
        "open_app" if !app.is_empty() => format!("> open {app}"),
        "open" => match (text(&step["url"]), text(&step["name"])) {
            ("", "") => return None,
            ("", name) => format!("> open file {name}"),
            // What was searched for stands behind the sign.
            (url, _) => format!(
                "> open {}",
                url.split_once('?').map_or(url.into(), |(page, _)| format!("{page}?{{what they want there}}"))
            ),
        },
        _ => return None,
    })
}

fn shape(step: &Value) -> (&str, &str, &str, &str) {
    (text(&step["type"]), text(&step["app"]), text(&step["name"]), text(&step["key"]))
}

fn is_secret(name: &str) -> bool {
    const SECRETS: [&str; 9] =
        ["password", "passcode", "passwort", "pin", "cvc", "cvv", "iban", "card number", "secret"];
    let name = name.to_lowercase();
    let words: Vec<_> = name.split(|c: char| !c.is_alphanumeric()).collect();
    SECRETS.iter().any(|secret| words.contains(secret) || (secret.len() > 4 && name.contains(secret)))
}

/// Where these words stand in the sentence, whatever signs and capitals are in between.
fn found(said: &str, typed: &str) -> Option<(usize, usize)> {
    let plain = |word: &str| word.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let wanted: Vec<_> = typed.split_whitespace().map(plain).filter(|word| !word.is_empty()).collect();
    let mut words: Vec<(usize, usize, String)> = Vec::new();
    let mut from = 0;
    for word in said.split(' ') {
        words.push((from, from + word.len(), plain(word)));
        from += word.len() + 1;
    }
    if wanted.is_empty() {
        return None;
    }
    let at =
        words.windows(wanted.len()).position(|some| some.iter().zip(&wanted).all(|((_, _, own), word)| own == word))?;
    let (start, end) = (words[at].0, words[at + wanted.len() - 1].1);
    // The signs around them stay in the sentence.
    let inside = &said[start..end];
    let lead = inside.len() - inside.trim_start_matches(|c: char| !c.is_alphanumeric()).len();
    let tail = inside.len() - inside.trim_end_matches(|c: char| !c.is_alphanumeric()).len();
    Some((start + lead, end - tail))
}

fn beginning(said: &str) -> String {
    let words: Vec<_> = said.split(' ').collect();
    if words.len() <= BEGINNING {
        return said.into();
    }
    format!("{} …", words[..BEGINNING].join(" ").trim_end_matches([',', ':', ';']))
}

/// The words that tell what is wanted, each without its ending, so that "contacts" is "contact".
fn telling(said: &str) -> Vec<String> {
    #[rustfmt::skip]
    const SMALL: &[&str] = &[
        "the", "a", "an", "to", "of", "in", "on", "at", "for", "and", "or", "with", "that", "this", "it", "is", "are", "my", "me", "please", "can",
        "could", "you", "i", "want", "need", "now", "then", "also", "just", "more", "another", "new", "up", "eyeline", "into",
        // Which one it is changes from time to time.
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "first", "second", "third", "fourth",
        "fifth", "sixth", "seventh", "eighth", "ninth", "tenth", "last", "next",
    ];
    let mut all = Vec::new();
    for word in said.split_whitespace().filter(|word| !word.contains('{')) {
        let word: String = word.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        if word.is_empty() || SMALL.contains(&word.as_str()) || word.chars().all(char::is_numeric) {
            continue;
        }
        let bare = if word.len() > 3 { word.trim_end_matches('s').to_owned() } else { word };
        all.push(bare);
    }
    all
}

/// How much of what tells one of them apart stands in these words too, from 0 to 1. They have to want the same thing to be done.
fn alike(skill: &str, said: &str) -> f64 {
    // Somebody whom they name is another one the next time.
    let names: BTreeSet<String> = skill
        .split_whitespace()
        .skip(1)
        .filter(|word| word.starts_with(char::is_uppercase))
        .flat_map(telling)
        .collect();
    let (own, new) = (telling(skill), telling(said));
    let counts: Vec<_> = own.iter().filter(|word| !names.contains(*word)).collect();
    let Some(verb) = counts.first() else { return 0.0 };
    let there = counts.iter().filter(|word| new.contains(word)).count();
    // "Tell me a joke" is nothing like "Tell Kim that it rains".
    let names_somebody = said.split_whitespace().skip(1).any(|word| word.starts_with(char::is_uppercase));
    if !new.contains(verb) || (counts.len() == 1 && !names.is_empty() && !names_somebody) {
        return 0.0;
    }
    let named = names.iter().filter(|name| new.contains(name)).count();
    // Among those that fit as well, the one that names the same is nearer.
    let (there, all) = (there as f64, counts.len() as f64);
    there / all - if named < names.len() { 0.01 } else { 0.0 }
}

#[cfg(test)]
mod tests;
