//! The words that commands are made of.

use super::Moment;
use crate::apps::Apps;
use crate::likeness::plain;
use crate::system::Command;
use std::sync::LazyLock;

pub struct Word<'a> {
    pub plain: String,
    /// What stood in the text. "Wi-Fi" is two words with the same `raw`.
    raw: &'a str,
    /// It is the first word of its `raw`.
    begins: bool,
    /// A comma or a full stop comes after it.
    pub ends: bool,
}

impl Word<'_> {
    pub fn is_link(&self) -> bool {
        LINKS.contains(&self.plain.as_str())
    }

    fn has_comma(&self) -> bool {
        self.ends && self.raw.ends_with(',')
    }
}

/// The words of a sentence as they are counted here.
pub fn split(text: &str) -> Vec<Word<'_>> {
    let mut words = Vec::new();
    for raw in text.split_whitespace() {
        let ends = raw.ends_with([',', '.', '?', '!', ';', ':']);
        let all = plain(raw);
        let last = all.len().saturating_sub(1);
        let one = |(i, plain)| Word { plain, raw, begins: i == 0, ends: ends && i == last };
        words.extend(all.into_iter().enumerate().map(one));
    }
    words
}

/// The words from the one with this number on, exactly as they stand in the text.
pub fn left(text: &str, start: usize) -> &str {
    // Each `raw` is a part of the text.
    split(text).get(start).map_or("", |word| &text[word.raw.as_ptr() as usize - text.as_ptr() as usize..])
}

/// What stood in the text, as somebody would type it.
pub fn as_text(words: &[Word]) -> String {
    let raw: Vec<&str> = words.iter().enumerate().filter(|(i, w)| w.begins || *i == 0).map(|(_, w)| w.raw).collect();
    let text = raw.join(" ");
    let text = text.trim_matches(['"', '“', '”']);
    // The recogniser ends every sentence with a full stop.
    match text.strip_suffix('.') {
        Some(rest) if !rest.contains(['.', '?', '!']) => rest.into(),
        _ => text.into(),
    }
}

pub fn skip_lead_in(words: &[Word], start: usize) -> usize {
    let all: Vec<&str> = words.iter().skip(start).map(|word| word.plain.as_str()).collect();
    start + lead_in(&all)
}

/// So many of the first words are only politeness.
pub fn lead_in(words: &[impl AsRef<str>]) -> usize {
    let mut at = 0;
    while let Some(lead) = LEAD_INS.iter().find(|lead| starts(&words[at..], lead)) {
        at += lead.len();
    }
    at
}

pub fn starts<A: AsRef<str>, B: AsRef<str>>(all: &[A], with: &[B]) -> bool {
    all.len() >= with.len() && all.iter().zip(with).all(|(a, b)| a.as_ref() == b.as_ref())
}

/// The longest first.
fn phrases(list: &'static str) -> Vec<Vec<&'static str>> {
    let mut all: Vec<Vec<&str>> = list.split(',').map(|phrase| phrase.split_whitespace().collect()).collect();
    all.sort_by_key(|phrase| std::cmp::Reverse(phrase.len()));
    all
}

static LEAD_INS: LazyLock<Vec<Vec<&str>>> = LazyLock::new(|| {
    phrases(
        "okay,ok,hey,please,eyeline,claude,codex,now,just,um,uh,so,alright,well,yes,yeah,and,then,them,also,first,quickly,\
         can you,could you,would you,will you,i want you to,i need you to,i would like you to,id like you to,go ahead and,\
         lets,you can",
    )
});
pub static OPENS: LazyLock<Vec<Vec<&str>>> = LazyLock::new(|| {
    phrases(
        "open,open up,launch,switch to,switch over to,switch 2,go to,jump to,bring up,pull up,take me to,start,go into,\
         go over to",
    )
});
pub const PRESSES: &[&str] = &["press", "tap", "hit", "push", "hid"];
pub const LINKS: &[&str] = &["and", "then", "them", "also"];
pub const TAILS: &[&str] = &["please", "now", "for", "me", "thanks", "thank", "you", "quickly", "okay", "again"];
pub const ARTICLES: &[&str] = &["the", "my", "a", "an", "our"];
/// After these the sentence turns against what came before.
#[rustfmt::skip]
pub const TURNS: &[&str] = &[
    "or", "but", "no", "not", "dont", "unless", "if", "instead", "wait", "actually", "sorry", "never", "only", "when", "once",
    "after", "until",
];
#[rustfmt::skip]
pub const VAGUE: &[&str] = &[
    "it", "this", "that", "here", "there", "something", "anything", "everything", "them", "these", "those", "first",
    "second", "third", "last", "next", "other", "2nd", "3rd", "1st", "button", "link", "another", "right", "left",
    "through", "around",
];
/// After "click", while a camera follows their eyes. "One" is heard as a number.
pub const POINTING: &[&str] = &["this", "that", "it", "here", "there", "one", "1"];
/// The same in any sentence. "It" and "there" mostly mean nothing that can be seen.
const SHOWS: &[&str] = &["this", "that", "these", "those", "here"];
#[rustfmt::skip]
pub const VERBS: &[&str] = &[
    "open", "launch", "switch", "go", "click", "press", "tap", "hit", "scroll", "type", "write", "copy", "paste", "undo",
    "redo", "select", "zoom", "play", "pause", "close", "send", "delete", "move", "search", "find", "tell", "show", "read",
    "make", "create", "add", "turn", "start", "stop", "submit", "post", "save", "new", "next", "previous", "reply", "answer",
    "look", "check", "say", "give", "put", "set", "use", "bring", "take", "enter",
];
/// Of `VERBS`, those that ask for an answer and not for something to be done in an app.
const ASKING: &[&str] = &["tell", "show", "read", "look", "say", "give", "check"];
/// And what else is done in apps.
#[rustfmt::skip]
const DOING: &[&str] = &[
    "comment", "message", "fill", "choose", "pick", "tick", "uncheck", "rename", "drag", "upload", "attach", "download",
    "share", "change", "edit", "remove", "clear", "mark", "book", "sign", "enable", "disable", "expand", "accept", "approve",
    "decline", "export", "import",
];

/// The apps that the sentence names, whatever it says about them. Only their exact names count.
pub fn named_apps<'a>(text: &str, apps: &'a Apps) -> Vec<&'a str> {
    let words = split(text);
    let said: Vec<&str> = words.iter().map(|word| word.plain.as_str()).collect();
    let start = lead_in(&said);
    let (mut named, mut at) = (Vec::new(), 0);
    while at < words.len() {
        let Some((app, count)) = apps.called(&said[at..]) else {
            at += 1;
            continue;
        };
        // "Play some music", but "play it in Music" and "Music, play the first one".
        let is_behind = at > 0 && LEADS_TO_APP.contains(&said[at - 1]);
        let is_addressed = at == start && words[at].has_comma();
        if count > 1 || !EVERYDAY.contains(&said[at]) || is_behind || is_addressed {
            named.push(app);
        }
        at += count;
    }
    named
}

const LEADS_TO_APP: &[&str] = &["in", "on", "to", "open", "from"];
/// Names of apps that are said every day without them.
#[rustfmt::skip]
const EVERYDAY: &[&str] = &[
    "notes", "mail", "messages", "calendar", "photos", "music", "books", "maps", "home", "news", "weather", "clock", "reminders",
    "contacts", "stocks", "tips", "phone", "tv", "podcasts", "games", "journal", "preview", "shortcuts", "numbers", "pages", "console",
    "chess", "dictionary", "calculator", "passwords", "settings", "zoom", "resolve", "motion", "things", "code", "cursor", "craft",
    "spark", "bear", "arc", "screenshot",
    // Windows and Linux.
    "files", "videos", "camera", "store", "paint", "terminal", "explorer", "word", "teams", "people", "movies", "documents", "software",
    "writer", "boxes", "characters", "fonts", "logs", "disks", "web",
];

/// It can be about what they look at: "What is this?"
pub fn points(text: &str) -> bool {
    let text = text.to_lowercase();
    text.split(|letter: char| !letter.is_alphabetic()).any(|word| SHOWS.contains(&word))
}

/// It asks for something to be done in an app, so that the AI will want to know what can be used there.
pub fn wants_hands(text: &str) -> bool {
    let is_done = |word: &str| (VERBS.contains(&word) && !ASKING.contains(&word)) || DOING.contains(&word);
    plain(text).iter().any(|word| is_done(word))
}

/// An order can begin with this word. "Next" and "new" do not begin one often enough.
pub fn begins_order(word: &str) -> bool {
    (VERBS.contains(&word) || DOING.contains(&word)) && !["next", "new", "previous"].contains(&word)
}

/// What people call the kinds of things, and the engine.
#[rustfmt::skip]
pub const KINDS: &[(&str, &str)] = &[
    ("button", "button"), ("link", "link"), ("tab", "tab"), ("field", "field"), ("checkbox", "checkbox"), ("menu", "menu"),
    ("icon", "button"), ("row", "row"), ("option", "radio"),
];
#[rustfmt::skip]
pub const PRESSED: &[&str] = &[
    "button", "link", "tab", "menuitem", "menu", "checkbox", "radio", "row", "field", "disclosure", "combobox",
];
pub const PLACES: &[&str] = &["field", "box", "bar", "search", "document", "chat", "note", "cell", "line"];
#[rustfmt::skip]
pub const SECRETS: &[&str] = &[
    "password", "passcode", "passwort", "pin", "code", "card", "cvc", "cvv", "secret", "iban", "ssn", "token",
];

pub struct Shortcut {
    pub phrase: Vec<&'static str>,
    pub command: Command,
    pub doing: &'static str,
    pub done: &'static str,
    pub from: Moment,
}

pub static SHORTCUTS: LazyLock<Vec<Shortcut>> = LazyLock::new(|| {
    let mut all = Vec::new();
    for &(list, command, doing, done, from) in SHORTCUT_LISTS {
        all.extend(phrases(list).into_iter().map(|phrase| Shortcut { phrase, command, doing, done, from }));
    }
    all
});

#[rustfmt::skip]
const SHORTCUT_LISTS: &[(&str, Command, &str, &str, Moment)] = &[
    ("new tab,open new tab,open a new tab,make a new tab",
        Command::NewTab, "Opening a new tab", "opened a new tab", Moment::Breath),
    ("next tab,go to the next tab,go to next tab,switch to the next tab",
        Command::NextTab, "Next tab", "went to the next tab", Moment::Breath),
    ("previous tab,go to the previous tab,go to previous tab,switch to the previous tab",
        Command::PreviousTab, "Previous tab", "went to the previous tab", Moment::Breath),
    // How the recogniser writes "tab" when some people say it. Alone, "next time" could be the beginning of anything.
    ("next time,next tap,next step",
        Command::NextTab, "Next tab", "went to the next tab", Moment::Over),
    ("go to the next time,go to the next tap",
        Command::NextTab, "Next tab", "went to the next tab", Moment::Pause),
    ("previous time,previous tap,go to the previous time,go to the previous tap",
        Command::PreviousTab, "Previous tab", "went to the previous tab", Moment::Over),
    ("new time,new tap,open a new time,open a new tap,open new time",
        Command::NewTab, "Opening a new tab", "opened a new tab", Moment::Over),
    ("go for what,go for word,go foreword",
        Command::Forward, "Going forward", "went forward", Moment::Over),
    ("close tab,close this tab,close the tab,close that tab,close this tap,close the tap",
        Command::CloseTab, "Closing the tab", "closed the tab", Moment::Pause),
    // What follows can change these: "go back to the inbox", "copy the link", "play some music".
    ("go back,go back a page,go back one page",
        Command::Back, "Going back", "went back", Moment::Pause),
    ("go forward,go forward a page,go forward one page",
        Command::Forward, "Going forward", "went forward", Moment::Pause),
    ("zoom in,zoom in a bit,zoom in a little",
        Command::ZoomIn, "Zooming in", "zoomed in", Moment::Pause),
    ("zoom out,zoom out a bit,zoom out a little",
        Command::ZoomOut, "Zooming out", "zoomed out", Moment::Pause),
    ("copy,copy that,copy this,copy it",
        Command::Copy, "Copying", "copied the selection", Moment::Pause),
    ("undo,undo that,undo it",
        Command::Undo, "Undoing", "pressed undo", Moment::Pause),
    ("select all,select everything",
        Command::SelectAll, "Selecting all", "selected all", Moment::Pause),
    ("play,pause,play it,pause it,play the video,pause the video,pause the music,play the music,pause the song",
        Command::PlayOrPause, "Play or pause", "pressed play or pause", Moment::Pause),
];
