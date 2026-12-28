//! How the person's own words were carried out before, so that the same words work at once the next time, without the AI. It
//! learns only from what the AI has clicked or pressed for them, and forgets it with the first word against it. The same as
//! `bar/Sources/BarCore/Habits.swift`, and both read and write the same file.

use crate::hands::{Handled, Thing, Things};
use crate::likeness::{is_spelling, plain};
use crate::reactions::Sentence;
use crate::reflexes::words::{SECRETS, TAILS, VERBS, lead_in};
use parts::risky::is_risky;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MOST: usize = 500;
/// So long, or for two sentences, the person can say that it was wrong.
const CORRECTABLE: Duration = Duration::from_secs(30);
/// More labels than this one hears nobody say, and more things than this the engine does not list.
const LONGEST_LABEL: usize = 200;
const MOST_LISTED: usize = 250;

/// Something that is clicked, or a shortcut.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Habit {
    /// What was said, without politeness. A name keeps its capital letter.
    pub words: Vec<String>,
    pub app: String,
    pub steps: Vec<Step>,
    /// It has been right twice, or the words name the thing. Before that it only waits to be seen again.
    pub sure: bool,
}

/// Learnt or used a moment ago: the person can still say that it was wrong.
struct Fresh {
    habit: Habit,
    is_used: bool,
    /// The sentence it belongs to, which says nothing against it.
    sentence: Sentence,
    until: Instant,
    sentences_left: u32,
}

#[derive(Default)]
pub struct Habits {
    /// Those that were used last are at the end.
    all: Vec<Habit>,
    fresh: Vec<Fresh>,
    /// Without one it remembers until the program ends.
    file: Option<PathBuf>,
}

impl Habits {
    pub fn read(file: PathBuf) -> Habits {
        let known = std::fs::read(&file).ok().and_then(|text| serde_json::from_slice(&text).ok());
        Habits { all: known.unwrap_or_default(), fresh: Vec::new(), file: Some(file) }
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    // Using it.

    /// What these words did before, in whichever app.
    pub fn known(&self, text: &str) -> Vec<&Habit> {
        let Some(said) = phrase(text) else { return Vec::new() };
        self.all.iter().filter(|habit| habit.sure && is_same(&habit.words, &said)).collect()
    }

    /// Something longer that begins like this did something too: "Open the bills" and "open the bills from May".
    pub fn can_go_on(&self, text: &str) -> bool {
        let Some(said) = phrase(text) else { return false };
        let begins = |habit: &Habit| habit.words.len() > said.len() && is_same(&habit.words[..said.len()], &said);
        self.all.iter().any(begins)
    }

    pub fn used(&mut self, habit: &Habit, sentence: &Sentence, now: Instant) {
        if let Some(at) = self.all.iter().position(|known| known == habit) {
            let used = self.all.remove(at);
            self.all.push(used);
        }
        self.save();
        self.watch(habit.clone(), true, sentence, now);
    }

    // Learning it.

    /// The AI has finished, and did this for the sentence.
    pub fn learn(&mut self, text: &str, did: &[Handled], sentence: &Sentence, now: Instant) {
        self.settle(now);
        let Some(habit) = habit(text, did) else { return };
        // Other words for the same thing so soon: one of the two was not what they wanted.
        let is_other = |old: &Fresh| {
            let shares = old.habit.app == habit.app && old.habit.steps.iter().any(|step| habit.steps.contains(step));
            shares && !is_same(&old.habit.words, &habit.words)
        };
        let wrong: Vec<Habit> =
            self.fresh.iter().filter(|old| old.is_used && is_other(old)).map(|old| old.habit.clone()).collect();
        self.fresh.retain(|old| !is_other(old));
        wrong.iter().for_each(|habit| self.forget(habit));
        let is_again =
            |old: &Fresh| !old.is_used && old.habit.app == habit.app && is_same(&old.habit.words, &habit.words);
        if let Some(at) = self.fresh.iter().position(is_again) {
            // The same words again. Twice the same is right, and something else means that the first was not.
            if self.fresh.remove(at).habit.steps == habit.steps {
                self.keep(habit.clone());
            }
        }
        self.watch(habit, false, sentence, now);
    }

    /// Everything that is said for Eyeline, once it is over. True when it speaks against what was just done.
    pub fn hear(&mut self, text: &str, sentence: Option<&Sentence>, now: Instant) -> bool {
        self.settle(now);
        if plain(text).iter().any(|word| AGAINST.contains(&word.as_str())) {
            self.correct(sentence);
            return true;
        }
        let is_its_own = |old: &Fresh| sentence.is_some_and(|sentence| old.sentence.is(sentence));
        for old in self.fresh.iter_mut().filter(|old| !is_its_own(old)) {
            old.sentences_left = old.sentences_left.saturating_sub(1);
        }
        self.settle(now);
        false
    }

    /// What was just done was not what they wanted. `sentence` says nothing against itself.
    pub fn correct(&mut self, sentence: Option<&Sentence>) {
        let is_its_own = |old: &Fresh| sentence.is_some_and(|sentence| old.sentence.is(sentence));
        let (own, wrong): (Vec<Fresh>, Vec<Fresh>) = std::mem::take(&mut self.fresh).into_iter().partition(is_its_own);
        self.fresh = own;
        wrong.iter().filter(|old| old.is_used).for_each(|old| self.forget(&old.habit));
    }

    pub fn forget(&mut self, habit: &Habit) {
        self.fresh.retain(|old| old.habit != *habit);
        let before = self.all.len();
        self.all.retain(|known| known != habit);
        if self.all.len() != before {
            self.save();
        }
    }

    pub fn forget_all(&mut self) {
        self.all.clear();
        self.fresh.clear();
        self.save();
    }

    fn watch(&mut self, habit: Habit, is_used: bool, sentence: &Sentence, now: Instant) {
        let (sentence, until) = (sentence.clone(), now + CORRECTABLE);
        self.fresh.push(Fresh { habit, is_used, sentence, until, sentences_left: 2 });
    }

    /// When `settle` has something to do.
    pub fn next_wake(&self) -> Option<Instant> {
        self.fresh.iter().map(|old| old.until).min()
    }

    /// Nobody has said anything against these in time.
    pub fn settle(&mut self, now: Instant) {
        let is_over = |old: &Fresh| old.until <= now || old.sentences_left == 0;
        let (over, fresh): (Vec<Fresh>, Vec<Fresh>) = std::mem::take(&mut self.fresh).into_iter().partition(is_over);
        self.fresh = fresh;
        over.into_iter().filter(|old| !old.is_used).for_each(|old| self.keep(old.habit));
    }

    fn keep(&mut self, mut habit: Habit) {
        if let Some(at) = self.all.iter().position(|old| old.app == habit.app && is_same(&old.words, &habit.words)) {
            habit.sure |= self.all.remove(at).steps == habit.steps;
        }
        self.all.push(habit);
        self.all.drain(..self.all.len().saturating_sub(MOST));
        self.save();
    }

    /// What cannot be written is known until the program ends.
    fn save(&self) {
        if let Some(file) = &self.file {
            let _ = serde_json::to_vec(&self.all).map_err(io::Error::from).and_then(|text| write(file, &text));
        }
    }
}

/// All of it or nothing, and for nobody else to read.
pub fn write(file: &Path, text: &[u8]) -> io::Result<()> {
    let new = file.with_extension("json.new");
    let _ = std::fs::remove_file(&new);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let done =
        options.open(&new).and_then(|mut opened| opened.write_all(text)).and_then(|()| std::fs::rename(&new, file));
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

/// The one thing with this role and label, when it can be used.
pub fn thing<'a>(step: &Step, things: &'a Things) -> Option<&'a Thing> {
    let is_it = |thing: &&Thing| Some(&thing.role) == step.role.as_ref() && Some(&thing.label) == step.label.as_ref();
    let mut same = things.elements.iter().filter(is_it);
    let first = same.next().filter(|thing| thing.enabled)?;
    let has_all = !things.partial && things.elements.len() < MOST_LISTED;
    (has_all && same.next().is_none()).then_some(first)
}

/// What can be learnt from this, if anything.
fn habit(text: &str, did: &[Handled]) -> Option<Habit> {
    let words = phrase(text)?;
    let app = did.first().map(|one| one.app.clone()).filter(|app| !app.is_empty())?;
    if did.len() > 2 || !did.iter().all(|one| one.worked && one.app == app) || is_vault(&app) {
        return None;
    }
    let steps: Vec<Step> = did.iter().map(|one| step(one, &words)).collect::<Option<_>>()?;
    // Twice the same thing: the first time it did not work.
    if steps.len() == 2 && steps[0] == steps[1] {
        return None;
    }
    let named: Vec<String> = steps.iter().filter_map(|step| step.label.as_deref()).flat_map(plain).collect();
    let says = |word: &String| words.iter().any(|said| said.to_lowercase() == *word);
    let names = |word: &&String| !VERBS.contains(&word.as_str()) && !SMALL.contains(&word.as_str());
    let sure = named.iter().filter(names).any(says);
    Some(Habit { words, app, steps, sure })
}

fn step(one: &Handled, words: &[String]) -> Option<Step> {
    if let ("key", Some(key)) = (one.doing.as_str(), &one.key) {
        let key = key.to_lowercase();
        let is_shortcut = is_shortcut(&key, &one.modifiers);
        return is_shortcut.then(|| Step { key: Some(key), held: Some(one.modifiers.clone()), ..Step::default() });
    }
    let (role, label) = one.role.as_ref().zip(one.label.as_ref()).filter(|_| one.doing == "click")?;
    let is_secret = plain(label).iter().any(|word| SECRETS.contains(&word.as_str()));
    // "The new mail" is another one tomorrow, "a new mail" is a button.
    let changes = words.iter().any(|word| word == "new") && ["row", "link"].contains(&role.as_str());
    let is_good =
        !label.is_empty() && label.chars().count() <= LONGEST_LABEL && !is_risky(label) && !is_secret && !changes;
    is_good.then(|| Step { role: Some(role.clone()), label: Some(label.clone()), ..Step::default() })
}

/// Only those that type, send, delete and close nothing.
fn is_shortcut(key: &str, held: &[String]) -> bool {
    let holds = |name: &str| held.iter().any(|one| one == name);
    !holds("alt") && if holds("meta") || holds("ctrl") { WITH_COMMAND.contains(&key) } else { ALONE.contains(&key) }
}

/// The words that count, or None when the sentence means something else each time, asks something or is dangerous.
pub fn phrase(text: &str) -> Option<Vec<String>> {
    let mut said: Vec<String> = Vec::new();
    for (at, raw) in text.split_whitespace().enumerate() {
        let is_name = at > 0 && raw.chars().find(|c| c.is_alphabetic()).is_some_and(char::is_uppercase);
        let one = |word: String| if is_name && word != "i" { capital(&word) } else { word };
        said.extend(plain(raw).into_iter().map(one));
    }
    let bare: Vec<String> = said.iter().map(|word| word.to_lowercase()).collect();
    if bare.iter().any(|word| MOMENT.contains(&word.as_str())) {
        return None;
    }
    let start = lead_in(&bare);
    let is_polite = bare[..start].iter().any(|word| ["can", "could", "would", "will"].contains(&word.as_str()));
    let first = bare.get(start)?;
    if ASKS.contains(&first.as_str()) || (text.trim_end().ends_with('?') && !is_polite) {
        return None;
    }
    said.drain(..start);
    while said.last().is_some_and(|last| TAILS.contains(&last.to_lowercase().as_str())) {
        said.pop();
    }
    said.retain(|word| !FILLERS.contains(&word.to_lowercase().as_str()));
    // Only now, since "okay" alone is a yes.
    ((2..=12).contains(&said.len()) && !is_risky(&said.join(" "))).then_some(said)
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
}

/// The same words. The recogniser may have written one of them a little differently, but not one that decides.
pub fn is_same(a: &[String], b: &[String]) -> bool {
    let mut slips = 0;
    a.len() == b.len()
        && a.iter().zip(b).filter(|(a, b)| a != b && a.to_lowercase() != b.to_lowercase()).all(|(a, b)| {
            slips += 1;
            slips == 1 && !decides(a) && !decides(b) && is_spelling(a, b)
        })
}

/// Names, numbers and some words have to be heard exactly.
fn decides(word: &str) -> bool {
    word.starts_with(char::is_uppercase) || word.contains(char::is_numeric) || DECIDING.contains(&word)
}

#[rustfmt::skip]
const MOMENT: &[&str] = &[
    "this", "that", "these", "those", "it", "its", "he", "him", "his", "she", "her", "hers", "they", "them", "their", "theirs",
    "here", "there", "last", "latest", "newest", "recent", "next", "previous", "first", "1st", "second", "2nd", "third", "3rd",
    "again", "other", "another", "same", "current", "today", "tonight", "tomorrow", "yesterday",
    "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "weekend",
];
#[rustfmt::skip]
const ASKS: &[&str] = &[
    "what", "whats", "why", "how", "when", "who", "whos", "whose", "which", "where", "wheres", "is", "are", "was", "were", "am",
    "do", "does", "did", "has", "have", "should", "shall",
];
const AGAINST: &[&str] = &[
    "no", "nope", "not", "dont", "undo", "stop", "wrong", "instead", "rather", "meant", "mistake", "revert", "cancel",
];
const FILLERS: &[&str] = &["the", "a", "an", "please", "just", "now", "um", "uh", "eyeline", "claude", "codex"];
#[rustfmt::skip]
const SMALL: &[&str] = &[
    "the", "a", "an", "me", "my", "our", "to", "in", "on", "of", "at", "and", "or", "with", "from", "for", "by", "all", "view",
];
#[rustfmt::skip]
const DECIDING: &[&str] = &[
    "red", "green", "blue", "yellow", "black", "white", "brown", "pink", "purple", "violet", "orange", "grey", "gray", "gold",
    "silver",
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december",
    "left", "right", "up", "down", "on", "off", "in", "out", "open", "close", "show", "hide", "start", "stop", "play", "pause",
    "mute", "unmute", "lock", "unlock", "more", "less", "bigger", "smaller", "larger", "big", "small", "higher", "lower",
    "louder", "quieter", "light", "dark", "brighter", "darker", "before", "after", "back", "forward", "top", "bottom", "above",
    "below", "old", "new", "add", "remove", "enable", "disable", "expand", "collapse", "connect", "disconnect", "zoom", "with",
    "without",
];
/// It keeps passwords, by its name.
pub fn is_vault(app: &str) -> bool {
    VAULTS.iter().any(|vault| app.to_lowercase().contains(vault))
}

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
